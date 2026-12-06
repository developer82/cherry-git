//! The actions of a commit row's context menu, and the sidebar's commit
//! bookmarks.
//!
//! Branch, Merge, and Rebase open the toolbar's dialogs with the commit
//! picked. Tag, Bookmark, Reset, and Reverse open the commit dialog
//! (`CommitDialogBridge`). Cherry Pick runs at once; Continue and Abort go
//! to the conflict controller. Create Patch and Archive ask where to save
//! (the native save dialog, polled on the UI thread) and then run. Every
//! git action runs on the operation worker through
//! [`OperationController::run`], one at a time.
//!
//! Bookmarks are loaded whenever a repository opens and saved after every
//! change, on the operation worker, without reloading the repository.

use std::path::PathBuf;
use std::rc::Rc;

use cherry_git_application::{
    ApplicationError, IntegrationResult, PushTagOutcome, SaveFilter, archive_file_name,
    patch_file_name, worktree_folder_name,
};
use cherry_git_domain::{ArchiveFormat, Bookmarks, ResetMode, TagName, repository_display_name};
use slint::ComponentHandle;

use super::{Next, OpenDialog, OperationController, Report, failure};
use crate::bindings::{apply_commit_dialog, apply_commit_name_problem, commit_dialog_values};
use crate::presenters::{
    bookmark_name_problem, checked_out_branch, present_commit_dialog, tag_name_problem,
};
use crate::ui::CommitDialogBridge;
use crate::view_models::{
    CommitAction, CommitDialogKind, CommitNameProblem, IntegrateKind, ToastIcon, ToastMessage,
    ToastViewModel, ToolbarAction,
};

/// The commit an action is about.
struct Target {
    root: PathBuf,
    /// The checked-out branch (`None` when detached).
    branch: Option<String>,
    /// Whether an operation is unfinished.
    busy: bool,
    id: String,
    short_id: String,
    subject: String,
}

/// How tagging (and pushing the tag) ended.
enum Tagged {
    Created,
    Pushed,
    PushRejected,
    PushFailed(ApplicationError),
}

impl OperationController {
    /// The commit in history row `index`, with the open repository.
    fn commit_target(&self, index: usize) -> Option<Target> {
        let (id, short_id) = self.parts.repository.commit_ids(index)?;
        self.parts.repository.with_snapshot(|snapshot| {
            let snapshot = snapshot?;
            let subject = snapshot
                .commits
                .iter()
                .find(|commit| commit.id == id)
                .map(|commit| commit.subject.clone())
                .unwrap_or_default();
            Some(Target {
                root: snapshot.root.clone(),
                branch: checked_out_branch(snapshot),
                busy: snapshot.operation.is_some(),
                id,
                short_id,
                subject,
            })
        })
    }

    /// The user chose `action` in the context menu of history row `index`.
    /// Nothing happens for the working-tree row, while another operation
    /// runs, or (for actions starting a merge, rebase, cherry-pick, reset,
    /// or revert) while one is unfinished.
    pub(crate) fn commit_action(self: &Rc<Self>, action: CommitAction, index: usize) {
        match action {
            CommitAction::CopyFullSha => {
                self.parts.repository.copy_full_commit_id(index);
                return;
            }
            CommitAction::CopyLink => {
                self.parts.repository.copy_commit_link(index);
                return;
            }
            CommitAction::CompareWithWorkingTree => {
                self.parts.repository.compare_with_working_tree(index);
                return;
            }
            CommitAction::ContinueCherryPick => {
                self.parts.conflicts.continue_operation();
                return;
            }
            CommitAction::AbortCherryPick => {
                self.parts.conflicts.abort_requested();
                return;
            }
            _ => {}
        }
        if self.parts.toolbar.borrow().running.is_some() {
            return;
        }
        let Some(target) = self.commit_target(index) else {
            return;
        };
        let starts_operation = matches!(
            action,
            CommitAction::Merge
                | CommitAction::Rebase
                | CommitAction::CherryPick
                | CommitAction::Reset
                | CommitAction::Revert
        );
        if starts_operation && target.busy {
            return;
        }
        match action {
            CommitAction::Branch => self.open_create_branch(target.root, Some(target.id)),
            CommitAction::Merge => {
                self.open_integrate(target.root, IntegrateKind::Merge, Some(&target.id));
            }
            CommitAction::Rebase => {
                self.open_integrate(target.root, IntegrateKind::Rebase, Some(&target.id));
            }
            CommitAction::Tag => self.open_commit_dialog(CommitDialogKind::Tag, target),
            CommitAction::Bookmark => self.open_commit_dialog(CommitDialogKind::Bookmark, target),
            CommitAction::Reset => self.open_commit_dialog(CommitDialogKind::Reset, target),
            CommitAction::Revert => self.open_commit_dialog(CommitDialogKind::Revert, target),
            CommitAction::CherryPick => self.cherry_pick(target),
            CommitAction::Patch => self.save_patch(target),
            CommitAction::Archive => self.save_archive(target),
            CommitAction::CreateWorktree => self.create_worktree(target),
            CommitAction::CopyFullSha
            | CommitAction::CopyLink
            | CommitAction::CompareWithWorkingTree
            | CommitAction::ContinueCherryPick
            | CommitAction::AbortCherryPick => {}
        }
    }

