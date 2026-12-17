//! The conflict resolver and the unfinished-operation banner: listing and
//! resolving conflicted files, and continuing or aborting the operation.
//!
//! Thread ownership: the [`ConflictController`] and its [`ConflictSession`]
//! live on the UI thread; git and file work runs on the operation worker
//! and results come back through futures run by the injected spawner. No
//! borrow is held across work or callbacks.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use cherry_git_application::{
    AbortOperation, ApplicationError, CodeConflicts, CodeContent, CodeDocument, CodeSurfaceCommand,
    CodeSurfaceEvent, FinishConflicts, IntegrationResult, LoadConflictFile, LoadConflicts,
    Resolution, ResolveConflict, SurfaceConflict,
};
use cherry_git_domain::{
    ConflictSide, DiffViewPreference, InProgressOperation, apply_text_edits, is_media_path,
};

use crate::bindings::{apply_banner, apply_resolver};
use crate::code_surface_controller::{CodeSurfaceController, DiffOrigin, DiffSpec, ShownDiff};
use crate::operation_controller::Confirmations;
use crate::presenters::{
    branch_label, hunk_choice, operation_kind, present_banner, present_resolver,
};
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::state::conflicts::{ConflictSession, FileWork, LoadRequest};
use crate::toast_controller::ToastController;
use crate::ui::{CodePane, MainWindow};
use crate::view_models::{ConfirmKind, HunkChoiceView, ToastIcon, ToastMessage, ToastViewModel};

/// Use cases the resolver runs (on the operation worker).
#[derive(Clone)]
pub struct ConflictServices {
    /// Lists conflicted files.
    pub load_conflicts: LoadConflicts,
    /// Reads one conflicted file.
    pub load_conflict_file: LoadConflictFile,
    /// Saves a resolution and stages the file.
    pub resolve: ResolveConflict,
    /// Continues the operation once all files are resolved.
    pub finish: FinishConflicts,
    /// Aborts the operation.
    pub abort: AbortOperation,
}

/// Construction parameters for [`ConflictController`].
pub(crate) struct ConflictParts {
    pub window: slint::Weak<MainWindow>,
    pub services: ConflictServices,
    pub repository: Rc<RepositoryController>,
    pub toasts: Rc<ToastController>,
    pub confirmations: Rc<Confirmations>,
    pub worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
}

/// UI-thread handle for the resolver and banner; see the module
/// documentation.
pub(crate) struct ConflictController {
    parts: ConflictParts,
    /// The resolver's state while it is open.
    session: RefCell<Option<ConflictSession>>,
    root: RefCell<Option<PathBuf>>,
    /// Continue or Abort runs.
    busy: Cell<bool>,
    /// Commit id of a stash the app popped that conflicted: finishing drops
    /// it, as a clean pop would have.
    popped_stash: RefCell<Option<String>>,
    /// A snapshot showed the operation since the resolver opened. Until
    /// then a snapshot without one may predate the operation (the reload is
    /// still running), so it does not close the resolver.
    operation_seen: Cell<bool>,
    /// The embedded code editor, where there is one, and what it was given.
    code: RefCell<Option<Rc<CodeSurfaceController>>>,
    shown: RefCell<Option<CodeConflicts>>,
    /// Raised each time the app replaces the result's text there.
    revision: Cell<u64>,
}

/// The result's name in the embedded code editor.
fn result_key(generation: u64) -> String {
    format!("conflict:{generation}")
}

/// The file shown, for the embedded code editor. `None` when there are no
/// conflicts to show as text, or it would change the text: it reads a lone
/// carriage return as a line break and drops a byte-order mark.
fn code_conflicts(session: &ConflictSession) -> Option<CodeConflicts> {
    let Some(FileWork::Hunks {
        document,
        choices,
        edited,
    }) = session.work()
    else {
        return None;
    };
    let text = session.result_text();
    if text.contains('\r') || text.starts_with('\u{feff}') {
        return None;
    }
    Some(CodeConflicts {
        result: CodeDocument {
            key: result_key(session.generation()),
            revision: 0,
            path: session.selected_path()?.to_owned(),
            text,
            read_only: session.busy(),
        },
        conflicts: document
            .hunks()
            .zip(choices)
            .map(|(hunk, choice)| SurfaceConflict {
                ours: hunk.ours.clone(),
                theirs: hunk.theirs.clone(),
                choice: *choice,
            })
            .collect(),
        ours_label: session.ours_label().to_owned(),
        theirs_label: session.theirs_label(),
        locked: edited.is_some() || session.busy(),
        edited: edited.is_some(),
    })
}

