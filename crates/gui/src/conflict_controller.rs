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
    AbortOperation, ApplicationError, FinishConflicts, IntegrationResult, LoadConflictFile,
    LoadConflicts, Resolution, ResolveConflict,
};
use cherry_git_domain::{ConflictSide, InProgressOperation};

use crate::bindings::{apply_banner, apply_resolver};
use crate::operation_controller::Confirmations;
use crate::presenters::{
    branch_label, hunk_choice, operation_kind, present_banner, present_resolver,
};
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::state::conflicts::{ConflictSession, LoadRequest};
use crate::toast_controller::ToastController;
use crate::ui::MainWindow;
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
        })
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
    }

    fn render(&self) {
        let view = self.session.borrow().as_ref().map(present_resolver);
        if let Some(window) = self.parts.window.upgrade() {
            apply_resolver(&window, view.as_ref());
        }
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
    use cherry_git_domain::{ConflictKind, ConflictedFile};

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