    // ── commit dialog ──

    fn open_commit_dialog(&self, kind: CommitDialogKind, target: Target) {
        let bookmark = self.parts.repository.bookmark_name(&target.id);
        let Some(dialog) = self.parts.repository.with_snapshot(|snapshot| {
            snapshot.and_then(|snapshot| {
                present_commit_dialog(kind, snapshot, &target.id, bookmark.as_deref())
            })
        }) else {
            return;
        };
        if let Some(window) = self.parts.window.upgrade() {
            apply_commit_dialog(&window, Some(&dialog));
        }
        *self.dialog.borrow_mut() = Some(OpenDialog::Commit {
            root: target.root,
            kind,
            commit_id: target.id,
            short_id: target.short_id,
            branch: target.branch,
        });
    }

    /// The name in the open commit dialog changed: shows what is wrong
    /// with it.
    pub(crate) fn commit_name_edited(&self, text: &str) {
        let problem = match &*self.dialog.borrow() {
            Some(OpenDialog::Commit {
                kind: CommitDialogKind::Tag,
                ..
            }) => self
                .parts
                .repository
                .with_snapshot(|snapshot| tag_name_problem(text, snapshot)),
            Some(OpenDialog::Commit {
                kind: CommitDialogKind::Bookmark,
                ..
            }) => bookmark_name_problem(text),
            _ => return,
        };
        if let Some(window) = self.parts.window.upgrade() {
            apply_commit_name_problem(&window, problem);
        }
    }

    /// The open commit dialog was confirmed with what the window holds.
    pub(crate) fn commit_dialog_confirmed(self: &Rc<Self>) {
        let Some(window) = self.parts.window.upgrade() else {
            return;
        };
        let (name, message, option, mode) = commit_dialog_values(&window);
        self.commit_dialog_confirmed_with(&name, &message, option, mode);
    }

    /// The open commit dialog was confirmed with `name`, `message`,
    /// `option` (push the tag / only stage the revert), and `mode` (reset).
    /// An invalid name keeps the dialog open.
    pub(crate) fn commit_dialog_confirmed_with(
        self: &Rc<Self>,
        name: &str,
        message: &str,
        option: bool,
        mode: ResetMode,
    ) {
        let problem = match &*self.dialog.borrow() {
            Some(OpenDialog::Commit {
                kind: CommitDialogKind::Tag,
                ..
            }) => self
                .parts
                .repository
                .with_snapshot(|snapshot| tag_name_problem(name, snapshot)),
            Some(OpenDialog::Commit {
                kind: CommitDialogKind::Bookmark,
                ..
            }) => bookmark_name_problem(name),
            Some(OpenDialog::Commit { .. }) => CommitNameProblem::None,
            _ => return,
        };
        if problem != CommitNameProblem::None {
            if let Some(window) = self.parts.window.upgrade() {
                apply_commit_name_problem(&window, problem);
            }
            return;
        }
        let Some(OpenDialog::Commit {
            root,
            kind,
            commit_id,
            short_id,
            branch,
        }) = self.dialog.borrow_mut().take()
        else {
            return;
        };
        self.close_dialogs();
        match kind {
            CommitDialogKind::Tag => {
                if let Ok(tag) = TagName::parse(name) {
                    self.tag(root, tag, commit_id, message.to_owned(), option, branch);
                }
            }
            CommitDialogKind::Bookmark => self.bookmark(root, name.to_owned(), commit_id),
            CommitDialogKind::Reset => self.reset(root, commit_id, short_id, mode),
            CommitDialogKind::Revert => self.revert(root, commit_id, short_id, option),
        }
    }

    // ── git actions ──

    fn tag(
        self: &Rc<Self>,
        root: PathBuf,
        tag: TagName,
        commit: String,
        message: String,
        push: bool,
        branch: Option<String>,
    ) {
        let create = self.parts.services.create_tag.clone();
        let push_tag = self.parts.services.push_tag.clone();
        let job_root = root.clone();
        let label = tag.to_string();
        let progress = push.then(|| (ToastMessage::Pushing, label.clone()));
        self.run(
            ToolbarAction::CommitAction,
            root,
            progress,
            Box::new(move |cancel| {
                create.execute(&job_root, &tag, &commit, &message)?;
                if !push {
                    return Ok(Tagged::Created);
                }
                Ok(
                    match push_tag.execute(&job_root, branch.as_deref(), &tag, cancel) {
                        Ok(PushTagOutcome::Pushed(_)) => Tagged::Pushed,
                        Ok(PushTagOutcome::Rejected) => Tagged::PushRejected,
                        Err(error) => Tagged::PushFailed(error),
                    },
                )
            }),
            Box::new(move |result| match result {
                Ok(Tagged::Created) => Next::Report(Report::new(
                    ToastMessage::TagCreated,
                    label,
                    ToastIcon::Success,
                )),
                Ok(Tagged::Pushed) => Next::Report(Report::new(
                    ToastMessage::TagCreatedAndPushed,
                    label,
                    ToastIcon::Success,
                )),
                Ok(Tagged::PushRejected) => Next::Report(Report::new(
                    ToastMessage::TagPushRejected,
                    label,
                    ToastIcon::Warning,
                )),
                Ok(Tagged::PushFailed(error)) => {
                    failure(&error, ToastMessage::TagPushFailed, label, None)
                }
                Err(error) => failure(&error, ToastMessage::TagCreateFailed, label, None),
            }),
        );
    }