impl ConflictController {
    pub(crate) fn new(parts: ConflictParts) -> Rc<Self> {
        Rc::new(Self {
            parts,
            session: RefCell::default(),
            root: RefCell::default(),
            busy: Cell::new(false),
            popped_stash: RefCell::default(),
            operation_seen: Cell::new(false),
            code: RefCell::default(),
            shown: RefCell::default(),
            revision: Cell::new(0),
        })
    }

    /// Shows conflicts and their result in the embedded code editor.
    pub(crate) fn set_code(self: &Rc<Self>, code: Rc<CodeSurfaceController>) {
        let weak = Rc::downgrade(self);
        code.listen(
            CodePane::Conflicts,
            Rc::new(move |event| {
                if let Some(this) = weak.upgrade() {
                    this.code_event(event);
                }
            }),
        );
        *self.code.borrow_mut() = Some(code);
    }

    fn code_event(&self, event: &CodeSurfaceEvent) {
        match event {
            CodeSurfaceEvent::Conflict { index, choice } => {
                self.update(|session| session.choose(*index, *choice));
            }
            CodeSurfaceEvent::ResetConflicts => self.reset_edits(),
            CodeSurfaceEvent::Edited {
                key,
                revision,
                edits,
                length,
            } => self.code_edited(key, *revision, |text| {
                apply_text_edits(text, edits, *length)
            }),
            CodeSurfaceEvent::Text {
                key,
                revision,
                text,
            } => self.code_edited(key, *revision, |_| Some(text.clone())),
            _ => {}
        }
    }

    /// The result named `key` was edited in the embedded code editor; asks
    /// for its whole text when `change` cannot follow.
    fn code_edited(&self, key: &str, revision: u64, change: impl FnOnce(&str) -> Option<String>) {
        let text = {
            let mut shown = self.shown.borrow_mut();
            let Some(shown) = shown
                .as_mut()
                .filter(|shown| shown.result.key == key && shown.result.revision == revision)
            else {
                return;
            };
            let text = change(&shown.result.text);
            if let Some(text) = &text {
                shown.result.text.clone_from(text);
            }
            text
        };
        match text {
            Some(text) => self.result_edited(text),
            None => {
                let code = self.code.borrow().clone();
                if let Some(code) = code {
                    code.send(CodeSurfaceCommand::SendText(key.to_owned()));
                }
            }
        }
    }

    /// Both sides of the shown file as a preview, when it can only be
    /// resolved as a whole and is named like an image or video.
    fn preview(&self) -> Option<DiffSpec> {
        let session = self.session.borrow();
        let session = session.as_ref()?;
        let path = session.selected_path()?;
        if session.work() != Some(&FileWork::WholeFile) || !is_media_path(path) {
            return None;
        }
        Some(DiffSpec {
            root: self.root.borrow().clone()?,
            origin: DiffOrigin::Conflict {
                ours: session.ours_label().to_owned(),
                theirs: session.theirs_label(),
            },
            path: path.to_owned(),
            version: session.generation(),
            has_lines: false,
            view: DiffViewPreference::default(),
            hunks: Vec::new(),
            actions: Vec::new(),
            guide_column: None,
            trailing_whitespace: Vec::new(),
        })
    }