    fn reset(self: &Rc<Self>, root: PathBuf, commit: String, short_id: String, mode: ResetMode) {
        let command = self.parts.services.reset.clone();
        let job_root = root.clone();
        self.run(
            ToolbarAction::CommitAction,
            root,
            None,
            Box::new(move |_| command.execute(&job_root, &commit, mode)),
            Box::new(move |result| match result {
                Ok(()) => Next::Report(Report::new(
                    ToastMessage::BranchReset,
                    short_id,
                    ToastIcon::Success,
                )),
                Err(error) => failure(&error, ToastMessage::ResetFailed, short_id, None),
            }),
        );
    }

    fn revert(self: &Rc<Self>, root: PathBuf, commit: String, short_id: String, no_commit: bool) {
        let command = self.parts.services.revert.clone();
        let job_root = root.clone();
        self.run(
            ToolbarAction::CommitAction,
            root,
            None,
            Box::new(move |_| command.execute(&job_root, &commit, no_commit)),
            Box::new(move |result| match result {
                Ok(IntegrationResult::Completed) => Next::Report(Report::new(
                    if no_commit {
                        ToastMessage::RevertStaged
                    } else {
                        ToastMessage::Reverted
                    },
                    short_id,
                    ToastIcon::Success,
                )),
                Ok(IntegrationResult::UpToDate) => Next::Report(Report::new(
                    ToastMessage::UpToDate,
                    short_id,
                    ToastIcon::Info,
                )),
                Ok(IntegrationResult::Conflicts) => Next::Conflicts,
                Err(error) => failure(&error, ToastMessage::RevertFailed, short_id, None),
            }),
        );
    }

    fn cherry_pick(self: &Rc<Self>, target: Target) {
        let command = self.parts.services.cherry_pick.clone();
        let job_root = target.root.clone();
        let (commit, short_id) = (target.id, target.short_id);
        self.run(
            ToolbarAction::CommitAction,
            target.root,
            None,
            Box::new(move |_| command.execute(&job_root, &commit)),
            Box::new(move |result| match result {
                Ok(IntegrationResult::Completed) => Next::Report(Report::new(
                    ToastMessage::CherryPicked,
                    short_id,
                    ToastIcon::Success,
                )),
                Ok(IntegrationResult::UpToDate) => Next::Report(Report::new(
                    ToastMessage::UpToDate,
                    short_id,
                    ToastIcon::Info,
                )),
                Ok(IntegrationResult::Conflicts) => Next::Conflicts,
                Err(error) => failure(&error, ToastMessage::CherryPickFailed, short_id, None),
            }),
        );
    }