    /// Brings the embedded code editor in line with the session.
    fn show_code(&self) {
        let Some(code) = self.code.borrow().clone() else {
            return;
        };
        let mut next = self.session.borrow().as_ref().and_then(code_conflicts);
        let (forget, changed) = {
            let mut shown = self.shown.borrow_mut();
            let same_file = |shown: &CodeConflicts| {
                next.as_ref()
                    .is_some_and(|next| next.result.key == shown.result.key)
            };
            let forget = shown
                .as_ref()
                .filter(|shown| !same_file(shown))
                .map(|shown| shown.result.key.clone());
            if let Some(next) = &mut next {
                let same_text = shown.as_ref().is_some_and(|shown| {
                    shown.result.key == next.result.key && shown.result.text == next.result.text
                });
                if !same_text {
                    self.revision.set(self.revision.get() + 1);
                }
                next.result.revision = self.revision.get();
            }
            let changed = *shown != next;
            shown.clone_from(&next);
            (forget, changed)
        };
        match (self.preview(), next) {
            (Some(preview), _) => {
                code.show_diff(CodePane::Conflicts, ShownDiff::Ready(Box::new(preview)));
            }
            (None, None) => code.show(CodePane::Conflicts, None),
            (None, Some(next)) if changed => {
                code.show(CodePane::Conflicts, Some(CodeContent::Conflicts(next)));
            }
            (None, Some(_)) => {}
        }
        if let Some(key) = forget {
            code.send(CodeSurfaceCommand::Forget(key));
        }
    }

    /// Shows the banner for the open repository's unfinished operation.
    pub(crate) fn render_banner(&self) {
        let banner = self.parts.repository.with_snapshot(present_banner);
        if banner.is_some() {
            self.operation_seen.set(true);
        } else if self.operation_seen.get() && self.session.borrow().is_some() && !self.busy.get() {
            // The operation ended outside the resolver (e.g. in a
            // terminal): close it.
            self.close();
        }
        if let Some(window) = self.parts.window.upgrade() {
            apply_banner(&window, banner.as_ref(), self.busy.get());
        }
    }

    /// The app's pop of the stash whose commit id is `id` stopped with
    /// conflicts.
    pub(crate) fn stash_conflicted(&self, id: String) {
        *self.popped_stash.borrow_mut() = Some(id);
    }

    /// Opens the resolver on the open repository's conflicts.
    pub(crate) fn open(self: &Rc<Self>) {
        let Some((root, operation, ours)) = self.parts.repository.with_snapshot(|snapshot| {
            snapshot.map(|snapshot| {
                (
                    snapshot.root.clone(),
                    snapshot.operation.clone(),
                    branch_label(&snapshot.head),
                )
            })
        }) else {
            return;
        };
        *self.root.borrow_mut() = Some(root.clone());
        self.operation_seen.set(operation.is_some());
        let load = self.parts.services.load_conflicts.clone();
        let result = self.parts.worker.run(move || load.execute(&root));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let files = match result.await {
                Some(Ok(files)) => files,
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not list conflicted files"
                    );
                    Vec::new()
                }
                None => return,
            };
            let mut session = ConflictSession::new(operation, ours, None, files);
            let request = session.select_next_unresolved();
            *this.session.borrow_mut() = Some(session);
            this.render();
            if let Some(request) = request {
                this.load(request);
            }
        }));
    }

    /// Hides the resolver (the operation stays unfinished).
    pub(crate) fn close(&self) {
        self.session.borrow_mut().take();
        if let Some(window) = self.parts.window.upgrade() {
            apply_resolver(&window, None);
        }
        self.show_code();
    }

    fn render(&self) {
        let view = self.session.borrow().as_ref().map(present_resolver);
        if let Some(window) = self.parts.window.upgrade() {
            apply_resolver(&window, view.as_ref());
        }
        self.show_code();
    }

    fn update(&self, change: impl FnOnce(&mut ConflictSession)) {
        if let Some(session) = self.session.borrow_mut().as_mut() {
            change(session);
        }
        self.render();
    }

    fn root(&self) -> Option<PathBuf> {
        self.root.borrow().clone()
    }

    fn load(self: &Rc<Self>, request: LoadRequest) {
        let Some(root) = self.root() else { return };
        let query = self.parts.services.load_conflict_file.clone();
        let LoadRequest { generation, file } = request;
        let result = self.parts.worker.run(move || query.execute(&root, &file));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let content = match result.await {
                Some(Ok(content)) => Some(content),
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not read a conflicted file"
                    );
                    None
                }
                None => None,
            };
            this.update(|session| session.finish_load(generation, content));
        }));
    }

    /// The user picked file `index`.
    pub(crate) fn file_selected(self: &Rc<Self>, index: usize) {
        let request = self
            .session
            .borrow_mut()
            .as_mut()
            .and_then(|session| session.select(index));
        self.render();
        if let Some(request) = request {
            self.load(request);
        }
    }

    /// The user chose `choice` for hunk `index`.
    pub(crate) fn hunk_chosen(&self, index: usize, choice: HunkChoiceView) {
        self.update(|session| session.choose(index, hunk_choice(choice)));
    }

    /// The user chose `choice` for every hunk.
    pub(crate) fn all_chosen(&self, choice: HunkChoiceView) {
        self.update(|session| session.choose_all(hunk_choice(choice)));
    }

    /// The user edited the result by hand.
    pub(crate) fn result_edited(&self, text: String) {
        self.update(|session| session.edit(text));
    }

    /// The user dropped their hand edits.
    pub(crate) fn reset_edits(&self) {
        self.update(ConflictSession::reset_edits);
    }

    /// Mark resolved: saves the result of the file shown.
    pub(crate) fn mark_resolved(self: &Rc<Self>) {
        let resolution = self
            .session
            .borrow()
            .as_ref()
            .and_then(ConflictSession::resolution);
        if let Some(resolution) = resolution {
            self.resolve(resolution);
        }
    }

    /// Keeps the current or incoming version of the whole file, or deletes
    /// it.
    pub(crate) fn side_chosen(self: &Rc<Self>, current: bool, delete: bool) {
        let side = if delete {
            ConflictSide::Delete
        } else if current {
            ConflictSide::Ours
        } else {
            ConflictSide::Theirs
        };
        let resolution = self
            .session
            .borrow()
            .as_ref()
            .and_then(|session| session.side_resolution(side));
        if let Some(resolution) = resolution {
            self.resolve(resolution);
        }
    }

    fn resolve(self: &Rc<Self>, resolution: Resolution) {
        let (Some(root), Some(path)) = (
            self.root(),
            self.session
                .borrow()
                .as_ref()
                .and_then(|session| session.selected_path().map(str::to_owned)),
        ) else {
            return;
        };
        self.update(|session| session.set_busy(true));
        let command = self.parts.services.resolve.clone();
        let (job_root, job_path) = (root.clone(), path.clone());
        let result = self
            .parts
            .worker
            .run(move || command.execute(&job_root, &job_path, &resolution));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let outcome = result.await;
            let mut request = None;
            let mut finished_stash_apply = false;
            this.update(|session| {
                session.set_busy(false);
                if let Some(Ok(remaining)) = outcome.as_ref() {
                    session.update_files(remaining.clone());
                    request = session.select_next_unresolved();
                    finished_stash_apply = session.all_resolved()
                        && session.operation() == Some(&InProgressOperation::StashApply);
                }
            });
            match outcome {
                Some(Ok(_)) if finished_stash_apply => {
                    // Git shows a stash apply only through its conflicts:
                    // with none left there is nothing to continue, so finish
                    // it now (unstage, and drop a stash the app popped).
                    this.finish(root, InProgressOperation::StashApply);
                }
                Some(Ok(_)) => {
                    if let Some(request) = request {
                        this.load(request);
                    }
                    // Updates the banner's count.
                    this.parts.repository.open(root);
                }
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not resolve a conflicted file"
                    );
                    this.parts.toasts.show(
                        ToastViewModel::new(ToastMessage::ResolveFailed, path, ToastIcon::Error)
                            .dismissable(),
                        None,
                    );
                }
                None => {}
            }
        }));
    }

    fn snapshot_operation(&self) -> Option<(PathBuf, InProgressOperation)> {
        self.parts.repository.with_snapshot(|snapshot| {
            let snapshot = snapshot?;
            Some((snapshot.root.clone(), snapshot.operation.clone()?))
        })
    }

    fn set_busy(&self, busy: bool) {
        self.busy.set(busy);
        self.update(|session| session.set_busy(busy));
        self.render_banner();
    }

    /// Continue: finishes the operation (a rebase may stop again with new
    /// conflicts, which reopens the resolver).
    pub(crate) fn continue_operation(self: &Rc<Self>) {
        let Some((root, operation)) = self.snapshot_operation() else {
            return;
        };
        if self.busy.get() {
            return;
        }
        self.finish(root, operation);
    }

    fn finish(self: &Rc<Self>, root: PathBuf, operation: InProgressOperation) {
        self.set_busy(true);
        let command = self.parts.services.finish.clone();
        let drop_stash = self.popped_stash.borrow().clone();
        let (job_root, job_operation) = (root.clone(), operation.clone());
        let result = self
            .parts
            .worker
            .run(move || command.execute(&job_root, &job_operation, drop_stash.as_deref()));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let outcome = result.await;
            this.set_busy(false);
            match outcome {
                Some(Ok(IntegrationResult::Conflicts)) => {
                    this.toast(ToastMessage::ConflictsFound, ToastIcon::Warning);
                    this.parts.repository.open(root);
                    this.open();
                }
                Some(Ok(_)) => {
                    this.popped_stash.take();
                    this.close();
                    this.toast(ToastMessage::ConflictsFinished, ToastIcon::Success);
                    this.parts.repository.open(root);
                }
                Some(Err(error)) => {
                    log_failure(&error, "could not continue the operation");
                    this.toast(ToastMessage::ContinueFailed, ToastIcon::Error);
                    this.parts.repository.open(root);
                }
                None => {}
            }
        }));
    }

    /// Abort: asks for confirmation, then abandons the operation.
    pub(crate) fn abort_requested(self: &Rc<Self>) {
        let Some((root, operation)) = self.snapshot_operation() else {
            return;
        };
        if self.busy.get() {
            return;
        }
        let this = Rc::clone(self);
        self.parts.confirmations.ask(
            ConfirmKind::AbortOperation(operation_kind(&operation)),
            Box::new(move || this.abort(root, operation)),
        );
    }

    fn abort(self: &Rc<Self>, root: PathBuf, operation: InProgressOperation) {
        self.set_busy(true);
        let command = self.parts.services.abort.clone();
        let job_root = root.clone();
        let result = self
            .parts
            .worker
            .run(move || command.execute(&job_root, &operation));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let outcome = result.await;
            this.set_busy(false);
            match outcome {
                Some(Ok(())) => {
                    this.popped_stash.take();
                    this.close();
                    this.toast(ToastMessage::Aborted, ToastIcon::Success);
                }
                Some(Err(error)) => {
                    log_failure(&error, "could not abort the operation");
                    this.toast(ToastMessage::AbortFailed, ToastIcon::Error);
                }
                None => return,
            }
            this.parts.repository.open(root);
        }));
    }

    fn toast(&self, message: ToastMessage, icon: ToastIcon) {
        self.parts
            .toasts
            .show(ToastViewModel::new(message, "", icon).dismissable(), None);
    }

    /// Whether the resolver is open (for tests).
    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.session.borrow().is_some()
    }
}