    /// Asks where to save, then runs `save` with the chosen path; `save`
    /// returns the file name for the toasts.
    fn save_as(
        self: &Rc<Self>,
        root: PathBuf,
        file_name: &str,
        filters: Vec<SaveFilter>,
        save: impl FnOnce(&Rc<Self>, PathBuf, PathBuf) + 'static,
    ) {
        let picked = self
            .parts
            .save_picker
            .pick_save(Some(&root), file_name, &filters);
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            if let Some(path) = picked.await {
                save(&this, root, path);
            }
        }));
    }

    /// Localized names of the save dialog's filters: patch, zip, tarball.
    fn filter_names(&self) -> (String, String, String) {
        self.parts.window.upgrade().map_or_else(
            || ("Patch".into(), "Zip".into(), "Tarball".into()),
            |window| {
                let bridge = window.global::<CommitDialogBridge>();
                (
                    bridge.get_patch_filter().into(),
                    bridge.get_zip_filter().into(),
                    bridge.get_tarball_filter().into(),
                )
            },
        )
    }

    fn save_patch(self: &Rc<Self>, target: Target) {
        let (patch, _, _) = self.filter_names();
        let file_name = patch_file_name(&target.short_id, &target.subject);
        let filters = vec![SaveFilter {
            name: patch,
            extensions: vec!["patch".into()],
        }];
        let commit = target.id;
        self.save_as(target.root, &file_name, filters, move |this, root, path| {
            let command = this.parts.services.create_patch.clone();
            let job_root = root.clone();
            let label = display_name(&path);
            this.run(
                ToolbarAction::CommitAction,
                root,
                None,
                Box::new(move |_| command.execute(&job_root, &commit, &path)),
                Box::new(move |result| match result {
                    Ok(()) => Next::Report(Report::new(
                        ToastMessage::PatchSaved,
                        label,
                        ToastIcon::Success,
                    )),
                    Err(error) => failure(&error, ToastMessage::PatchFailed, label, None),
                }),
            );
        });
    }

    fn save_archive(self: &Rc<Self>, target: Target) {
        let (_, zip, tarball) = self.filter_names();
        let repository = repository_display_name(&target.root);
        let file_name = archive_file_name(&repository, &target.short_id, ArchiveFormat::Zip);
        let filters = vec![
            SaveFilter {
                name: zip,
                extensions: vec!["zip".into()],
            },
            SaveFilter {
                name: tarball,
                extensions: vec!["tar.gz".into(), "tgz".into()],
            },
        ];
        let commit = target.id;
        self.save_as(target.root, &file_name, filters, move |this, root, path| {
            let command = this.parts.services.archive.clone();
            let job_root = root.clone();
            let label = display_name(&path);
            this.run(
                ToolbarAction::CommitAction,
                root,
                None,
                Box::new(move |_| command.execute(&job_root, &commit, &path)),
                Box::new(move |result| match result {
                    Ok(_) => Next::Report(Report::new(
                        ToastMessage::ArchiveSaved,
                        label,
                        ToastIcon::Success,
                    )),
                    Err(error) => failure(&error, ToastMessage::ArchiveFailed, label, None),
                }),
            );
        });
    }

    /// Adds a worktree for `agent` beside the open repository `root` on a
    /// new branch (see [`cherry_git_application::CreateWorktree::execute_for_agent`]),
    /// reports it, reloads the repository (so the sidebar lists it), and
    /// then tells `created` where it is. Failures are reported in a toast.
    pub(crate) fn create_agent_worktree(
        self: &Rc<Self>,
        root: PathBuf,
        agent: cherry_git_domain::AiAgent,
        created: Box<dyn FnOnce(PathBuf)>,
    ) {
        let command = self.parts.services.create_worktree.clone();
        let job_root = root.clone();
        let folder = format!("{}.worktrees", repository_display_name(&root));
        self.run(
            ToolbarAction::CommitAction,
            root,
            None,
            Box::new(move |_| command.execute_for_agent(&job_root, agent)),
            Box::new(move |result| match result {
                Ok(path) => {
                    let label = display_name(&path);
                    Next::Report(
                        Report::new(ToastMessage::WorktreeCreated, label, ToastIcon::Success)
                            .then(Some(Box::new(move || created(path)))),
                    )
                }
                Err(error) => failure(&error, ToastMessage::WorktreeFailed, folder, None),
            }),
        );
    }

    /// Asks where to add a worktree (beside the repository, named after it
    /// and the commit), then adds it with the commit checked out.
    fn create_worktree(self: &Rc<Self>, target: Target) {
        let repository = repository_display_name(&target.root);
        let folder_name = worktree_folder_name(&repository, &target.short_id);
        let directory = target.root.parent().unwrap_or(&target.root).to_owned();
        let picked = self
            .parts
            .save_picker
            .pick_save(Some(&directory), &folder_name, &[]);
        let this = Rc::clone(self);
        let Target { root, id, .. } = target;
        (self.parts.spawn)(Box::pin(async move {
            let Some(path) = picked.await else {
                return;
            };
            let command = this.parts.services.create_worktree.clone();
            let job_root = root.clone();
            let label = display_name(&path);
            this.run(
                ToolbarAction::CommitAction,
                root,
                None,
                Box::new(move |_| command.execute(&job_root, &id, &path)),
                Box::new(move |result| match result {
                    Ok(()) => Next::Report(Report::new(
                        ToastMessage::WorktreeCreated,
                        label,
                        ToastIcon::Success,
                    )),
                    Err(error) => failure(&error, ToastMessage::WorktreeFailed, label, None),
                }),
            );
        }));
    }

    // ── bookmarks ──

    /// Loads the open repository's bookmarks (after it opened).
    pub(crate) fn load_bookmarks(self: &Rc<Self>) {
        let Some((root, _, _)) = self.repository() else {
            return;
        };
        let command = self.parts.services.bookmarks.clone();
        let job_root = root.clone();
        self.change_bookmarks(root, move || command.load(&job_root), None);
    }

    fn bookmark(self: &Rc<Self>, root: PathBuf, name: String, commit: String) {
        let command = self.parts.services.bookmarks.clone();
        let job_root = root.clone();
        let label = name.trim().to_owned();
        self.change_bookmarks(
            root,
            move || command.set(&job_root, &name, &commit),
            Some((ToastMessage::BookmarkAdded, label)),
        );
    }

    /// The user chose "Remove bookmark" for row `index` of the sidebar's
    /// Bookmarks section.
    pub(crate) fn remove_bookmark(self: &Rc<Self>, index: usize) {
        let (Some(bookmark), Some((root, _, _))) =
            (self.parts.repository.bookmark_row(index), self.repository())
        else {
            return;
        };
        let command = self.parts.services.bookmarks.clone();
        let job_root = root.clone();
        self.change_bookmarks(
            root,
            move || command.remove(&job_root, &bookmark.commit_id),
            Some((ToastMessage::BookmarkRemoved, bookmark.name)),
        );
    }

    /// The user picked row `index` of the sidebar's Bookmarks section:
    /// selects and reveals its commit, or says it is not in the loaded
    /// history.
    pub(crate) fn select_bookmark(self: &Rc<Self>, index: usize) {
        let Some(bookmark) = self.parts.repository.bookmark_row(index) else {
            return;
        };
        if !self.parts.repository.select_commit(&bookmark.commit_id) {
            self.parts.toasts.show(
                ToastViewModel::new(
                    ToastMessage::BookmarkNotInHistory,
                    bookmark.name,
                    ToastIcon::Info,
                )
                .dismissable(),
                None,
            );
        }
    }

    /// Runs `job` on the worker and shows the bookmarks it returns (if the
    /// repository at `root` is still open), then the `done` toast; a
    /// failure shows an error toast instead.
    fn change_bookmarks(
        self: &Rc<Self>,
        root: PathBuf,
        job: impl FnOnce() -> Result<Bookmarks, ApplicationError> + Send + 'static,
        done: Option<(ToastMessage, String)>,
    ) {
        let result = self.parts.worker.run(job);
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let Some(result) = result.await else { return };
            let toast = match result {
                Ok(bookmarks) => {
                    if this.repository().is_some_and(|(open, _, _)| open == root) {
                        this.parts.repository.set_bookmarks(bookmarks);
                    }
                    done.map(|(message, arg)| ToastViewModel::new(message, arg, ToastIcon::Success))
                }
                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "bookmarks could not be read or saved"
                    );
                    Some(ToastViewModel::new(
                        ToastMessage::BookmarkFailed,
                        "",
                        ToastIcon::Error,
                    ))
                }
            };
            if let Some(toast) = toast {
                this.parts.toasts.show(toast.dismissable(), None);
            }
        }));
    }
}