fn log_failure(error: &ApplicationError, message: &'static str) {
    tracing::warn!(error = error as &dyn std::error::Error, "{message}");
}

#[cfg(test)]
mod tests {
    use cherry_git_application::GitError;
    use cherry_git_domain::{ConflictKind, ConflictedFile, HunkChoice};

    use super::*;
    use crate::operation_controller::tests::{Harness, harness_with, toasts};
    use crate::presenters::fixtures::fixture_snapshot;
    use crate::ui::{ConflictKindData, OperationKindData};

    const TEXT: &str = "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> dev\nend\n";

    /// The fixture repository in the middle of `operation`, with `files`
    /// conflicted.
    fn conflicted(operation: InProgressOperation, files: &[(&str, ConflictKind)]) -> Harness {
        let mut snapshot = fixture_snapshot();
        snapshot.operation = Some(operation);
        snapshot.working_tree.conflicted = u32::try_from(files.len()).unwrap();
        let harness = harness_with(Some(snapshot));
        *harness.fake.conflicted.lock().unwrap() = files
            .iter()
            .map(|(path, kind)| ConflictedFile {
                path: (*path).into(),
                kind: *kind,
            })
            .collect();
        *harness.fake.conflict_text.lock().unwrap() = TEXT.into();
        harness
    }

    fn messages(harness: &Harness) -> Vec<ToastMessage> {
        toasts(harness).into_iter().map(|toast| toast.0).collect()
    }

    /// The operation finished (e.g. in a terminal or by Continue): the
    /// next snapshot has none.
    fn finish_in_snapshot(harness: &Harness) {
        *harness.git.snapshot.lock().unwrap() = Some(fixture_snapshot());
    }

    #[test]
    fn the_embedded_editor_chooses_sides_and_edits_the_result() {
        let harness = conflicted(
            InProgressOperation::Merge,
            &[("a.txt", ConflictKind::Content)],
        );
        let code = crate::code_surface_controller::tests::setup(&harness.window);
        harness.conflicts.set_code(Rc::clone(&code.code));
        harness.conflicts.open();
        code.ready(&harness.window, CodePane::Conflicts);
        let shown = || match code.surface.content() {
            Some(CodeContent::Conflicts(conflicts)) => conflicts,
            other => panic!("no conflicts: {other:?}"),
        };
        let first = shown();
        assert_eq!(first.conflicts.len(), 1);
        assert_eq!(first.theirs_label, "dev");

        code.surface.report(CodeSurfaceEvent::Conflict {
            index: 0,
            choice: HunkChoice::Theirs,
        });
        let chosen = shown();
        assert_eq!(chosen.result.text, "b\nend\n");
        assert!(chosen.result.revision > first.result.revision);

        let edit = |shown: &CodeConflicts, length| CodeSurfaceEvent::Edited {
            key: shown.result.key.clone(),
            revision: shown.result.revision,
            edits: vec![cherry_git_domain::TextEdit {
                offset: 0,
                length: 1,
                text: "c".into(),
            }],
            length,
        };
        code.surface.report(edit(&first, 6));
        assert_eq!(shown().result.text, "b\nend\n", "an edit of replaced text");
        code.surface.report(edit(&chosen, 6));
        let edited = shown();
        assert_eq!(edited.result.text, "c\nend\n");
        assert_eq!(edited.result.revision, chosen.result.revision);
        assert!(edited.edited && edited.locked);

        // An edit that does not fit: the whole text is read again.
        code.surface.report(edit(&edited, 99));
        assert!(
            code.surface
                .sent
                .borrow()
                .contains(&CodeSurfaceCommand::SendText(edited.result.key.clone()))
        );
        code.surface.report(CodeSurfaceEvent::Text {
            key: edited.result.key.clone(),
            revision: edited.result.revision,
            text: "whole\n".into(),
        });
        assert_eq!(harness.window.get_resolver_result(), "whole\n");

        code.surface.report(CodeSurfaceEvent::ResetConflicts);
        assert_eq!(shown().result.text, "b\nend\n");
        harness.conflicts.close();
        assert!(!code.code.is_embedded(CodePane::Conflicts));
    }

    #[test]
    fn both_sides_of_a_conflicted_image_are_previewed() {
        use cherry_git_application::MediaRole;

        let harness = conflicted(
            InProgressOperation::Merge,
            &[("a.png", ConflictKind::Binary)],
        );
        let code = crate::code_surface_controller::tests::setup(&harness.window);
        harness.conflicts.set_code(Rc::clone(&code.code));
        harness.conflicts.open();
        code.ready(&harness.window, CodePane::Conflicts);
        assert_eq!(
            crate::code_surface_controller::tests::roles(&code),
            [
                MediaRole::Current("main".into()),
                // Without markers to read it from, the name is unknown.
                MediaRole::Incoming(String::new()),
            ]
        );
        assert!(code.code.is_embedded(CodePane::Conflicts));
        harness.conflicts.side_chosen(true, false);
        assert!(!code.code.is_embedded(CodePane::Conflicts));
    }

    #[test]
    fn banner_shows_the_unfinished_operation() {
        let harness = conflicted(
            InProgressOperation::Rebase { step: 1, total: 3 },
            &[("a.txt", ConflictKind::Content)],
        );
        let banner = harness.window.get_operation_banner();
        assert_eq!(banner.kind, OperationKindData::Rebase);
        assert_eq!((banner.step, banner.total, banner.conflicted), (1, 3, 1));
        // Only Fetch is offered meanwhile.
        let actions = harness.window.get_toolbar_actions();
        assert!(actions.fetch && !actions.pull && !actions.merge && !actions.pop);
    }