/// The file name of `path`, for toasts.
fn display_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use cherry_git_application::GitError;
    use cherry_git_domain::{Bookmark, InProgressOperation};

    use super::*;
    use crate::operation_controller::tests::{Harness, harness, harness_with, last_toast};
    use crate::presenters::fixtures::fixture_snapshot;

    /// History row of the fixture's commit used in these tests.
    const ROW: usize = 2;

    fn commit(harness: &Harness) -> (String, String) {
        harness.repository.commit_ids(ROW).expect("a commit row")
    }

    /// Message and text of the newest toast.
    fn toast(harness: &Harness) -> (ToastMessage, String) {
        let (message, arg, _) = last_toast(harness);
        (message, arg)
    }

    fn bridge(harness: &Harness) -> CommitDialogBridge<'_> {
        harness.window.global::<CommitDialogBridge>()
    }

    #[test]
    fn the_working_tree_row_and_missing_rows_do_nothing() {
        let harness = harness();
        for action in [
            CommitAction::Tag,
            CommitAction::CherryPick,
            CommitAction::Patch,
        ] {
            harness.operations.commit_action(action, 0);
            harness.operations.commit_action(action, 500);
        }
        assert!(harness.fake.calls().is_empty());
        assert!(!bridge(&harness).get_open());
        assert!(harness.save_picker.requests.borrow().is_empty());
    }

    #[test]
    fn branch_merge_and_rebase_open_their_dialogs_at_the_commit() {
        let harness = harness();
        let (id, short) = commit(&harness);
        // The checked-out commit starts at HEAD; another commit at itself.
        harness.operations.commit_action(CommitAction::Branch, ROW);
        assert_eq!(harness.window.get_create_branch_base(), 0);
        harness.operations.dialog_cancelled();
        let (other, _) = harness.repository.commit_ids(ROW + 1).unwrap();
        harness
            .operations
            .commit_action(CommitAction::Branch, ROW + 1);
        assert!(harness.window.get_create_branch_open());
        let base = usize::try_from(harness.window.get_create_branch_base()).unwrap();
        harness
            .operations
            .create_branch_confirmed("feature/x", base, false);
        assert_eq!(
            harness.fake.calls(),
            [format!("branch feature/x {other} false")]
        );

        harness.operations.commit_action(CommitAction::Merge, ROW);
        assert!(harness.window.get_integrate_open());
        assert_eq!(harness.window.get_integrate_branch(), 0);
        harness.operations.integrate_confirmed(
            0,
            cherry_git_domain::MergeMode::NoFastForward,
            false,
        );
        assert_eq!(
            harness.fake.calls()[1],
            format!("merge {id} NoFastForward false")
        );
        assert_eq!(last_toast(&harness).1, short);

        harness.operations.commit_action(CommitAction::Rebase, ROW);
        assert!(harness.window.get_integrate().rebase);
        harness
            .operations
            .integrate_confirmed(0, cherry_git_domain::MergeMode::default(), true);
        assert_eq!(harness.fake.calls()[2], format!("rebase {id} true"));
    }

    #[test]
    fn cherry_pick_runs_and_reports_each_result() {
        let harness = harness();
        let (id, short) = commit(&harness);
        harness
            .operations
            .commit_action(CommitAction::CherryPick, ROW);
        assert_eq!(harness.fake.calls(), [format!("cherry-pick {id}")]);
        assert_eq!(toast(&harness), (ToastMessage::CherryPicked, short.clone()));
        harness.fake.queue(Ok(IntegrationResult::UpToDate));
        harness
            .operations
            .commit_action(CommitAction::CherryPick, ROW);
        assert_eq!(last_toast(&harness).0, ToastMessage::UpToDate);
        harness.fake.queue(Ok(IntegrationResult::Conflicts));
        harness
            .operations
            .commit_action(CommitAction::CherryPick, ROW);
        assert_eq!(last_toast(&harness).0, ToastMessage::ConflictsFound);
        harness.fake.fail("cherry-pick", GitError::GitNotFound);
        harness
            .operations
            .commit_action(CommitAction::CherryPick, ROW);
        assert_eq!(last_toast(&harness).0, ToastMessage::CherryPickFailed);
    }

    #[test]
    fn actions_starting_an_operation_wait_for_the_unfinished_one() {
        let mut snapshot = fixture_snapshot();
        snapshot.operation = Some(InProgressOperation::CherryPick);
        let harness = harness_with(Some(snapshot));
        for action in [
            CommitAction::Merge,
            CommitAction::Rebase,
            CommitAction::CherryPick,
            CommitAction::Reset,
            CommitAction::Revert,
        ] {
            harness.operations.commit_action(action, ROW);
        }
        assert!(harness.fake.calls().is_empty());
        assert!(!harness.window.get_integrate_open() && !bridge(&harness).get_open());
        // Continue and Abort go to the conflict controller.
        harness
            .operations
            .commit_action(CommitAction::ContinueCherryPick, ROW);
        assert_eq!(harness.fake.calls(), ["continue CherryPick"]);
        harness
            .operations
            .commit_action(CommitAction::AbortCherryPick, ROW);
        assert!(harness.window.get_confirm_open(), "abort asks first");
        // Tagging still works.
        harness.operations.commit_action(CommitAction::Tag, ROW);
        assert!(bridge(&harness).get_open());
    }

    #[test]
    fn tags_are_checked_created_and_optionally_pushed() {
        let harness = harness();
        let (id, _) = commit(&harness);
        harness.operations.commit_action(CommitAction::Tag, ROW);
        let dialog = bridge(&harness);
        assert!(dialog.get_open());
        assert_eq!(dialog.get_kind(), crate::ui::CommitDialogKind::Tag);
        assert_eq!(dialog.get_problem(), crate::ui::CommitNameProblem::Empty);
        harness.operations.commit_name_edited("bad name");
        assert_eq!(
            dialog.get_problem(),
            crate::ui::CommitNameProblem::InvalidCharacter
        );
        // An invalid name keeps the dialog open.
        harness
            .operations
            .commit_dialog_confirmed_with("bad name", "", false, ResetMode::Mixed);
        assert!(dialog.get_open());
        harness.operations.commit_name_edited("v9");
        assert_eq!(dialog.get_problem(), crate::ui::CommitNameProblem::None);
        harness
            .operations
            .commit_dialog_confirmed_with("v9", " Release ", true, ResetMode::Mixed);
        assert!(!dialog.get_open());
        assert_eq!(
            harness.fake.calls(),
            [
                format!("tag v9 {id} Some(\"Release\")"),
                "push-tag origin v9".to_owned()
            ]
        );
        assert_eq!(last_toast(&harness).0, ToastMessage::TagCreatedAndPushed);

        harness.operations.commit_action(CommitAction::Tag, ROW);
        harness
            .operations
            .commit_dialog_confirmed_with("v10", "", false, ResetMode::Mixed);
        assert_eq!(last_toast(&harness).0, ToastMessage::TagCreated);

        harness.fake.fail(
            "push-tag",
            GitError::Rejected {
                message: String::new(),
            },
        );
        harness.operations.commit_action(CommitAction::Tag, ROW);
        harness
            .operations
            .commit_dialog_confirmed_with("v11", "", true, ResetMode::Mixed);
        assert_eq!(last_toast(&harness).0, ToastMessage::TagPushRejected);

        harness.fake.fail("push-tag", GitError::GitNotFound);
        harness.operations.commit_action(CommitAction::Tag, ROW);
        harness
            .operations
            .commit_dialog_confirmed_with("v12", "", true, ResetMode::Mixed);
        assert_eq!(last_toast(&harness).0, ToastMessage::TagPushFailed);

        harness.fake.fail("tag", GitError::GitNotFound);
        harness.operations.commit_action(CommitAction::Tag, ROW);
        harness
            .operations
            .commit_dialog_confirmed_with("v13", "", true, ResetMode::Mixed);
        assert_eq!(last_toast(&harness).0, ToastMessage::TagCreateFailed);
    }

    #[test]
    fn reset_and_revert_run_with_the_chosen_options() {
        let harness = harness();
        let (id, short) = commit(&harness);
        harness.operations.commit_action(CommitAction::Reset, ROW);
        assert_eq!(
            bridge(&harness).get_kind(),
            crate::ui::CommitDialogKind::Reset
        );
        assert_eq!(bridge(&harness).get_mode_index(), 1, "mixed by default");
        // Name edits mean nothing here.
        harness.operations.commit_name_edited("x");
        harness
            .operations
            .commit_dialog_confirmed_with("", "", false, ResetMode::Hard);
        assert_eq!(toast(&harness), (ToastMessage::BranchReset, short));

        harness.operations.commit_action(CommitAction::Revert, ROW);
        harness
            .operations
            .commit_dialog_confirmed_with("", "", true, ResetMode::Mixed);
        assert_eq!(last_toast(&harness).0, ToastMessage::RevertStaged);
        harness.operations.commit_action(CommitAction::Revert, ROW);
        harness
            .operations
            .commit_dialog_confirmed_with("", "", false, ResetMode::Mixed);
        assert_eq!(last_toast(&harness).0, ToastMessage::Reverted);
        assert_eq!(
            harness.fake.calls(),
            [
                format!("reset {id} Hard"),
                format!("revert {id} true"),
                format!("revert {id} false"),
            ]
        );
        harness.fake.queue(Ok(IntegrationResult::UpToDate));
        harness.operations.commit_action(CommitAction::Revert, ROW);
        harness
            .operations
            .commit_dialog_confirmed_with("", "", true, ResetMode::Mixed);
        assert_eq!(last_toast(&harness).0, ToastMessage::UpToDate);
        harness.fake.queue(Ok(IntegrationResult::Conflicts));
        harness.operations.commit_action(CommitAction::Revert, ROW);
        harness
            .operations
            .commit_dialog_confirmed_with("", "", false, ResetMode::Mixed);
        assert_eq!(last_toast(&harness).0, ToastMessage::ConflictsFound);
        harness.fake.fail("revert", GitError::GitNotFound);
        harness.operations.commit_action(CommitAction::Revert, ROW);
        harness
            .operations
            .commit_dialog_confirmed_with("", "", false, ResetMode::Mixed);
        assert_eq!(last_toast(&harness).0, ToastMessage::RevertFailed);
        harness.fake.fail("reset", GitError::GitNotFound);
        harness.operations.commit_action(CommitAction::Reset, ROW);
        harness
            .operations
            .commit_dialog_confirmed_with("", "", false, ResetMode::Soft);
        assert_eq!(last_toast(&harness).0, ToastMessage::ResetFailed);
    }

    #[test]
    fn confirming_without_a_commit_dialog_does_nothing() {
        let harness = harness();
        harness
            .operations
            .commit_dialog_confirmed_with("v1", "", false, ResetMode::Mixed);
        harness.operations.commit_name_edited("v1");
        harness.operations.commit_dialog_confirmed();
        assert!(harness.fake.calls().is_empty());
        // Cancelling closes the dialog.
        harness.operations.commit_action(CommitAction::Reset, ROW);
        harness.operations.dialog_cancelled();
        assert!(!bridge(&harness).get_open());
        harness
            .operations
            .commit_dialog_confirmed_with("", "", false, ResetMode::Hard);
        assert!(harness.fake.calls().is_empty());
    }

    #[test]
    fn patches_and_archives_are_saved_where_the_user_chooses() {
        let harness = harness();
        let (id, short) = commit(&harness);
        // Cancelling the save dialog does nothing.
        harness.operations.commit_action(CommitAction::Patch, ROW);
        assert!(harness.fake.calls().is_empty());
        let (name, filters) = harness.save_picker.requests.borrow()[0].clone();
        assert!(name.starts_with(&short) && name.ends_with(".patch"));
        assert_eq!(filters, 1);

        *harness.save_picker.answer.borrow_mut() = Some("/out/fix.patch".into());
        harness.operations.commit_action(CommitAction::Patch, ROW);
        assert_eq!(
            toast(&harness),
            (ToastMessage::PatchSaved, "fix.patch".to_owned())
        );
        *harness.save_picker.answer.borrow_mut() = Some("/out/repo.tar.gz".into());
        harness.operations.commit_action(CommitAction::Archive, ROW);
        assert_eq!(last_toast(&harness).0, ToastMessage::ArchiveSaved);
        let (name, filters) = harness.save_picker.requests.borrow()[2].clone();
        assert!(name.ends_with(&format!("{short}.zip")));
        assert_eq!(filters, 2);
        assert_eq!(
            harness.fake.calls(),
            [
                format!("patch {id} /out/fix.patch"),
                format!("archive {id} /out/repo.tar.gz TarGz"),
            ]
        );
        harness.fake.fail("patch", GitError::GitNotFound);
        harness.operations.commit_action(CommitAction::Patch, ROW);
        assert_eq!(last_toast(&harness).0, ToastMessage::PatchFailed);
        harness.fake.fail("archive", GitError::GitNotFound);
        harness.operations.commit_action(CommitAction::Archive, ROW);
        assert_eq!(last_toast(&harness).0, ToastMessage::ArchiveFailed);
    }

    #[test]
    fn worktrees_are_added_where_the_user_chooses() {
        let harness = harness();
        let (id, short) = commit(&harness);
        // Cancelling the save dialog does nothing.
        harness
            .operations
            .commit_action(CommitAction::CreateWorktree, ROW);
        assert!(harness.fake.calls().is_empty());
        let (name, filters) = harness.save_picker.requests.borrow()[0].clone();
        assert!(name.ends_with(&format!("-{short}")), "{name}");
        assert_eq!(filters, 0);

        *harness.save_picker.answer.borrow_mut() = Some("/out/repo-wt".into());
        harness
            .operations
            .commit_action(CommitAction::CreateWorktree, ROW);
        assert_eq!(
            toast(&harness),
            (ToastMessage::WorktreeCreated, "repo-wt".to_owned())
        );
        assert_eq!(
            harness.fake.calls(),
            [format!("worktree {id} /out/repo-wt")]
        );
        harness.fake.fail("worktree", GitError::GitNotFound);
        harness
            .operations
            .commit_action(CommitAction::CreateWorktree, ROW);
        assert_eq!(last_toast(&harness).0, ToastMessage::WorktreeFailed);
        // The working-tree row has no commit to check out.
        harness
            .operations
            .commit_action(CommitAction::CreateWorktree, 0);
        assert_eq!(harness.save_picker.requests.borrow().len(), 3);
    }

    #[test]
    fn agent_worktrees_are_added_beside_the_repository_then_reported() {
        let harness = harness();
        let parent = tempfile::tempdir().unwrap();
        let root = parent.path().join("orbit");
        let created = Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = Rc::clone(&created);
        harness.operations.create_agent_worktree(
            root.clone(),
            cherry_git_domain::AiAgent::Codex,
            Box::new(move |path| sink.borrow_mut().push(path)),
        );
        let expected = parent.path().join("orbit.worktrees").join("codex-1");
        assert_eq!(*created.borrow(), vec![expected.clone()]);
        assert_eq!(
            toast(&harness),
            (ToastMessage::WorktreeCreated, "codex-1".to_owned())
        );
        assert_eq!(
            harness.fake.calls(),
            [format!(
                "worktree-branch agent/codex-1 {}",
                expected.display()
            )]
        );

        // Failures (git refuses every number tried) are reported; no tab
        // opens.
        for _ in 0..5 {
            harness.fake.fail("worktree-branch", GitError::GitNotFound);
        }
        harness.operations.create_agent_worktree(
            root,
            cherry_git_domain::AiAgent::Codex,
            Box::new(|_| panic!("no worktree was made")),
        );
        let (message, arg, _) = last_toast(&harness);
        assert_eq!(
            (message, arg),
            (ToastMessage::WorktreeFailed, "orbit.worktrees".to_owned())
        );
    }

    #[test]
    fn comparing_shows_the_commit_against_the_working_tree() {
        let harness = harness();
        harness
            .operations
            .commit_action(CommitAction::CompareWithWorkingTree, ROW);
        assert!(
            harness.fake.calls().is_empty(),
            "nothing runs on the repository"
        );
        assert!(harness.window.get_details_open());
        assert!(
            !slint::Model::iter(&harness.window.get_commits()).any(|row| row.selected),
            "the comparison is not a history row"
        );
    }

    #[test]
    fn bookmarks_are_added_listed_picked_and_removed() {
        let harness = harness();
        let (id, _) = commit(&harness);
        harness
            .operations
            .commit_action(CommitAction::Bookmark, ROW);
        let dialog = bridge(&harness);
        assert_eq!(dialog.get_kind(), crate::ui::CommitDialogKind::Bookmark);
        assert!(!dialog.get_name().is_empty(), "named after the subject");
        harness.operations.commit_name_edited("  ");
        assert_eq!(dialog.get_problem(), crate::ui::CommitNameProblem::Empty);
        harness.operations.commit_dialog_confirmed_with(
            " Good build ",
            "",
            false,
            ResetMode::Mixed,
        );
        assert_eq!(
            toast(&harness),
            (ToastMessage::BookmarkAdded, "Good build".to_owned())
        );
        assert_eq!(
            harness.repository.bookmark_name(&id).as_deref(),
            Some("Good build")
        );
        // Bookmarking it again starts from its name.
        harness
            .operations
            .commit_action(CommitAction::Bookmark, ROW);
        assert_eq!(dialog.get_name(), "Good build");
        harness.operations.dialog_cancelled();

        // Reloading reads the saved bookmarks back.
        harness.repository.set_bookmarks(Bookmarks::default());
        harness.operations.load_bookmarks();
        assert_eq!(harness.repository.bookmark_row(0).unwrap().commit_id, id);

        // Picking selects the commit; a commit outside the history says so.
        harness.operations.select_bookmark(0);
        assert_eq!(
            harness.repository.selected_commit().as_deref(),
            Some(id.as_str())
        );
        harness
            .repository
            .set_bookmarks(Bookmarks::from_entries([Bookmark {
                name: "Gone".into(),
                commit_id: "ffffffffffffffff".into(),
            }]));
        harness.operations.select_bookmark(0);
        assert_eq!(
            toast(&harness),
            (ToastMessage::BookmarkNotInHistory, "Gone".to_owned())
        );
        harness.operations.select_bookmark(9);

        harness.operations.load_bookmarks();
        harness.operations.remove_bookmark(0);
        assert_eq!(last_toast(&harness).0, ToastMessage::BookmarkRemoved);
        assert!(harness.repository.bookmark_row(0).is_none());
        harness.operations.remove_bookmark(0);
    }

    #[test]
    fn bookmark_storage_failures_are_reported() {
        let harness = harness();
        harness
            .fake
            .bookmarks_fail
            .store(true, std::sync::atomic::Ordering::SeqCst);
        harness.operations.load_bookmarks();
        assert_eq!(last_toast(&harness).0, ToastMessage::BookmarkFailed);
        harness
            .operations
            .commit_action(CommitAction::Bookmark, ROW);
        harness
            .operations
            .commit_dialog_confirmed_with("Name", "", false, ResetMode::Mixed);
        assert_eq!(last_toast(&harness).0, ToastMessage::BookmarkFailed);
    }

    #[test]
    fn file_names_for_toasts_are_the_last_path_part() {
        assert_eq!(display_name(Path::new("/out/a.patch")), "a.patch");
        assert_eq!(display_name(Path::new("/")), "/");
    }
}