    #[test]
    fn resolving_hunks_marks_the_file_resolved() {
        let harness = conflicted(
            InProgressOperation::Merge,
            &[
                ("a.txt", ConflictKind::Content),
                ("b.bin", ConflictKind::Binary),
            ],
        );
        harness.conflicts.open();
        assert!(harness.window.get_resolver_open());
        let resolver = harness.window.get_resolver();
        assert_eq!(resolver.total_count, 2);
        assert_eq!(resolver.theirs_label, "dev");
        assert_eq!(resolver.ours_label, "main");
        assert!(!resolver.can_mark_resolved);
        harness.conflicts.hunk_chosen(0, HunkChoiceView::Theirs);
        assert_eq!(harness.window.get_resolver_result(), "b\nend\n");
        assert!(harness.window.get_resolver().can_mark_resolved);
        harness.conflicts.mark_resolved();
        assert!(
            harness
                .fake
                .calls()
                .contains(&"resolve a.txt \"b\\nend\\n\"".to_owned())
        );
        // The binary file is shown next, with whole-file choices.
        let resolver = harness.window.get_resolver();
        assert_eq!(resolver.resolved_count, 1);
        assert_eq!(resolver.file_kind, ConflictKindData::Binary);
        harness.conflicts.side_chosen(false, false);
        assert!(
            harness
                .fake
                .calls()
                .contains(&"resolve b.bin Theirs".to_owned())
        );
        assert!(harness.window.get_resolver().all_resolved);
    }

    #[test]
    fn hand_edits_replace_the_choices_until_reset() {
        let harness = conflicted(
            InProgressOperation::Merge,
            &[("a.txt", ConflictKind::Content)],
        );
        harness.conflicts.open();
        harness.conflicts.all_chosen(HunkChoiceView::Ours);
        assert_eq!(harness.window.get_resolver_result(), "a\nend\n");
        harness.conflicts.result_edited("mine\n".into());
        assert!(harness.window.get_resolver().edited);
        harness.conflicts.hunk_chosen(0, HunkChoiceView::Theirs);
        assert_eq!(harness.window.get_resolver_result(), "mine\n");
        harness.conflicts.reset_edits();
        assert_eq!(harness.window.get_resolver_result(), "a\nend\n");
        harness.conflicts.result_edited("<<<<<<< x\n".into());
        assert!(harness.window.get_resolver().markers_left);
    }

    #[test]
    fn resolve_failure_shows_a_toast_and_keeps_the_file() {
        let harness = conflicted(
            InProgressOperation::Merge,
            &[("a.txt", ConflictKind::Content)],
        );
        harness.fake.fail("resolve", GitError::GitNotFound);
        harness.conflicts.open();
        harness.conflicts.side_chosen(false, true);
        assert_eq!(
            messages(&harness).last(),
            Some(&ToastMessage::ResolveFailed)
        );
        assert_eq!(harness.window.get_resolver().resolved_count, 0);
        assert!(!harness.window.get_resolver().busy);
    }

    #[test]
    fn continue_finishes_and_closes_the_resolver() {
        let harness = conflicted(InProgressOperation::Merge, &[]);
        harness.conflicts.open();
        finish_in_snapshot(&harness);
        harness.conflicts.continue_operation();
        assert_eq!(harness.fake.calls().last().unwrap(), "continue Merge");
        assert_eq!(
            messages(&harness).last(),
            Some(&ToastMessage::ConflictsFinished)
        );
        assert!(!harness.conflicts.is_open());
        assert!(!harness.window.get_resolver_open());
        assert_eq!(
            harness.window.get_operation_banner().kind,
            OperationKindData::None
        );
    }

    #[test]
    fn continue_with_new_conflicts_reopens_the_resolver() {
        let harness = conflicted(
            InProgressOperation::Rebase { step: 1, total: 2 },
            &[("a.txt", ConflictKind::Content)],
        );
        harness.fake.queue(Ok(IntegrationResult::Conflicts));
        harness.conflicts.continue_operation();
        assert_eq!(
            messages(&harness).last(),
            Some(&ToastMessage::ConflictsFound)
        );
        assert!(harness.conflicts.is_open());
    }

    #[test]
    fn failed_continue_is_reported() {
        let harness = conflicted(InProgressOperation::Merge, &[]);
        harness.fake.fail("continue", GitError::GitNotFound);
        harness.conflicts.continue_operation();
        assert_eq!(
            messages(&harness).last(),
            Some(&ToastMessage::ContinueFailed)
        );
        assert!(!harness.window.get_operation_busy());
    }

    #[test]
    fn finishing_a_popped_stash_drops_it() {
        let harness = conflicted(InProgressOperation::StashApply, &[]);
        harness.conflicts.stash_conflicted("5ta5h".into());
        finish_in_snapshot(&harness);
        harness.conflicts.continue_operation();
        assert_eq!(harness.fake.calls(), vec!["unstage", "drop 5ta5h"]);
    }

    #[test]
    fn resolving_the_last_file_of_a_popped_stash_finishes_it() {
        let harness = conflicted(
            InProgressOperation::StashApply,
            &[("a.txt", ConflictKind::Content)],
        );
        harness.conflicts.stash_conflicted("5ta5h".into());
        harness.conflicts.open();
        harness.conflicts.side_chosen(false, false);
        let calls = harness.fake.calls();
        assert_eq!(calls[calls.len() - 2..], ["unstage", "drop 5ta5h"]);
        assert_eq!(
            messages(&harness).last(),
            Some(&ToastMessage::ConflictsFinished)
        );
        assert!(!harness.conflicts.is_open());
    }

    #[test]
    fn abort_asks_then_aborts() {
        let harness = conflicted(
            InProgressOperation::Merge,
            &[("a.txt", ConflictKind::Content)],
        );
        harness.conflicts.open();
        harness.conflicts.abort_requested();
        assert!(harness.window.get_confirm_open());
        assert_eq!(
            harness.window.get_confirm().operation,
            OperationKindData::Merge
        );
        harness.confirmations.cancel();
        assert!(!harness.fake.calls().contains(&"abort Merge".to_owned()));
        harness.conflicts.abort_requested();
        finish_in_snapshot(&harness);
        harness.confirmations.accept(false);
        assert!(harness.fake.calls().contains(&"abort Merge".to_owned()));
        assert_eq!(messages(&harness).last(), Some(&ToastMessage::Aborted));
        assert!(!harness.conflicts.is_open());
    }

    #[test]
    fn failed_abort_is_reported() {
        let harness = conflicted(InProgressOperation::Merge, &[]);
        harness.fake.fail("abort", GitError::GitNotFound);
        harness.conflicts.abort_requested();
        harness.confirmations.accept(false);
        assert_eq!(messages(&harness).last(), Some(&ToastMessage::AbortFailed));
    }

    #[test]
    fn operation_ending_elsewhere_closes_the_resolver() {
        let harness = conflicted(
            InProgressOperation::Merge,
            &[("a.txt", ConflictKind::Content)],
        );
        harness.conflicts.open();
        assert!(harness.conflicts.is_open());
        finish_in_snapshot(&harness);
        harness.repository.open(fixture_snapshot().root);
        assert!(!harness.conflicts.is_open());
        harness.conflicts.close();
        assert!(!harness.window.get_resolver_open());
    }

    #[test]
    fn without_an_operation_continue_and_abort_do_nothing() {
        let harness = harness_with(None);
        harness.conflicts.continue_operation();
        harness.conflicts.abort_requested();
        assert!(harness.fake.calls().is_empty());
        assert!(!harness.window.get_confirm_open());
    }

    #[test]
    fn listing_and_reading_failures_still_open_the_resolver() {
        let harness = conflicted(
            InProgressOperation::Merge,
            &[("a.txt", ConflictKind::Content)],
        );
        harness.fake.fail("read", GitError::GitNotFound);
        harness.conflicts.open();
        // The file falls back to whole-file choices.
        assert_eq!(
            harness.window.get_resolver().file_kind,
            ConflictKindData::Content
        );
        assert!(crate::bindings::resolver_hunk_count(&harness.window) == 0);
        harness.conflicts.close();
        harness.fake.fail("conflicts", GitError::GitNotFound);
        harness.conflicts.open();
        assert_eq!(harness.window.get_resolver().total_count, 0);
    }
}
