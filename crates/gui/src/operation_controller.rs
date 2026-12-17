//! The toolbar's repository operations: fetch, pull, push, new branch,
//! merge, rebase, stash, and pop.
//!
//! Flow: a toolbar click either opens a dialog (new branch, merge, rebase,
//! stash; pull with uncommitted changes asks first) or starts the
//! operation. Operations run one at a time on the operation worker, so
//! history browsing (on the repository worker) stays responsive; network
//! operations show a progress toast with Cancel. The outcome is shown as a
//! toast (with follow-up actions where useful, e.g. Merge / Rebase after a
//! diverged pull, Pull / Force push after a rejected push), conflicts open
//! the resolver, and the repository is reloaded.
//!
//! Push to… opens a dialog for choosing the remote branch (see
//! [`push_to`]).
//!
//! Merge in a sidebar branch's context menu merges that branch into the
//! checked-out one at once, without the dialog.
//!
//! A commit row's context menu acts on that commit (see
//! [`commit_actions`]): branch, tag, bookmark, merge, rebase, cherry-pick,
//! reset, revert, patch, archive, and copying its full id.
//!
//! Thread ownership: the [`OperationController`], [`Confirmations`], and
//! their state live on the UI thread; no borrow is held across work or UI
//! callbacks.

mod commit_actions;
mod push_to;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use cherry_git_application::{
    AddRemote, ApplicationError, ApplyStash, ArchiveCommit, BackgroundFetch, BranchDeletion,
    CancellationToken, CherryPick, CreateBranch, CreatePatch, CreateTag, CreateWorktree,
    DeleteBranch, DeleteRemoteBranch, DropStash, Fetch, GitError, IntegrationResult,
    ManageBookmarks, Merge, PopStash, PrepareBranchDeletion, PreparePush, Pull, PullOutcome, Push,
    PushOutcome, PushTag, Rebase, RemoteBranchRef, RemoveWorktree, ResetBranch, RevertCommit,
    SaveFilePicker, StashChanges,
};
use cherry_git_domain::{
    BranchName, BranchProfile, MergeMode, PullStrategy, RemoteName, RemoteUrl, UpstreamState,
};

use crate::bindings::{
    apply_add_remote, apply_branch_name_problem, apply_commit_dialog, apply_confirm,
    apply_create_branch, apply_integrate_dialog, apply_push_confirm, apply_push_to,
    apply_push_to_create, apply_remote_problem, apply_stash_dialog, apply_toolbar,
};
use crate::conflict_controller::ConflictController;
use crate::presenters::{
    PushToForm, action_states, branch_name_problem, checked_out_branch, present_add_remote,
    present_create_branch, present_integrate_dialog, present_stash_dialog, profile_badge,
    remote_problem,
};
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::toast_controller::{ToastActionHandler, ToastController};
use crate::ui::MainWindow;
use crate::view_models::{
    BranchBase, CommitDialogKind, CommitKind, ConfirmKind, IntegrateKind, ToastActionKind,
    ToastIcon, ToastMessage, ToastViewModel, ToolbarAction, ToolbarViewModel,
};

/// Use cases behind the toolbar's operations (run on the operation worker).
#[derive(Clone)]
pub struct OperationServices {
    /// Fetches all remotes.
    pub fetch: Fetch,
    /// Fetches all remotes without asking for credentials (automatic
    /// fetches).
    pub background_fetch: BackgroundFetch,
    /// Pulls the checked-out branch.
    pub pull: Pull,
    /// Pushes a branch.
    pub push: Push,
    /// Finds where a branch is pushed by default (before Push to…).
    pub prepare_push: PreparePush,
    /// Creates a branch.
    pub create_branch: CreateBranch,
    /// Adds a remote.
    pub add_remote: AddRemote,
    /// Finds the remote branch a local branch tracks (before deleting it).
    pub prepare_branch_deletion: PrepareBranchDeletion,
    /// Deletes a local branch.
    pub delete_branch: DeleteBranch,
    /// Deletes a branch on a remote.
    pub delete_remote_branch: DeleteRemoteBranch,
    /// Merges a branch.
    pub merge: Merge,
    /// Rebases the checked-out branch.
    pub rebase: Rebase,
    /// Stashes changes.
    pub stash: StashChanges,
    /// Pops the latest stash.
    pub pop_stash: PopStash,
    /// Applies (or pops) a chosen stash.
    pub apply_stash: ApplyStash,
    /// Deletes a chosen stash.
    pub drop_stash: DropStash,
    /// Tags a commit.
    pub create_tag: CreateTag,
    /// Pushes a tag.
    pub push_tag: PushTag,
    /// Resets the checked-out branch to a commit.
    pub reset: ResetBranch,
    /// Reverts a commit.
    pub revert: RevertCommit,
    /// Cherry-picks a commit.
    pub cherry_pick: CherryPick,
    /// Saves a commit as an archive.
    pub archive: ArchiveCommit,
    /// Saves a commit as a patch.
    pub create_patch: CreatePatch,
    /// Adds a worktree with a commit checked out.
    pub create_worktree: CreateWorktree,
    /// Deletes a linked worktree.
    pub remove_worktree: RemoveWorktree,
    /// Reads and changes commit bookmarks.
    pub bookmarks: ManageBookmarks,
}

/// What the user asked to do with a chosen stash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StashCommand {
    /// Apply it and keep it.
    Apply,
    /// Apply it and drop it.
    Pop,
    /// Drop it without applying it (asks first).
    Drop,
}

/// What runs when the user confirms, told whether the dialog's checkbox was
/// checked.
type ConfirmAction = Box<dyn FnOnce(bool)>;

/// The confirmation dialog and what runs when the user confirms. Shared by
/// the operation and conflict controllers (UI thread only).
pub(crate) struct Confirmations {
    window: slint::Weak<MainWindow>,
    pending: RefCell<Option<ConfirmAction>>,
}

impl Confirmations {
    pub(crate) fn new(window: slint::Weak<MainWindow>) -> Rc<Self> {
        Rc::new(Self {
            window,
            pending: RefCell::default(),
        })
    }

    /// Asks `kind`; `action` runs if the user confirms.
    pub(crate) fn ask(&self, kind: ConfirmKind, action: Box<dyn FnOnce()>) {
        self.ask_with_option(kind, Box::new(move |_| action()));
    }

    /// Asks `kind`; `action` runs if the user confirms, told whether the
    /// dialog's checkbox (see [`ConfirmKind::DeleteBranch`]) was checked.
    pub(crate) fn ask_with_option(&self, kind: ConfirmKind, action: ConfirmAction) {
        *self.pending.borrow_mut() = Some(action);
        if let Some(window) = self.window.upgrade() {
            apply_confirm(&window, Some(&kind));
        }
    }

    /// The user confirmed; `option` is whether the checkbox was checked.
    pub(crate) fn accept(&self, option: bool) {
        let action = self.pending.borrow_mut().take();
        self.close();
        if let Some(action) = action {
            action(option);
        }
    }

    /// The user cancelled (or another dialog was cancelled).
    pub(crate) fn cancel(&self) {
        self.pending.borrow_mut().take();
        self.close();
    }

    fn close(&self) {
        if let Some(window) = self.window.upgrade() {
            apply_confirm(&window, None);
        }
    }
}

/// Construction parameters for [`OperationController`].
pub(crate) struct OperationParts {
    pub window: slint::Weak<MainWindow>,
    pub services: OperationServices,
    pub repository: Rc<RepositoryController>,
    pub conflicts: Rc<ConflictController>,
    pub confirmations: Rc<Confirmations>,
    pub toasts: Rc<ToastController>,
    /// Runs operations, apart from the repository reads.
    pub worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
    /// Shared with the toolbar callbacks and the repository controller.
    pub toolbar: Rc<RefCell<ToolbarViewModel>>,
    /// Asks where to save patches and archives.
    pub save_picker: Rc<dyn SaveFilePicker>,
}

/// A dialog waiting for the user.
enum OpenDialog {
    CreateBranch {
        root: PathBuf,
        bases: Vec<BranchBase>,
    },
    AddRemote {
        root: PathBuf,
    },
    Stash {
        root: PathBuf,
    },
    PushTo {
        root: PathBuf,
        form: PushToForm,
    },
    Integrate {
        root: PathBuf,
        kind: IntegrateKind,
        /// Shown names (also used in the result toast).
        labels: Vec<String>,
        /// What git is given for each label.
        revisions: Vec<String>,
    },
    /// The commit dialog (tag, bookmark, reset, revert) for a commit.
    Commit {
        root: PathBuf,
        kind: CommitDialogKind,
        commit_id: String,
        short_id: String,
        /// The checked-out branch (`None` when detached).
        branch: Option<String>,
    },
}

/// How an operation ended, as a toast.
struct Report {
    message: ToastMessage,
    arg: String,
    icon: ToastIcon,
    actions: Vec<ToastActionKind>,
    on_action: Option<ToastActionHandler>,
    /// The error, for asking the agent about it (failures only).
    error: Option<String>,
    /// Runs after the toast is shown and the operation is no longer
    /// running (Commit & Sync pushes after its pull).
    then: Option<Box<dyn FnOnce()>>,
}

impl Report {
    fn new(message: ToastMessage, arg: impl Into<String>, icon: ToastIcon) -> Self {
        Self {
            message,
            arg: arg.into(),
            icon,
            actions: Vec::new(),
            on_action: None,
            error: None,
            then: None,
        }
    }

    fn then(mut self, then: Option<Box<dyn FnOnce()>>) -> Self {
        self.then = then;
        self
    }

    fn with_actions(mut self, actions: Vec<ToastActionKind>, handler: ToastActionHandler) -> Self {
        self.actions = actions;
        self.on_action = Some(handler);
        self
    }
}

/// A push to start.
#[derive(Debug, Clone)]
struct PushRequest {
    root: PathBuf,
    /// The local branch.
    branch: String,
    /// Where the user chose to push; `None`: the branch's default.
    chosen: Option<push_to::ChosenDestination>,
    force: bool,
}

impl PushRequest {
    /// `branch` to its default destination.
    fn to_default(root: PathBuf, branch: String) -> Self {
        Self {
            root,
            branch,
            chosen: None,
            force: false,
        }
    }

    /// What is pushed, for toasts and questions: the branch, with the
    /// destination when the user chose one.
    fn label(&self) -> String {
        match &self.chosen {
            Some(chosen) => format!("{} → {}", self.branch, chosen.display_name()),
            None => self.branch.clone(),
        }
    }
}

/// What a finished operation leads to.
enum Next {
    /// Show a toast.
    Report(Report),
    /// Show a toast and open the conflict resolver.
    Conflicts,
    /// No toast: run this once the operation is no longer running (e.g.
    /// ask the user how to go on).
    Then(Box<dyn FnOnce()>),
}

/// An operation's work, run on the worker.
type Job<T> = Box<dyn FnOnce(&CancellationToken) -> Result<T, ApplicationError> + Send>;

/// UI-thread handle for the toolbar's operations; see the module
/// documentation.
pub(crate) struct OperationController {
    parts: OperationParts,
    dialog: RefCell<Option<OpenDialog>>,
    /// Asks the AI agent about a failed operation's error (set once the
    /// agent chat exists).
    ask_agent: RefCell<Option<AskAgent>>,
    /// Told each time a fetch the user started succeeds.
    fetched: RefCell<Option<Rc<dyn Fn()>>>,
    /// Finds a branch's profile (before pushing).
    profile_lookup: RefCell<Option<ProfileLookup>>,
    /// The push waiting for the user to confirm it.
    pending_push: RefCell<Option<Box<dyn FnOnce()>>>,
}

/// Finds the profile of a branch, if it has one.
pub(crate) type ProfileLookup = Rc<dyn Fn(&str) -> Option<BranchProfile>>;

/// What a background fetch reports when it ends (`None` when the worker
/// stopped before running it).
pub(crate) type BackgroundFetchDone = Box<dyn FnOnce(Option<Result<(), ApplicationError>>)>;

/// Asks the AI agent about an error text.
pub(crate) type AskAgent = Rc<dyn Fn(String)>;

/// The text of `error` and its sources, for the agent.
fn error_text(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

impl OperationController {
    pub(crate) fn new(parts: OperationParts) -> Rc<Self> {
        Rc::new(Self {
            parts,
            dialog: RefCell::default(),
            ask_agent: RefCell::default(),
            fetched: RefCell::default(),
            profile_lookup: RefCell::default(),
            pending_push: RefCell::default(),
        })
    }

    /// Calls `listener` each time a fetch the user started succeeds.
    pub(crate) fn set_fetch_listener(&self, listener: Rc<dyn Fn()>) {
        *self.fetched.borrow_mut() = Some(listener);
    }

    /// Fetches every remote of the repository at `root` without asking the
    /// user anything and without progress or result toasts, then reloads
    /// the repository if it is still the one shown. Runs on the operation
    /// worker, so it never overlaps another operation; returns `false`
    /// without starting while one is running. `done` gets the result.
    pub(crate) fn background_fetch(
        self: &Rc<Self>,
        root: PathBuf,
        cancel: CancellationToken,
        done: BackgroundFetchDone,
    ) -> bool {
        if self.parts.toolbar.borrow().running.is_some() {
            return false;
        }
        let command = self.parts.services.background_fetch.clone();
        let job_root = root.clone();
        let result = self
            .parts
            .worker
            .run(move || command.execute(&job_root, &cancel));
        let repository = Rc::clone(&self.parts.repository);
        (self.parts.spawn)(Box::pin(async move {
            let outcome = result.await;
            if matches!(outcome, Some(Ok(())))
                && repository.repository_root().as_deref() == Some(root.as_path())
            {
                repository.reload();
            }
            done(outcome);
        }));
        true
    }

    /// Failure toasts offer "Ask agent", which calls `ask` with the error.
    pub(crate) fn set_ask_agent(&self, ask: AskAgent) {
        *self.ask_agent.borrow_mut() = Some(ask);
    }

    /// `report` with "Ask agent" added when it is a failure and the agent
    /// chat is available.
    fn offer_agent(&self, mut report: Report) -> Report {
        let (Some(error), Some(ask)) = (report.error.take(), self.ask_agent.borrow().clone())
        else {
            return report;
        };
        let previous = report.on_action.take();
        if report.actions.is_empty() {
            report.actions = vec![ToastActionKind::AskAgent, ToastActionKind::Dismiss];
        } else {
            let at = report
                .actions
                .iter()
                .position(|action| *action == ToastActionKind::Dismiss)
                .unwrap_or(report.actions.len());
            report.actions.insert(at, ToastActionKind::AskAgent);
        }
        report.on_action = Some(Box::new(move |action| {
            if action == ToastActionKind::AskAgent {
                ask(error.clone());
            } else if let Some(previous) = &previous {
                previous(action);
            }
        }));
        report
    }

    /// The open repository's root, checked-out branch (`None` when
    /// detached), and number of changed files.
    fn repository(&self) -> Option<(PathBuf, Option<String>, u32)> {
        self.parts.repository.with_snapshot(|snapshot| {
            snapshot.map(|snapshot| {
                (
                    snapshot.root.clone(),
                    checked_out_branch(snapshot),
                    snapshot.working_tree.changed,
                )
            })
        })
    }

    /// The user clicked toolbar `action` (other than the branch switcher).
    pub(crate) fn action(self: &Rc<Self>, action: ToolbarAction) {
        if self.parts.toolbar.borrow().running.is_some() {
            return;
        }
        let Some((root, branch, changed)) = self.repository() else {
            return;
        };
        match action {
            ToolbarAction::SwitchBranch | ToolbarAction::CommitAction => {}
            ToolbarAction::Fetch => self.fetch(root),
            ToolbarAction::Pull => {
                if let Some(branch) = branch {
                    self.pull_checked_out(root, branch, changed, None);
                }
            }
            ToolbarAction::Push => {
                if let Some(branch) = branch {
                    self.push(PushRequest::to_default(root, branch));
                }
            }
            ToolbarAction::PushTo => {
                if let Some(branch) = branch {
                    self.open_push_to(root, branch);
                }
            }
            ToolbarAction::Pop => self.pop(root),
            ToolbarAction::CreateBranch => self.open_create_branch(root, None),
            ToolbarAction::AddRemote => self.open_add_remote(root),
            ToolbarAction::Stash => self.open_stash(root),
            ToolbarAction::Merge => self.open_integrate(root, IntegrateKind::Merge, None),
            ToolbarAction::Rebase => {
                if branch.is_some() {
                    self.open_integrate(root, IntegrateKind::Rebase, None);
                }
            }
        }
    }

    /// The user chose Merge in the context menu of the local branch on row
    /// `row` of the sidebar's Branches section: merges it into the
    /// checked-out branch at once, the default way (fast-forward if
    /// possible). Nothing happens for a folder row, the checked-out branch, a
    /// detached `HEAD`, an unfinished operation, or while another operation
    /// runs.
    pub(crate) fn merge_branch(self: &Rc<Self>, row: usize) {
        if self.parts.toolbar.borrow().running.is_some() {
            return;
        }
        let Some(index) = self.parts.repository.branch_at_row(row) else {
            return;
        };
        let target = self.parts.repository.with_snapshot(|snapshot| {
            let snapshot = snapshot?;
            let current = snapshot.head.branch_name()?;
            let branch = snapshot.local_branches.get(index)?;
            (action_states(Some(snapshot)).merge && branch.name.as_str() != current)
                .then(|| (snapshot.root.clone(), branch.name.as_str().to_owned()))
        });
        if let Some((root, branch)) = target {
            self.merge(root, branch.clone(), branch, MergeMode::default(), false);
        }
    }

    /// The user chose "Delete branch…" in the context menu of the local
    /// branch on row `row` of the sidebar's Branches section: looks up the
    /// remote branch it tracks (offered for deletion too), then asks.
    /// Nothing happens for a folder row, the checked-out branch, or while
    /// another operation runs.
    pub(crate) fn delete_branch(self: &Rc<Self>, row: usize) {
        if self.parts.toolbar.borrow().running.is_some() {
            return;
        }
        let Some(index) = self.parts.repository.branch_at_row(row) else {
            return;
        };
        let Some((root, branch, tracked)) = self.parts.repository.with_snapshot(|snapshot| {
            let snapshot = snapshot?;
            let branch = snapshot.local_branches.get(index)?;
            (snapshot.head.branch_name() != Some(branch.name.as_str())).then(|| {
                (
                    snapshot.root.clone(),
                    branch.name.clone(),
                    matches!(branch.upstream, UpstreamState::Tracking(_)),
                )
            })
        }) else {
            return;
        };
        let Ok(name) = BranchName::parse(&branch) else {
            return;
        };
        if !tracked {
            self.ask_delete_branch(root, name, None);
            return;
        }
        let prepare = self.parts.services.prepare_branch_deletion.clone();
        let (job_root, job_branch) = (root.clone(), branch);
        let result = self
            .parts
            .worker
            .run(move || prepare.execute(&job_root, &job_branch));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let remote = match result.await {
                Some(Ok(remote)) => remote,
                Some(Err(error)) => {
                    // Still offer deleting the local branch.
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not read the upstream of a branch to delete"
                    );
                    None
                }
                None => return,
            };
            this.ask_delete_branch(root, name, remote);
        }));
    }

    /// The user chose "Delete…" in the context menu of row `row` of the
    /// sidebar's Remotes section: asks, then deletes that branch on its
    /// remote. Nothing happens for a remote or folder row, a name that
    /// matches no configured remote, or while another operation runs.
    pub(crate) fn delete_remote_row(self: &Rc<Self>, row: usize) {
        if self.parts.toolbar.borrow().running.is_some() {
            return;
        }
        let Some(crate::presenters::BranchRow::Branch(index)) =
            self.parts.repository.remote_row(row)
        else {
            return;
        };
        let Some((root, target)) = self.parts.repository.with_snapshot(|snapshot| {
            let snapshot = snapshot?;
            let branch = snapshot.remote_branches.get(index)?;
            let target = RemoteBranchRef::from_tracking_name(&branch.name, &snapshot.remotes)?;
            Some((snapshot.root.clone(), target))
        }) else {
            return;
        };
        let this = Rc::clone(self);
        self.parts.confirmations.ask(
            ConfirmKind::DeleteRemoteBranch {
                branch: target.display_name(),
            },
            Box::new(move || this.delete_remote_branch(root, target)),
        );
    }

    /// Asks whether to delete `name` (and, with a checkbox, `remote`).
    fn ask_delete_branch(
        self: &Rc<Self>,
        root: PathBuf,
        name: BranchName,
        remote: Option<RemoteBranchRef>,
    ) {
        let this = Rc::clone(self);
        self.parts.confirmations.ask_with_option(
            ConfirmKind::DeleteBranch {
                branch: name.as_str().to_owned(),
                remote: remote.as_ref().map(RemoteBranchRef::display_name),
            },
            Box::new(move |delete_remote| {
                let remote = remote.filter(|_| delete_remote);
                this.delete_local_branch(root, name, remote, false);
            }),
        );
    }

    /// Deletes local branch `name` (after the user confirmed), then
    /// `remote` if given. Without `force`, an unmerged branch is kept and
    /// the user asked again.
    fn delete_local_branch(
        self: &Rc<Self>,
        root: PathBuf,
        name: BranchName,
        remote: Option<RemoteBranchRef>,
        force: bool,
    ) {
        let command = self.parts.services.delete_branch.clone();
        let (job_root, job_name) = (root.clone(), name.clone());
        let weak = Rc::downgrade(self);
        let label = name.as_str().to_owned();
        self.run(
            ToolbarAction::CommitAction,
            root.clone(),
            None,
            Box::new(move |_| command.execute(&job_root, &job_name, force)),
            Box::new(move |result| match result {
                Ok(BranchDeletion::Deleted) => {
                    let then = remote.map(|remote| -> Box<dyn FnOnce()> {
                        let weak = weak.clone();
                        Box::new(move || {
                            if let Some(this) = weak.upgrade() {
                                this.delete_remote_branch(root, remote);
                            }
                        })
                    });
                    Next::Report(
                        Report::new(ToastMessage::BranchDeleted, label, ToastIcon::Success)
                            .then(then),
                    )
                }
                Ok(BranchDeletion::NotFullyMerged) => Next::Then(Box::new(move || {
                    let Some(this) = weak.upgrade() else { return };
                    let confirmed = Rc::clone(&this);
                    this.parts.confirmations.ask(
                        ConfirmKind::ForceDeleteBranch { branch: label },
                        Box::new(move || confirmed.delete_local_branch(root, name, remote, true)),
                    );
                })),
                Err(error) => failure(&error, ToastMessage::BranchDeleteFailed, label, None),
            }),
        );
    }

    /// Deletes `remote` on its remote (offers Retry when that fails).
    fn delete_remote_branch(self: &Rc<Self>, root: PathBuf, remote: RemoteBranchRef) {
        let command = self.parts.services.delete_remote_branch.clone();
        let (job_root, job_remote) = (root.clone(), remote.clone());
        let label = remote.display_name();
        let retry = self.retry(root.clone(), move |this, root| {
            this.delete_remote_branch(root, remote.clone());
        });
        self.run(
            ToolbarAction::CommitAction,
            root,
            Some((ToastMessage::DeletingRemoteBranch, label.clone())),
            Box::new(move |cancel| command.execute(&job_root, &job_remote, cancel)),
            Box::new(move |result| match result {
                Ok(()) => Next::Report(Report::new(
                    ToastMessage::RemoteBranchDeleted,
                    label,
                    ToastIcon::Success,
                )),
                Err(error) => failure(
                    &error,
                    ToastMessage::RemoteBranchDeleteFailed,
                    label,
                    Some(retry),
                ),
            }),
        );
    }

    /// A commit was made by Commit & Push (`CommitKind::Push`) or Commit &
    /// Sync (`CommitKind::Sync`, pull and then push): runs the rest.
    pub(crate) fn after_commit(self: &Rc<Self>, kind: CommitKind) {
        match kind {
            CommitKind::Push => self.action(ToolbarAction::Push),
            CommitKind::Sync => self.sync(),
            CommitKind::Commit | CommitKind::Amend => {}
        }
    }

    /// Pulls the checked-out branch, then pushes it if the pull brought it
    /// up to date (not after conflicts, divergence, or a failure).
    fn sync(self: &Rc<Self>) {
        if self.parts.toolbar.borrow().running.is_some() {
            return;
        }
        let Some((root, Some(branch), changed)) = self.repository() else {
            return;
        };
        let weak = Rc::downgrade(self);
        let (push_root, push_branch) = (root.clone(), branch.clone());
        let push: Box<dyn FnOnce()> = Box::new(move || {
            if let Some(this) = weak.upgrade() {
                this.push(PushRequest::to_default(push_root, push_branch));
            }
        });
        self.pull_checked_out(root, branch, changed, Some(push));
    }

    /// Pulls `branch`, asking first (and stashing around the pull) when
    /// `changed` files are uncommitted; `then` runs after a successful pull.
    fn pull_checked_out(
        self: &Rc<Self>,
        root: PathBuf,
        branch: String,
        changed: u32,
        then: Option<Box<dyn FnOnce()>>,
    ) {
        if changed > 0 {
            let this = Rc::clone(self);
            self.parts.confirmations.ask(
                ConfirmKind::PullWithChanges {
                    changed_files: changed,
                },
                Box::new(move || this.pull_then(root, branch, None, true, then)),
            );
        } else {
            self.pull_then(root, branch, None, false, then);
        }
    }

    // ── dialogs ──

    /// Opens the new-branch dialog; with `commit`, starting at it (else at
    /// the checked-out commit, offering the selected one).
    fn open_create_branch(&self, root: PathBuf, commit: Option<String>) {
        let start_at_commit = commit.is_some();
        let selected = commit.or_else(|| self.parts.repository.selected_commit());
        let Some(dialog) = self.parts.repository.with_snapshot(|snapshot| {
            snapshot.map(|snapshot| {
                present_create_branch(snapshot, selected.as_deref(), start_at_commit)
            })
        }) else {
            return;
        };
        if let Some(window) = self.parts.window.upgrade() {
            apply_create_branch(&window, Some(&dialog));
        }
        *self.dialog.borrow_mut() = Some(OpenDialog::CreateBranch {
            root,
            bases: dialog.bases,
        });
    }

    fn open_add_remote(&self, root: PathBuf) {
        let Some(dialog) = self
            .parts
            .repository
            .with_snapshot(|snapshot| snapshot.map(present_add_remote))
        else {
            return;
        };
        if let Some(window) = self.parts.window.upgrade() {
            apply_add_remote(&window, Some(&dialog));
        }
        *self.dialog.borrow_mut() = Some(OpenDialog::AddRemote { root });
    }

    fn open_stash(&self, root: PathBuf) {
        let Some(dialog) = self
            .parts
            .repository
            .with_snapshot(|snapshot| snapshot.map(present_stash_dialog))
        else {
            return;
        };
        if let Some(window) = self.parts.window.upgrade() {
            apply_stash_dialog(&window, Some(&dialog));
        }
        *self.dialog.borrow_mut() = Some(OpenDialog::Stash { root });
    }

    /// Opens the merge or rebase dialog; with `commit`, offering (and
    /// picking) that commit first.
    fn open_integrate(&self, root: PathBuf, kind: IntegrateKind, commit: Option<&str>) {
        let Some(dialog) = self.parts.repository.with_snapshot(|snapshot| {
            snapshot.map(|snapshot| present_integrate_dialog(kind, snapshot, commit))
        }) else {
            return;
        };
        if let Some(window) = self.parts.window.upgrade() {
            apply_integrate_dialog(&window, Some(&dialog));
        }
        *self.dialog.borrow_mut() = Some(OpenDialog::Integrate {
            root,
            kind,
            labels: dialog.branches,
            revisions: dialog.revisions,
        });
    }

    /// Closes every operation dialog (and a pending confirmation).
    pub(crate) fn dialog_cancelled(&self) {
        self.dialog.borrow_mut().take();
        self.close_dialogs();
        self.parts.confirmations.cancel();
    }

    fn close_dialogs(&self) {
        if let Some(window) = self.parts.window.upgrade() {
            apply_create_branch(&window, None);
            apply_add_remote(&window, None);
            apply_stash_dialog(&window, None);
            apply_integrate_dialog(&window, None);
            apply_commit_dialog(&window, None);
            apply_push_to(&window, None);
            apply_push_to_create(&window, false);
        }
    }

    /// The new branch's name changed: shows what is wrong with it.
    pub(crate) fn branch_name_edited(&self, text: &str) {
        let problem = self
            .parts
            .repository
            .with_snapshot(|snapshot| branch_name_problem(text, snapshot));
        if let Some(window) = self.parts.window.upgrade() {
            apply_branch_name_problem(&window, problem);
        }
    }

    /// Create branch was confirmed.
    pub(crate) fn create_branch_confirmed(self: &Rc<Self>, name: &str, base: usize, switch: bool) {
        let Ok(name) = BranchName::parse(name) else {
            return;
        };
        let Some(OpenDialog::CreateBranch { root, bases }) = self.dialog.borrow_mut().take() else {
            return;
        };
        self.close_dialogs();
        let Some(base) = bases.into_iter().nth(base) else {
            return;
        };
        let command = self.parts.services.create_branch.clone();
        let label = name.to_string();
        let job_root = root.clone();
        self.run(
            ToolbarAction::CreateBranch,
            root,
            None,
            Box::new(move |_| command.execute(&job_root, &name, &base.revision, switch)),
            Box::new(move |result| match result {
                Ok(()) => Next::Report(Report::new(
                    if switch {
                        ToastMessage::BranchCreatedAndSwitched
                    } else {
                        ToastMessage::BranchCreated
                    },
                    label,
                    ToastIcon::Success,
                )),
                Err(error) => failure(&error, ToastMessage::BranchCreateFailed, label, None),
            }),
        );
    }

    /// The new remote's name or URL changed: shows what is wrong with them.
    pub(crate) fn remote_edited(&self, name: &str, url: &str) {
        let problem = self
            .parts
            .repository
            .with_snapshot(|snapshot| remote_problem(name, url, snapshot));
        if let Some(window) = self.parts.window.upgrade() {
            apply_remote_problem(&window, problem);
        }
    }

    /// Add remote was confirmed.
    pub(crate) fn add_remote_confirmed(self: &Rc<Self>, name: &str, url: &str) {
        let (Ok(name), Ok(url)) = (RemoteName::parse(name), RemoteUrl::parse(url)) else {
            return;
        };
        let Some(OpenDialog::AddRemote { root }) = self.dialog.borrow_mut().take() else {
            return;
        };
        self.close_dialogs();
        let command = self.parts.services.add_remote.clone();
        let label = name.to_string();
        let job_root = root.clone();
        self.run(
            ToolbarAction::AddRemote,
            root,
            None,
            Box::new(move |_| command.execute(&job_root, &name, &url)),
            Box::new(move |result| match result {
                Ok(()) => Next::Report(Report::new(
                    ToastMessage::RemoteAdded,
                    label,
                    ToastIcon::Success,
                )),
                Err(error) => failure(&error, ToastMessage::RemoteAddFailed, label, None),
            }),
        );
    }

    /// Stash was confirmed.
    pub(crate) fn stash_confirmed(self: &Rc<Self>, message: String, include_untracked: bool) {
        let Some(OpenDialog::Stash { root }) = self.dialog.borrow_mut().take() else {
            return;
        };
        self.close_dialogs();
        let command = self.parts.services.stash.clone();
        let job_root = root.clone();
        self.run(
            ToolbarAction::Stash,
            root,
            None,
            Box::new(move |_| command.execute(&job_root, &message, include_untracked)),
            Box::new(|result| match result {
                Ok(()) => Next::Report(Report::new(ToastMessage::Stashed, "", ToastIcon::Success)),
                Err(error) => failure(&error, ToastMessage::StashFailed, String::new(), None),
            }),
        );
    }

    /// Merge or rebase was confirmed.
    pub(crate) fn integrate_confirmed(
        self: &Rc<Self>,
        branch: usize,
        mode: MergeMode,
        autostash: bool,
    ) {
        let Some(OpenDialog::Integrate {
            root,
            kind,
            labels,
            revisions,
        }) = self.dialog.borrow_mut().take()
        else {
            return;
        };
        self.close_dialogs();
        let (Some(label), Some(revision)) = (
            labels.into_iter().nth(branch),
            revisions.into_iter().nth(branch),
        ) else {
            return;
        };
        // A commit's label is its short id and subject; the toast names the
        // short id.
        let label = if label == revision {
            label
        } else {
            label.split(' ').next().unwrap_or_default().to_owned()
        };
        match kind {
            IntegrateKind::Merge => self.merge(root, revision, label, mode, autostash),
            IntegrateKind::Rebase => self.rebase(root, revision, label, autostash),
        }
    }

    // ── operations ──

    fn fetch(self: &Rc<Self>, root: PathBuf) {
        let command = self.parts.services.fetch.clone();
        let job_root = root.clone();
        let retry = self.retry(root.clone(), |this, root| this.fetch(root));
        let fetched = self.fetched.borrow().clone();
        self.run(
            ToolbarAction::Fetch,
            root,
            Some((ToastMessage::Fetching, String::new())),
            Box::new(move |cancel| command.execute(&job_root, cancel)),
            Box::new(move |result| match result {
                Ok(()) => {
                    if let Some(listener) = fetched {
                        listener();
                    }
                    Next::Report(Report::new(ToastMessage::Fetched, "", ToastIcon::Success))
                }
                Err(error) => failure(
                    &error,
                    ToastMessage::FetchFailed,
                    String::new(),
                    Some(retry),
                ),
            }),
        );
    }

    fn pull(
        self: &Rc<Self>,
        root: PathBuf,
        branch: String,
        strategy: Option<PullStrategy>,
        autostash: bool,
    ) {
        self.pull_then(root, branch, strategy, autostash, None);
    }

    /// Pulls; `then` runs after the branch is up to date or updated.
    fn pull_then(
        self: &Rc<Self>,
        root: PathBuf,
        branch: String,
        strategy: Option<PullStrategy>,
        autostash: bool,
        then: Option<Box<dyn FnOnce()>>,
    ) {
        let command = self.parts.services.pull.clone();
        let job_root = root.clone();
        let weak = Rc::downgrade(self);
        let (retry_root, retry_branch) = (root.clone(), branch.clone());
        let retry = self.retry(root.clone(), move |this, _| {
            this.pull(
                retry_root.clone(),
                retry_branch.clone(),
                strategy,
                autostash,
            );
        });
        let label = branch.clone();
        self.run(
            ToolbarAction::Pull,
            root.clone(),
            Some((ToastMessage::Pulling, branch.clone())),
            Box::new(move |cancel| command.execute(&job_root, strategy, autostash, cancel)),
            Box::new(move |result| match result {
                Ok(PullOutcome::UpToDate) => Next::Report(
                    Report::new(ToastMessage::PullUpToDate, label, ToastIcon::Success).then(then),
                ),
                Ok(PullOutcome::Updated) => Next::Report(
                    Report::new(ToastMessage::Pulled, label, ToastIcon::Success).then(then),
                ),
                Ok(PullOutcome::Conflicts) => Next::Conflicts,
                Ok(PullOutcome::Diverged) => Next::Report(
                    Report::new(ToastMessage::PullDiverged, label, ToastIcon::Warning)
                        .with_actions(
                            vec![
                                ToastActionKind::Merge,
                                ToastActionKind::Rebase,
                                ToastActionKind::Dismiss,
                            ],
                            Box::new(move |action| {
                                let strategy = match action {
                                    ToastActionKind::Merge => PullStrategy::Merge,
                                    ToastActionKind::Rebase => PullStrategy::Rebase,
                                    _ => return,
                                };
                                if let Some(this) = weak.upgrade() {
                                    this.pull(
                                        root.clone(),
                                        branch.clone(),
                                        Some(strategy),
                                        autostash,
                                    );
                                }
                            }),
                        ),
                ),
                Err(error) => failure(&error, ToastMessage::PullFailed, label, Some(retry)),
            }),
        );
    }

    /// Pushes, first asking for confirmation when the profile of the branch
    /// (or of the remote branch the user chose) requires it.
    fn push(self: &Rc<Self>, request: PushRequest) {
        let lookup = self.profile_lookup.borrow().clone();
        let asking = |branch: &str| {
            lookup
                .as_ref()
                .and_then(|lookup| lookup(branch))
                .filter(BranchProfile::confirm_push)
        };
        let profile = asking(&request.branch).or_else(|| {
            let chosen = request.chosen.as_ref()?;
            asking(&chosen.destination.branch)
        });
        let Some(profile) = profile else {
            self.push_now(request);
            return;
        };
        let Some(window) = self.parts.window.upgrade() else {
            return;
        };
        apply_push_confirm(&window, Some((&request.label(), &profile_badge(&profile))));
        let this = Rc::clone(self);
        *self.pending_push.borrow_mut() = Some(Box::new(move || this.push_now(request)));
    }

    /// The push confirmation was accepted: pushes.
    pub(crate) fn push_confirmed(&self) {
        let push = self.pending_push.borrow_mut().take();
        self.close_push_confirm();
        if let Some(push) = push {
            push();
        }
    }

    /// The push confirmation was cancelled: nothing is pushed.
    pub(crate) fn push_cancelled(&self) {
        self.pending_push.borrow_mut().take();
        self.close_push_confirm();
    }

    fn close_push_confirm(&self) {
        if let Some(window) = self.parts.window.upgrade() {
            apply_push_confirm(&window, None);
        }
    }

    /// Looks up a branch's profile before each push (set once repository
    /// settings exist).
    pub(crate) fn set_profile_lookup(&self, lookup: ProfileLookup) {
        *self.profile_lookup.borrow_mut() = Some(lookup);
    }

    /// Pushes without asking (already confirmed, or a retry).
    fn push_now(self: &Rc<Self>, request: PushRequest) {
        let command = self.parts.services.push.clone();
        let job = request.clone();
        let again = request.clone();
        let retry = self.retry(request.root.clone(), move |this, _| {
            this.push_now(again.clone());
        });
        let this = Rc::clone(self);
        let label = request.label();
        self.run(
            ToolbarAction::Push,
            request.root.clone(),
            Some((ToastMessage::Pushing, label.clone())),
            Box::new(move |cancel| match job.chosen {
                Some(chosen) => command.execute_to(
                    &job.root,
                    &job.branch,
                    chosen.destination,
                    job.force,
                    cancel,
                ),
                None => command.execute(&job.root, &job.branch, job.force, cancel),
            }),
            Box::new(move |result| match result {
                Ok(PushOutcome::Pushed(_)) => {
                    Next::Report(Report::new(ToastMessage::Pushed, label, ToastIcon::Success))
                }
                Ok(PushOutcome::Rejected) => Next::Report(this.push_rejected(request)),
                Err(error) => failure(&error, ToastMessage::PushFailed, label, Some(retry)),
            }),
        );
    }

    /// The toast for a rejected push: offers a force push, and Pull when
    /// that brings in the missing commits (not for a remote branch other
    /// than the upstream).
    fn push_rejected(self: &Rc<Self>, request: PushRequest) -> Report {
        let elsewhere = request
            .chosen
            .as_ref()
            .filter(|chosen| !chosen.is_upstream)
            .map(push_to::ChosenDestination::display_name);
        let (message, arg, actions) = match &elsewhere {
            Some(target) => (
                ToastMessage::PushToRejected,
                target.clone(),
                vec![ToastActionKind::ForcePush, ToastActionKind::Dismiss],
            ),
            None => (
                ToastMessage::PushRejected,
                request.branch.clone(),
                vec![
                    ToastActionKind::Pull,
                    ToastActionKind::ForcePush,
                    ToastActionKind::Dismiss,
                ],
            ),
        };
        let replaced = elsewhere.unwrap_or_else(|| request.branch.clone());
        let weak = Rc::downgrade(self);
        Report::new(message, arg, ToastIcon::Warning).with_actions(
            actions,
            Box::new(move |action| {
                let Some(this) = weak.upgrade() else { return };
                match action {
                    ToastActionKind::Pull => this.action(ToolbarAction::Pull),
                    ToastActionKind::ForcePush => {
                        let confirmed = Rc::clone(&this);
                        let forced = PushRequest {
                            force: true,
                            ..request.clone()
                        };
                        this.parts.confirmations.ask(
                            ConfirmKind::ForcePush {
                                branch: replaced.clone(),
                            },
                            Box::new(move || confirmed.push(forced)),
                        );
                    }
                    _ => {}
                }
            }),
        )
    }

    /// Merges `revision` (named `branch` in the toast).
    fn merge(
        self: &Rc<Self>,
        root: PathBuf,
        revision: String,
        branch: String,
        mode: MergeMode,
        autostash: bool,
    ) {
        let command = self.parts.services.merge.clone();
        let job_root = root.clone();
        let job_branch = revision;
        self.run(
            ToolbarAction::Merge,
            root,
            None,
            Box::new(move |_| command.execute(&job_root, &job_branch, mode, autostash)),
            Box::new(move |result| match result {
                Ok(IntegrationResult::Completed) => Next::Report(Report::new(
                    if mode == MergeMode::Squash {
                        ToastMessage::MergeSquashed
                    } else {
                        ToastMessage::Merged
                    },
                    branch,
                    ToastIcon::Success,
                )),
                Ok(IntegrationResult::UpToDate) => {
                    Next::Report(Report::new(ToastMessage::UpToDate, branch, ToastIcon::Info))
                }
                Ok(IntegrationResult::Conflicts) => Next::Conflicts,
                Err(error) => failure(&error, ToastMessage::MergeFailed, branch, None),
            }),
        );
    }

    /// Rebases onto `revision` (named `onto` in the toast).
    fn rebase(self: &Rc<Self>, root: PathBuf, revision: String, onto: String, autostash: bool) {
        let command = self.parts.services.rebase.clone();
        let job_root = root.clone();
        let job_onto = revision;
        self.run(
            ToolbarAction::Rebase,
            root,
            None,
            Box::new(move |_| command.execute(&job_root, &job_onto, autostash)),
            Box::new(move |result| match result {
                Ok(IntegrationResult::Completed) => {
                    Next::Report(Report::new(ToastMessage::Rebased, onto, ToastIcon::Success))
                }
                Ok(IntegrationResult::UpToDate) => {
                    Next::Report(Report::new(ToastMessage::UpToDate, onto, ToastIcon::Info))
                }
                Ok(IntegrationResult::Conflicts) => Next::Conflicts,
                Err(error) => failure(&error, ToastMessage::RebaseFailed, onto, None),
            }),
        );
    }

    fn pop(self: &Rc<Self>, root: PathBuf) {
        let command = self.parts.services.pop_stash.clone();
        let job_root = root.clone();
        let conflicts = Rc::clone(&self.parts.conflicts);
        let latest = self.parts.repository.with_snapshot(|snapshot| {
            snapshot.and_then(|snapshot| snapshot.stashes.first().map(|stash| stash.id.clone()))
        });
        self.run(
            ToolbarAction::Pop,
            root,
            None,
            Box::new(move |_| command.execute(&job_root)),
            Box::new(move |result| match result {
                Ok(IntegrationResult::Conflicts) => {
                    if let Some(latest) = latest {
                        conflicts.stash_conflicted(latest);
                    }
                    Next::Conflicts
                }
                Ok(_) => Next::Report(Report::new(
                    ToastMessage::StashPopped,
                    "",
                    ToastIcon::Success,
                )),
                Err(error) => failure(&error, ToastMessage::PopFailed, String::new(), None),
            }),
        );
    }

    /// The user chose `command` for stash `index` in the sidebar's Stashes
    /// section, or (`None`) for the stash shown in the inspector. Nothing
    /// happens while another operation runs or when there is no such stash.
    pub(crate) fn stash_command(self: &Rc<Self>, command: StashCommand, index: Option<usize>) {
        if self.parts.toolbar.borrow().running.is_some() {
            return;
        }
        let index = index.or_else(|| self.parts.repository.shown_stash());
        let Some((root, id, message)) = self.parts.repository.with_snapshot(|snapshot| {
            let snapshot = snapshot?;
            let stash = snapshot.stashes.get(index?)?;
            Some((
                snapshot.root.clone(),
                stash.id.clone(),
                stash.message.clone(),
            ))
        }) else {
            return;
        };
        match command {
            StashCommand::Apply => self.apply_stash(root, id, message, false),
            StashCommand::Pop => self.apply_stash(root, id, message, true),
            StashCommand::Drop => {
                let this = Rc::clone(self);
                self.parts.confirmations.ask(
                    ConfirmKind::DropStash {
                        message: message.clone(),
                    },
                    Box::new(move || this.drop_stash(root, id, message)),
                );
            }
        }
    }

    /// The user chose "Delete worktree…" for row `index` of the sidebar's
    /// Worktrees section: asks first, then deletes it. Nothing happens while
    /// another operation runs, for a missing row, or for the worktree that
    /// is the open repository.
    pub(crate) fn remove_worktree(self: &Rc<Self>, index: usize) {
        if self.parts.toolbar.borrow().running.is_some() {
            return;
        }
        let Some((root, path)) = self.parts.repository.with_snapshot(|snapshot| {
            let snapshot = snapshot?;
            let worktree = snapshot.worktrees.get(index)?;
            (worktree.path != snapshot.root).then(|| (snapshot.root.clone(), worktree.path.clone()))
        }) else {
            return;
        };
        let this = Rc::clone(self);
        self.parts.confirmations.ask(
            ConfirmKind::RemoveWorktree {
                path: path.display().to_string(),
            },
            Box::new(move || this.delete_worktree(root, path)),
        );
    }

    /// Deletes the worktree at `path` (after the user confirmed).
    fn delete_worktree(self: &Rc<Self>, root: PathBuf, path: PathBuf) {
        let command = self.parts.services.remove_worktree.clone();
        let job_root = root.clone();
        let label = path.display().to_string();
        self.run(
            ToolbarAction::CommitAction,
            root,
            None,
            Box::new(move |_| command.execute(&job_root, &path)),
            Box::new(move |result| match result {
                Ok(()) => Next::Report(Report::new(
                    ToastMessage::WorktreeRemoved,
                    label,
                    ToastIcon::Success,
                )),
                Err(error) => failure(&error, ToastMessage::WorktreeRemoveFailed, label, None),
            }),
        );
    }

    /// Applies stash `id` (dropping it when `pop` is set).
    fn apply_stash(self: &Rc<Self>, root: PathBuf, id: String, message: String, pop: bool) {
        let command = self.parts.services.apply_stash.clone();
        let (job_root, job_id) = (root.clone(), id.clone());
        let conflicts = Rc::clone(&self.parts.conflicts);
        self.run(
            ToolbarAction::Pop,
            root,
            None,
            Box::new(move |_| command.execute(&job_root, &job_id, pop)),
            Box::new(move |result| match result {
                Ok(IntegrationResult::Conflicts) => {
                    // git keeps a conflicting stash; finishing a pop drops it.
                    if pop {
                        conflicts.stash_conflicted(id);
                    }
                    Next::Conflicts
                }
                Ok(_) => Next::Report(Report::new(
                    if pop {
                        ToastMessage::StashEntryPopped
                    } else {
                        ToastMessage::StashApplied
                    },
                    message,
                    ToastIcon::Success,
                )),
                Err(error) => failure(&error, ToastMessage::StashApplyFailed, message, None),
            }),
        );
    }

    /// Drops stash `id` (after the user confirmed).
    fn drop_stash(self: &Rc<Self>, root: PathBuf, id: String, message: String) {
        let command = self.parts.services.drop_stash.clone();
        let job_root = root.clone();
        self.run(
            ToolbarAction::Pop,
            root,
            None,
            Box::new(move |_| command.execute(&job_root, &id)),
            Box::new(move |result| match result {
                Ok(()) => Next::Report(Report::new(
                    ToastMessage::StashDropped,
                    message,
                    ToastIcon::Success,
                )),
                Err(error) => failure(&error, ToastMessage::StashDropFailed, message, None),
            }),
        );
    }

    /// A toast handler running `again` on Retry.
    fn retry(
        self: &Rc<Self>,
        root: PathBuf,
        again: impl Fn(&Rc<Self>, PathBuf) + 'static,
    ) -> ToastActionHandler {
        let weak = Rc::downgrade(self);
        Box::new(move |action| {
            if action == ToastActionKind::Retry
                && let Some(this) = weak.upgrade()
            {
                again(&this, root.clone());
            }
        })
    }

    fn set_running(&self, running: Option<ToolbarAction>) {
        let mut toolbar = self.parts.toolbar.borrow_mut();
        toolbar.running = running;
        if let Some(window) = self.parts.window.upgrade() {
            apply_toolbar(&window, &toolbar);
        }
    }

    /// Runs `job` for `action` on the worker, showing `progress` (with
    /// Cancel) meanwhile; then reports what `finish` makes of the result
    /// and reloads the repository at `root`.
    fn run<T: Send + 'static>(
        self: &Rc<Self>,
        action: ToolbarAction,
        root: PathBuf,
        progress: Option<(ToastMessage, String)>,
        job: Job<T>,
        finish: Box<dyn FnOnce(Result<T, ApplicationError>) -> Next>,
    ) {
        if self.parts.toolbar.borrow().running.is_some() {
            return;
        }
        self.set_running(Some(action));
        let token = CancellationToken::new();
        let progress_toast = progress.map(|(message, arg)| {
            let canceller = token.clone();
            self.parts.toasts.show(
                ToastViewModel::new(message, arg, ToastIcon::Info)
                    .with_actions(vec![ToastActionKind::Cancel]),
                Some(Box::new(move |action| {
                    if action == ToastActionKind::Cancel {
                        canceller.cancel();
                    }
                })),
            )
        });
        let result = self.parts.worker.run(move || job(&token));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let outcome = result.await;
            if let Some(id) = progress_toast {
                this.parts.toasts.close(id);
            }
            this.set_running(None);
            let Some(outcome) = outcome else { return };
            let mut then = None;
            match finish(outcome) {
                Next::Report(mut report) => {
                    then = report.then.take();
                    let report = this.offer_agent(report);
                    let toast = ToastViewModel::new(report.message, report.arg, report.icon);
                    let toast = if report.actions.is_empty() {
                        toast.dismissable()
                    } else {
                        toast.with_actions(report.actions)
                    };
                    this.parts.toasts.show(toast, report.on_action);
                }
                Next::Conflicts => {
                    this.parts.toasts.show(
                        ToastViewModel::new(ToastMessage::ConflictsFound, "", ToastIcon::Warning)
                            .dismissable(),
                        None,
                    );
                    this.parts.conflicts.open();
                }
                Next::Then(next) => then = Some(next),
            }
            this.parts.repository.open(root);
            if let Some(then) = then {
                then();
            }
        }));
    }
}

/// The toast for a failed operation: cancelled, refused credentials, no
/// remote, or `message` (offering Retry when `retry` is given).
fn failure(
    error: &ApplicationError,
    message: ToastMessage,
    arg: String,
    retry: Option<ToastActionHandler>,
) -> Next {
    tracing::warn!(
        error = error as &dyn std::error::Error,
        ?message,
        "operation failed"
    );
    let (message, icon) = match error {
        ApplicationError::Repository(GitError::Cancelled) => {
            return Next::Report(Report::new(ToastMessage::Cancelled, "", ToastIcon::Info));
        }
        ApplicationError::Repository(GitError::AuthenticationFailed { .. }) => {
            (ToastMessage::AuthenticationFailed, ToastIcon::Error)
        }
        ApplicationError::NoPushRemote => {
            return Next::Report(Report::new(
                ToastMessage::NoPushRemote,
                arg,
                ToastIcon::Error,
            ));
        }
        _ => (message, ToastIcon::Error),
    };
    let mut report = Report::new(message, arg, icon);
    report.error = Some(error_text(error));
    Next::Report(match retry {
        Some(handler) => report.with_actions(
            vec![ToastActionKind::Retry, ToastActionKind::Dismiss],
            handler,
        ),
        None => report,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::VecDeque;
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use cherry_git_application::{
        AbortOperation, BookmarkStore, ConflictResolution, FinishConflicts, LoadConflictFile,
        LoadConflicts, PullConfig, PushConfig, PushDestination, RemoteSync, RepositoryOperations,
        ResolveConflict,
    };
    use cherry_git_domain::{
        ArchiveFormat, Bookmarks, ConflictKind, ConflictSide, ConflictedFile, InProgressOperation,
        RepositorySnapshot, ResetMode, TagName,
    };

    use super::*;
    use crate::conflict_controller::{ConflictController, ConflictParts, ConflictServices};
    use crate::presenters::fixtures::fixture_snapshot;
    use crate::presenters::initial_toolbar;
    use crate::repository_controller::ControllerParts;
    use crate::repository_controller::tests::{
        FixtureGit, immediate_spawner, parts_with_services, services,
    };
    use crate::toast_controller::tests::window;

    /// Fake remote sync, operations, and conflicts. Results are queued per
    /// call name (`pull`, `merge`, …); without one, a call succeeds.
    #[derive(Default)]
    pub(crate) struct FixtureOperations {
        pub calls: Mutex<Vec<String>>,
        /// Each push: local branch, destination, and force.
        pub pushes: Mutex<Vec<(String, PushDestination, bool)>>,
        pub integration: Mutex<VecDeque<Result<IntegrationResult, GitError>>>,
        pub failures: Mutex<Vec<(&'static str, GitError)>>,
        pub conflicted: Mutex<Vec<ConflictedFile>>,
        pub conflict_text: Mutex<String>,
        pub remotes: Vec<String>,
        /// `fetch_all` waits until cancelled.
        pub wait_for_cancel: bool,
        /// Saved bookmarks, per repository root.
        pub bookmarks: Mutex<std::collections::HashMap<std::path::PathBuf, Bookmarks>>,
        /// `load` / `save` of bookmarks fail.
        pub bookmarks_fail: std::sync::atomic::AtomicBool,
        /// Branches track `origin/<same name>` (`push_config`).
        pub tracking: std::sync::atomic::AtomicBool,
        /// `delete_branch` without force finds unmerged commits.
        pub unmerged: std::sync::atomic::AtomicBool,
    }

    /// Answers the save dialog with `answer` (`None`: cancelled) and
    /// records the proposed file names and filter counts.
    #[derive(Default)]
    pub(crate) struct FakeSavePicker {
        pub answer: RefCell<Option<std::path::PathBuf>>,
        pub requests: RefCell<Vec<(String, usize)>>,
    }

    impl SaveFilePicker for FakeSavePicker {
        fn pick_save(
            &self,
            _: Option<&Path>,
            file_name: &str,
            filters: &[cherry_git_application::SaveFilter],
        ) -> cherry_git_application::PickSaveFuture {
            self.requests
                .borrow_mut()
                .push((file_name.to_owned(), filters.len()));
            let answer = self.answer.borrow().clone();
            Box::pin(async move { answer })
        }
    }

    impl BookmarkStore for FixtureOperations {
        fn load(
            &self,
            root: &Path,
        ) -> Result<Bookmarks, cherry_git_application::BookmarkStoreError> {
            if self
                .bookmarks_fail
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                return Err("unreadable".into());
            }
            Ok(self
                .bookmarks
                .lock()
                .unwrap()
                .get(root)
                .cloned()
                .unwrap_or_default())
        }

        fn save(
            &self,
            root: &Path,
            bookmarks: &Bookmarks,
        ) -> Result<(), cherry_git_application::BookmarkStoreError> {
            if self
                .bookmarks_fail
                .load(std::sync::atomic::Ordering::SeqCst)
            {
                return Err("read-only".into());
            }
            self.calls
                .lock()
                .unwrap()
                .push(format!("bookmarks {}", bookmarks.entries().len()));
            self.bookmarks
                .lock()
                .unwrap()
                .insert(root.to_owned(), bookmarks.clone());
            Ok(())
        }
    }

    impl FixtureOperations {
        pub(crate) fn new() -> Arc<Self> {
            Arc::new(Self {
                remotes: vec!["origin".into()],
                ..Self::default()
            })
        }

        pub(crate) fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }

        pub(crate) fn fail(&self, call: &'static str, error: GitError) {
            self.failures.lock().unwrap().push((call, error));
        }

        pub(crate) fn queue(&self, result: Result<IntegrationResult, GitError>) {
            self.integration.lock().unwrap().push_back(result);
        }

        fn record(&self, name: &'static str, call: String) -> Result<(), GitError> {
            self.calls.lock().unwrap().push(call);
            let mut failures = self.failures.lock().unwrap();
            match failures.iter().position(|(failing, _)| *failing == name) {
                Some(index) => Err(failures.remove(index).1),
                None => Ok(()),
            }
        }

        fn integration(&self) -> Result<IntegrationResult, GitError> {
            self.integration
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(Ok(IntegrationResult::Completed))
        }
    }

    impl RemoteSync for FixtureOperations {
        fn fetch_all(&self, _: &Path, cancel: &CancellationToken) -> Result<(), GitError> {
            self.record("fetch", "fetch".into())?;
            while self.wait_for_cancel && !cancel.is_cancelled() {
                std::thread::yield_now();
            }
            if cancel.is_cancelled() {
                return Err(GitError::Cancelled);
            }
            Ok(())
        }

        fn fetch_all_unattended(
            &self,
            _: &Path,
            cancel: &CancellationToken,
        ) -> Result<(), GitError> {
            self.record("fetch", "fetch unattended".into())?;
            if cancel.is_cancelled() {
                return Err(GitError::Cancelled);
            }
            Ok(())
        }

        fn pull_config(&self, _: &Path) -> Result<PullConfig, GitError> {
            Ok(PullConfig::default())
        }

        fn pull(
            &self,
            _: &Path,
            strategy: PullStrategy,
            autostash: bool,
            _: &CancellationToken,
        ) -> Result<IntegrationResult, GitError> {
            self.record("pull", format!("pull {strategy:?} {autostash}"))?;
            self.integration()
        }

        fn push_config(&self, _: &Path, branch: &str) -> Result<PushConfig, GitError> {
            {
                // A query: can fail (see `fail`), but is not recorded.
                let mut failures = self.failures.lock().unwrap();
                if let Some(index) = failures.iter().position(|(name, _)| *name == "push-config") {
                    return Err(failures.remove(index).1);
                }
            }
            let tracking = self.tracking.load(std::sync::atomic::Ordering::SeqCst);
            Ok(PushConfig {
                remotes: self.remotes.clone(),
                branch_remote: tracking.then(|| "origin".to_owned()),
                branch_merge: tracking.then(|| format!("refs/heads/{branch}")),
                ..PushConfig::default()
            })
        }

        fn push(
            &self,
            _: &Path,
            branch: &str,
            destination: &PushDestination,
            force: bool,
            _: &CancellationToken,
        ) -> Result<(), GitError> {
            self.pushes
                .lock()
                .unwrap()
                .push((branch.to_owned(), destination.clone(), force));
            self.record("push", format!("push {} {force}", destination.branch))
        }

        fn push_tag(
            &self,
            _: &Path,
            remote: &str,
            tag: &TagName,
            _: &CancellationToken,
        ) -> Result<(), GitError> {
            self.record("push-tag", format!("push-tag {remote} {tag}"))
        }

        fn delete_remote_branch(
            &self,
            _: &Path,
            remote: &str,
            branch: &str,
            _: &CancellationToken,
        ) -> Result<(), GitError> {
            self.record("delete-remote", format!("delete-remote {remote} {branch}"))
        }
    }

    impl RepositoryOperations for FixtureOperations {
        fn create_branch(
            &self,
            _: &Path,
            name: &BranchName,
            base: &str,
            switch: bool,
        ) -> Result<(), GitError> {
            self.record("branch", format!("branch {name} {base} {switch}"))
        }

        fn delete_branch(
            &self,
            _: &Path,
            name: &BranchName,
            force: bool,
        ) -> Result<BranchDeletion, GitError> {
            self.record("delete-branch", format!("delete-branch {name} {force}"))?;
            let unmerged = self.unmerged.load(std::sync::atomic::Ordering::SeqCst);
            Ok(if unmerged && !force {
                BranchDeletion::NotFullyMerged
            } else {
                BranchDeletion::Deleted
            })
        }

        fn add_remote(&self, _: &Path, name: &RemoteName, url: &RemoteUrl) -> Result<(), GitError> {
            self.record("remote", format!("remote {name} {}", url.as_str()))
        }

        fn merge(
            &self,
            _: &Path,
            branch: &str,
            mode: MergeMode,
            autostash: bool,
        ) -> Result<IntegrationResult, GitError> {
            self.record("merge", format!("merge {branch} {mode:?} {autostash}"))?;
            self.integration()
        }

        fn rebase(
            &self,
            _: &Path,
            onto: &str,
            autostash: bool,
        ) -> Result<IntegrationResult, GitError> {
            self.record("rebase", format!("rebase {onto} {autostash}"))?;
            self.integration()
        }

        fn stash_push(
            &self,
            _: &Path,
            message: Option<&str>,
            untracked: bool,
        ) -> Result<(), GitError> {
            self.record("stash", format!("stash {message:?} {untracked}"))
        }

        fn stash_pop(&self, _: &Path) -> Result<IntegrationResult, GitError> {
            self.record("pop", "pop".into())?;
            self.integration()
        }

        fn stash_apply(
            &self,
            _: &Path,
            id: &str,
            pop: bool,
        ) -> Result<IntegrationResult, GitError> {
            self.record("apply", format!("apply {id} {pop}"))?;
            self.integration()
        }

        fn stash_drop(&self, _: &Path, id: &str) -> Result<(), GitError> {
            self.record("drop", format!("drop {id}"))
        }

        fn unstage_all(&self, _: &Path) -> Result<(), GitError> {
            self.record("unstage", "unstage".into())
        }

        fn in_progress(&self, _: &Path) -> Result<Option<InProgressOperation>, GitError> {
            Ok(None)
        }

        fn continue_operation(
            &self,
            _: &Path,
            operation: &InProgressOperation,
        ) -> Result<IntegrationResult, GitError> {
            self.record("continue", format!("continue {operation:?}"))?;
            self.integration()
        }

        fn abort_operation(
            &self,
            _: &Path,
            operation: &InProgressOperation,
        ) -> Result<(), GitError> {
            self.record("abort", format!("abort {operation:?}"))
        }

        fn create_tag(
            &self,
            _: &Path,
            name: &TagName,
            commit: &str,
            message: Option<&str>,
        ) -> Result<(), GitError> {
            self.record("tag", format!("tag {name} {commit} {message:?}"))
        }

        fn reset(&self, _: &Path, commit: &str, mode: ResetMode) -> Result<(), GitError> {
            self.record("reset", format!("reset {commit} {mode:?}"))
        }

        fn revert(
            &self,
            _: &Path,
            commit: &str,
            no_commit: bool,
        ) -> Result<IntegrationResult, GitError> {
            self.record("revert", format!("revert {commit} {no_commit}"))?;
            self.integration()
        }

        fn cherry_pick(&self, _: &Path, commit: &str) -> Result<IntegrationResult, GitError> {
            self.record("cherry-pick", format!("cherry-pick {commit}"))?;
            self.integration()
        }

        fn archive(
            &self,
            _: &Path,
            commit: &str,
            destination: &Path,
            format: ArchiveFormat,
        ) -> Result<(), GitError> {
            self.record(
                "archive",
                format!("archive {commit} {} {format:?}", destination.display()),
            )
        }

        fn create_patch(&self, _: &Path, commit: &str, destination: &Path) -> Result<(), GitError> {
            self.record("patch", format!("patch {commit} {}", destination.display()))
        }

        fn add_worktree(&self, _: &Path, commit: &str, destination: &Path) -> Result<(), GitError> {
            self.record(
                "worktree",
                format!("worktree {commit} {}", destination.display()),
            )
        }

        fn add_worktree_on_new_branch(
            &self,
            _: &Path,
            branch: &str,
            destination: &Path,
        ) -> Result<(), GitError> {
            self.record(
                "worktree-branch",
                format!("worktree-branch {branch} {}", destination.display()),
            )
        }

        fn remove_worktree(&self, _: &Path, path: &Path) -> Result<(), GitError> {
            self.record(
                "remove-worktree",
                format!("remove-worktree {}", path.display()),
            )
        }
    }

    impl ConflictResolution for FixtureOperations {
        fn conflicted_files(&self, _: &Path) -> Result<Vec<ConflictedFile>, GitError> {
            self.record("conflicts", "conflicts".into())?;
            Ok(self.conflicted.lock().unwrap().clone())
        }

        fn read_conflict(&self, _: &Path, path: &str) -> Result<String, GitError> {
            self.record("read", format!("read {path}"))?;
            Ok(self.conflict_text.lock().unwrap().clone())
        }

        fn resolve_with_text(&self, _: &Path, path: &str, text: &str) -> Result<(), GitError> {
            self.record("resolve", format!("resolve {path} {text:?}"))?;
            self.conflicted
                .lock()
                .unwrap()
                .retain(|file| file.path != path);
            Ok(())
        }

        fn resolve_with_side(
            &self,
            _: &Path,
            path: &str,
            side: ConflictSide,
        ) -> Result<(), GitError> {
            self.record("resolve", format!("resolve {path} {side:?}"))?;
            self.conflicted
                .lock()
                .unwrap()
                .retain(|file| file.path != path);
            Ok(())
        }
    }

    pub(crate) fn operation_services(fake: &Arc<FixtureOperations>) -> OperationServices {
        OperationServices {
            fetch: Fetch::new(Arc::clone(fake) as _),
            background_fetch: BackgroundFetch::new(Arc::clone(fake) as _),
            pull: Pull::new(Arc::clone(fake) as _),
            push: Push::new(Arc::clone(fake) as _),
            prepare_push: PreparePush::new(Arc::clone(fake) as _),
            create_branch: CreateBranch::new(Arc::clone(fake) as _),
            add_remote: AddRemote::new(Arc::clone(fake) as _),
            prepare_branch_deletion: PrepareBranchDeletion::new(Arc::clone(fake) as _),
            delete_branch: DeleteBranch::new(Arc::clone(fake) as _),
            delete_remote_branch: DeleteRemoteBranch::new(Arc::clone(fake) as _),
            merge: Merge::new(Arc::clone(fake) as _),
            rebase: Rebase::new(Arc::clone(fake) as _),
            stash: StashChanges::new(Arc::clone(fake) as _),
            pop_stash: PopStash::new(Arc::clone(fake) as _),
            apply_stash: ApplyStash::new(Arc::clone(fake) as _),
            drop_stash: DropStash::new(Arc::clone(fake) as _),
            create_tag: CreateTag::new(Arc::clone(fake) as _),
            push_tag: PushTag::new(Arc::clone(fake) as _),
            reset: ResetBranch::new(Arc::clone(fake) as _),
            revert: RevertCommit::new(Arc::clone(fake) as _),
            cherry_pick: CherryPick::new(Arc::clone(fake) as _),
            archive: ArchiveCommit::new(Arc::clone(fake) as _),
            create_patch: CreatePatch::new(Arc::clone(fake) as _),
            create_worktree: CreateWorktree::new(Arc::clone(fake) as _),
            remove_worktree: RemoveWorktree::new(Arc::clone(fake) as _),
            bookmarks: ManageBookmarks::new(Arc::clone(fake) as _),
        }
    }

    pub(crate) fn conflict_services(fake: &Arc<FixtureOperations>) -> ConflictServices {
        ConflictServices {
            load_conflicts: LoadConflicts::new(Arc::clone(fake) as _),
            load_conflict_file: LoadConflictFile::new(Arc::clone(fake) as _),
            resolve: ResolveConflict::new(Arc::clone(fake) as _),
            finish: FinishConflicts::new(Arc::clone(fake) as _),
            abort: AbortOperation::new(Arc::clone(fake) as _),
        }
    }

    pub(crate) struct Harness {
        pub window: MainWindow,
        pub git: Arc<FixtureGit>,
        pub fake: Arc<FixtureOperations>,
        pub toasts: Rc<ToastController>,
        pub toolbar: Rc<RefCell<ToolbarViewModel>>,
        pub repository: Rc<RepositoryController>,
        pub confirmations: Rc<Confirmations>,
        pub conflicts: Rc<ConflictController>,
        pub operations: Rc<OperationController>,
        pub save_picker: Rc<FakeSavePicker>,
    }

    /// Everything wired to fakes, with `snapshot` (or the fixture) open.
    pub(crate) fn harness_with(snapshot: Option<RepositorySnapshot>) -> Harness {
        let window = window();
        let git = Arc::new(FixtureGit::default());
        *git.snapshot.lock().unwrap() = snapshot;
        let fake = FixtureOperations::new();
        let toolbar = Rc::new(RefCell::new(initial_toolbar()));
        let repository_services = services(Arc::clone(&git));
        let repository = RepositoryController::new(ControllerParts {
            toolbar: Rc::clone(&toolbar),
            ..parts_with_services(&window, repository_services)
        });
        repository.open(fixture_snapshot().root);
        let toasts = ToastController::new(&window);
        let confirmations = Confirmations::new(slint::ComponentHandle::as_weak(&window));
        let conflicts = ConflictController::new(ConflictParts {
            window: slint::ComponentHandle::as_weak(&window),
            services: conflict_services(&fake),
            repository: Rc::clone(&repository),
            toasts: Rc::clone(&toasts),
            confirmations: Rc::clone(&confirmations),
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
        });
        let banner = Rc::clone(&conflicts);
        repository.add_render_listener(Box::new(move || banner.render_banner()));
        let save_picker = Rc::new(FakeSavePicker::default());
        let operations = OperationController::new(OperationParts {
            window: slint::ComponentHandle::as_weak(&window),
            services: operation_services(&fake),
            repository: Rc::clone(&repository),
            conflicts: Rc::clone(&conflicts),
            confirmations: Rc::clone(&confirmations),
            toasts: Rc::clone(&toasts),
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
            toolbar: Rc::clone(&toolbar),
            save_picker: Rc::clone(&save_picker) as _,
        });
        Harness {
            save_picker,
            window,
            git,
            fake,
            toasts,
            toolbar,
            repository,
            confirmations,
            conflicts,
            operations,
        }
    }

    /// Futures kept by a spawner instead of being run.
    type ParkedFutures = Rc<RefCell<Vec<std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>>>>;

    pub(crate) fn harness() -> Harness {
        harness_with(None)
    }

    pub(crate) fn toasts(harness: &Harness) -> Vec<(ToastMessage, String, Vec<ToastActionKind>)> {
        harness
            .toasts
            .toasts()
            .into_iter()
            .filter(|toast| !toast.leaving)
            .map(|toast| (toast.message, toast.arg, toast.actions))
            .collect()
    }

    pub(crate) fn last_toast(harness: &Harness) -> (ToastMessage, String, Vec<ToastActionKind>) {
        toasts(harness).pop().expect("a toast")
    }

    /// Picks `action` on the newest toast.
    pub(crate) fn pick(harness: &Harness, action: ToastActionKind) {
        let toast = harness
            .toasts
            .toasts()
            .into_iter()
            .rfind(|toast| !toast.leaving)
            .expect("a toast");
        harness.toasts.invoke(toast.id, action);
    }

    #[test]
    fn fetch_reports_success_and_reloads() {
        let harness = harness();
        harness.operations.action(ToolbarAction::Fetch);
        assert_eq!(harness.fake.calls(), vec!["fetch"]);
        assert_eq!(last_toast(&harness).0, ToastMessage::Fetched);
        assert_eq!(harness.toolbar.borrow().running, None);
        // The progress toast was closed.
        assert!(
            !toasts(&harness)
                .iter()
                .any(|(message, ..)| *message == ToastMessage::Fetching)
        );
    }

    #[test]
    fn failed_fetch_offers_retry() {
        let harness = harness();
        harness.fake.fail(
            "fetch",
            GitError::CommandFailed {
                command: "fetch".into(),
                message: "offline".into(),
            },
        );
        harness.operations.action(ToolbarAction::Fetch);
        let (message, _, actions) = last_toast(&harness);
        assert_eq!(message, ToastMessage::FetchFailed);
        assert_eq!(
            actions,
            vec![ToastActionKind::Retry, ToastActionKind::Dismiss]
        );
        pick(&harness, ToastActionKind::Retry);
        assert_eq!(harness.fake.calls(), vec!["fetch", "fetch"]);
        assert_eq!(last_toast(&harness).0, ToastMessage::Fetched);
    }

    #[test]
    fn authentication_and_cancellation_have_their_own_toasts() {
        let harness = harness();
        harness.fake.fail(
            "fetch",
            GitError::AuthenticationFailed {
                message: "denied".into(),
            },
        );
        harness.operations.action(ToolbarAction::Fetch);
        assert_eq!(last_toast(&harness).0, ToastMessage::AuthenticationFailed);
        harness.fake.fail("fetch", GitError::Cancelled);
        harness.operations.action(ToolbarAction::Fetch);
        assert_eq!(last_toast(&harness).0, ToastMessage::Cancelled);
    }

    #[test]
    fn progress_toast_cancels_the_running_operation() {
        let harness = harness();
        // A spawner that keeps the future so the operation stays running.
        let parked: ParkedFutures = Rc::default();
        let queue = Rc::clone(&parked);
        let fake = Arc::new(FixtureOperations {
            wait_for_cancel: true,
            ..FixtureOperations::default()
        });
        let operations = OperationController::new(OperationParts {
            window: slint::ComponentHandle::as_weak(&harness.window),
            services: operation_services(&fake),
            repository: Rc::clone(&harness.repository),
            conflicts: Rc::clone(&harness.conflicts),
            confirmations: Rc::clone(&harness.confirmations),
            toasts: Rc::clone(&harness.toasts),
            worker: Rc::new(RepositoryWorker::spawn().unwrap()),
            spawn: Rc::new(move |future| queue.borrow_mut().push(future)),
            toolbar: Rc::clone(&harness.toolbar),
            save_picker: Rc::new(FakeSavePicker::default()),
        });
        operations.action(ToolbarAction::Fetch);
        assert_eq!(harness.toolbar.borrow().running, Some(ToolbarAction::Fetch));
        // A second click while running does nothing.
        operations.action(ToolbarAction::Push);
        let (message, _, actions) = last_toast(&harness);
        assert_eq!(message, ToastMessage::Fetching);
        assert_eq!(actions, vec![ToastActionKind::Cancel]);
        pick(&harness, ToastActionKind::Cancel);
        let future = parked.borrow_mut().pop().unwrap();
        crate::repository_worker::tests::block_on(future);
        assert_eq!(harness.toolbar.borrow().running, None);
        assert_eq!(fake.calls(), vec!["fetch"]);
        assert_eq!(last_toast(&harness).0, ToastMessage::Cancelled);
    }

    #[test]
    fn pull_reports_up_to_date_and_updates() {
        let harness = harness_with(Some(clean_snapshot()));
        harness.fake.queue(Ok(IntegrationResult::UpToDate));
        harness.operations.action(ToolbarAction::Pull);
        assert_eq!(last_toast(&harness).0, ToastMessage::PullUpToDate);
        harness.operations.action(ToolbarAction::Pull);
        assert_eq!(last_toast(&harness).0, ToastMessage::Pulled);
        assert_eq!(
            harness.fake.calls(),
            vec!["pull FastForwardOnly false", "pull FastForwardOnly false"]
        );
    }

    fn clean_snapshot() -> RepositorySnapshot {
        let mut snapshot = fixture_snapshot();
        snapshot.working_tree = cherry_git_domain::WorkingTreeStatus::default();
        snapshot
    }

    #[test]
    fn pull_with_changes_asks_first_and_stashes_around_it() {
        let harness = harness();
        harness.operations.action(ToolbarAction::Pull);
        assert!(harness.window.get_confirm_open());
        assert!(harness.fake.calls().is_empty());
        harness.confirmations.accept(false);
        assert!(!harness.window.get_confirm_open());
        assert_eq!(harness.fake.calls(), vec!["pull FastForwardOnly true"]);
        harness.operations.action(ToolbarAction::Pull);
        harness.operations.dialog_cancelled();
        assert_eq!(harness.fake.calls().len(), 1);
    }

    #[test]
    fn diverged_pull_offers_merge_or_rebase() {
        let harness = harness_with(Some(clean_snapshot()));
        harness.fake.queue(Err(GitError::Diverged));
        harness.operations.action(ToolbarAction::Pull);
        let (message, branch, actions) = last_toast(&harness);
        assert_eq!(
            (message, branch.as_str()),
            (ToastMessage::PullDiverged, "main")
        );
        assert_eq!(
            actions,
            vec![
                ToastActionKind::Merge,
                ToastActionKind::Rebase,
                ToastActionKind::Dismiss
            ]
        );
        pick(&harness, ToastActionKind::Rebase);
        assert_eq!(harness.fake.calls().last().unwrap(), "pull Rebase false");
        harness.fake.queue(Err(GitError::Diverged));
        harness.operations.action(ToolbarAction::Pull);
        pick(&harness, ToastActionKind::Merge);
        assert_eq!(harness.fake.calls().last().unwrap(), "pull Merge false");
        harness.fake.queue(Err(GitError::Diverged));
        harness.operations.action(ToolbarAction::Pull);
        pick(&harness, ToastActionKind::Dismiss);
        assert_eq!(harness.fake.calls().len(), 5);
    }

    #[test]
    fn failed_pull_can_be_retried() {
        let harness = harness_with(Some(clean_snapshot()));
        harness.fake.fail("pull", GitError::GitNotFound);
        harness.operations.action(ToolbarAction::Pull);
        assert_eq!(last_toast(&harness).0, ToastMessage::PullFailed);
        pick(&harness, ToastActionKind::Retry);
        assert_eq!(last_toast(&harness).0, ToastMessage::Pulled);
    }

    #[test]
    fn push_reports_success() {
        let harness = harness();
        harness.operations.action(ToolbarAction::Push);
        assert_eq!(harness.fake.calls(), vec!["push main false"]);
        let (message, branch, _) = last_toast(&harness);
        assert_eq!((message, branch.as_str()), (ToastMessage::Pushed, "main"));
    }

    /// Gives `main` a profile that asks (or not) before pushing.
    fn profile_main(harness: &Harness, confirm_push: bool) {
        harness
            .operations
            .set_profile_lookup(Rc::new(move |branch| {
                (branch == "main").then(|| {
                    BranchProfile::new(
                        "main",
                        "Production",
                        "#d32f2f",
                        cherry_git_domain::ProfileIcon::Warning,
                        "Live",
                        confirm_push,
                    )
                    .expect("valid profile")
                })
            }));
    }

    fn push_confirm_open(harness: &Harness) -> bool {
        slint::ComponentHandle::global::<crate::ui::ProfileBridge>(&harness.window)
            .get_push_confirm_open()
    }

    #[test]
    fn a_profile_requiring_confirmation_asks_before_pushing() {
        let harness = harness();
        profile_main(&harness, true);
        harness.operations.action(ToolbarAction::Push);
        assert!(harness.fake.calls().is_empty(), "nothing pushed yet");
        assert!(push_confirm_open(&harness));
        let bridge = slint::ComponentHandle::global::<crate::ui::ProfileBridge>(&harness.window);
        assert_eq!(bridge.get_push_branch(), "main");
        assert_eq!(bridge.get_push_profile().name, "Production");
        assert_eq!(bridge.get_push_profile().subject, "Live");

        harness.operations.push_confirmed();
        assert!(!push_confirm_open(&harness));
        assert_eq!(harness.fake.calls(), vec!["push main false"]);
        assert_eq!(last_toast(&harness).0, ToastMessage::Pushed);
    }

    #[test]
    fn cancelling_the_push_confirmation_pushes_nothing() {
        let harness = harness();
        profile_main(&harness, true);
        harness.operations.after_commit(CommitKind::Push);
        assert!(push_confirm_open(&harness));
        harness.operations.push_cancelled();
        assert!(!push_confirm_open(&harness));
        // A late confirmation does nothing.
        harness.operations.push_confirmed();
        assert!(harness.fake.calls().is_empty());
    }

    #[test]
    fn profiles_without_confirmation_or_no_profile_push_at_once() {
        let harness = harness();
        harness.operations.action(ToolbarAction::Push);
        profile_main(&harness, false);
        harness.operations.action(ToolbarAction::Push);
        assert!(!push_confirm_open(&harness));
        assert_eq!(
            harness.fake.calls(),
            vec!["push main false", "push main false"]
        );
    }

    #[test]
    fn retrying_a_confirmed_push_does_not_ask_again() {
        let harness = harness_with(Some(clean_snapshot()));
        profile_main(&harness, true);
        harness.fake.fail("push", GitError::GitNotFound);
        harness.operations.action(ToolbarAction::Push);
        harness.operations.push_confirmed();
        assert_eq!(last_toast(&harness).0, ToastMessage::PushFailed);
        pick(&harness, ToastActionKind::Retry);
        assert!(!push_confirm_open(&harness));
        assert_eq!(last_toast(&harness).0, ToastMessage::Pushed);
    }

    #[test]
    fn rejected_push_offers_pull_or_confirmed_force_push() {
        let harness = harness_with(Some(clean_snapshot()));
        harness.fake.fail(
            "push",
            GitError::Rejected {
                message: "fetch first".into(),
            },
        );
        harness.operations.action(ToolbarAction::Push);
        let (message, _, actions) = last_toast(&harness);
        assert_eq!(message, ToastMessage::PushRejected);
        assert_eq!(
            actions,
            vec![
                ToastActionKind::Pull,
                ToastActionKind::ForcePush,
                ToastActionKind::Dismiss
            ]
        );
        pick(&harness, ToastActionKind::ForcePush);
        assert!(harness.window.get_confirm_open());
        harness.confirmations.accept(false);
        assert_eq!(harness.fake.calls().last().unwrap(), "push main true");
        harness.fake.fail(
            "push",
            GitError::Rejected {
                message: "x".into(),
            },
        );
        harness.operations.action(ToolbarAction::Push);
        pick(&harness, ToastActionKind::Pull);
        assert_eq!(
            harness.fake.calls().last().unwrap(),
            "pull FastForwardOnly false"
        );
    }

    #[test]
    fn push_without_remote_says_so() {
        let harness = harness();
        let fake = Arc::new(FixtureOperations::default());
        let operations = OperationController::new(OperationParts {
            window: slint::ComponentHandle::as_weak(&harness.window),
            services: operation_services(&fake),
            repository: Rc::clone(&harness.repository),
            conflicts: Rc::clone(&harness.conflicts),
            confirmations: Rc::clone(&harness.confirmations),
            toasts: Rc::clone(&harness.toasts),
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
            toolbar: Rc::clone(&harness.toolbar),
            save_picker: Rc::new(FakeSavePicker::default()),
        });
        operations.action(ToolbarAction::Push);
        assert_eq!(last_toast(&harness).0, ToastMessage::NoPushRemote);
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn create_branch_dialog_validates_and_creates() {
        let harness = harness();
        harness.operations.action(ToolbarAction::CreateBranch);
        assert!(harness.window.get_create_branch_open());
        harness.operations.branch_name_edited("main");
        assert_eq!(
            harness.window.get_create_branch().problem,
            crate::ui::BranchNameProblem::Exists
        );
        harness.operations.branch_name_edited("feature/new");
        assert_eq!(
            harness.window.get_create_branch().problem,
            crate::ui::BranchNameProblem::None
        );
        // Invalid names are ignored even if confirmed.
        harness
            .operations
            .create_branch_confirmed("bad name", 0, true);
        assert!(harness.fake.calls().is_empty());
        harness
            .operations
            .create_branch_confirmed("feature/new", 1, true);
        assert!(!harness.window.get_create_branch_open());
        assert_eq!(
            harness.fake.calls(),
            vec!["branch feature/new feature/agent-panel true"]
        );
        let (message, name, _) = last_toast(&harness);
        assert_eq!(
            (message, name.as_str()),
            (ToastMessage::BranchCreatedAndSwitched, "feature/new")
        );
        harness.operations.action(ToolbarAction::CreateBranch);
        harness
            .operations
            .create_branch_confirmed("other", 0, false);
        assert_eq!(
            harness.fake.calls().last().unwrap(),
            "branch other HEAD false"
        );
        assert_eq!(last_toast(&harness).0, ToastMessage::BranchCreated);
        harness.fake.fail("branch", GitError::GitNotFound);
        harness.operations.action(ToolbarAction::CreateBranch);
        harness
            .operations
            .create_branch_confirmed("third", 0, false);
        assert_eq!(last_toast(&harness).0, ToastMessage::BranchCreateFailed);
        // Without an open dialog nothing happens.
        harness
            .operations
            .create_branch_confirmed("fourth", 0, false);
        assert_eq!(harness.fake.calls().len(), 3);
    }

    #[test]
    fn add_remote_dialog_validates_and_adds() {
        use crate::ui::RemoteProblem as Problem;
        let harness = harness();
        let url = "https://example.com/r.git";
        harness.operations.action(ToolbarAction::AddRemote);
        assert!(harness.window.get_add_remote_open());
        // The fixture has `origin`, so no name is suggested.
        assert_eq!(harness.window.get_add_remote_name(), "");
        assert_eq!(harness.window.get_add_remote().problem, Problem::EmptyName);
        harness.operations.remote_edited("origin", url);
        assert_eq!(harness.window.get_add_remote().problem, Problem::NameExists);
        harness.operations.remote_edited("upstream", "");
        assert_eq!(harness.window.get_add_remote().problem, Problem::EmptyUrl);
        harness.operations.remote_edited("upstream", url);
        assert_eq!(harness.window.get_add_remote().problem, Problem::None);
        // Invalid input is ignored even if confirmed.
        harness.operations.add_remote_confirmed("bad name", url);
        harness.operations.add_remote_confirmed("upstream", "-x");
        assert!(harness.fake.calls().is_empty());
        harness.operations.add_remote_confirmed("upstream", url);
        assert!(!harness.window.get_add_remote_open());
        assert_eq!(harness.fake.calls(), vec![format!("remote upstream {url}")]);
        let (message, name, _) = last_toast(&harness);
        assert_eq!(
            (message, name.as_str()),
            (ToastMessage::RemoteAdded, "upstream")
        );
        harness.fake.fail("remote", GitError::GitNotFound);
        harness.operations.action(ToolbarAction::AddRemote);
        harness.operations.add_remote_confirmed("other", url);
        assert_eq!(last_toast(&harness).0, ToastMessage::RemoteAddFailed);
        // Without an open dialog nothing happens; cancelling closes it.
        harness.operations.add_remote_confirmed("third", url);
        assert_eq!(harness.fake.calls().len(), 2);
        harness.operations.action(ToolbarAction::AddRemote);
        harness.operations.dialog_cancelled();
        assert!(!harness.window.get_add_remote_open());
        harness.operations.add_remote_confirmed("third", url);
        assert_eq!(harness.fake.calls().len(), 2);
    }

    #[test]
    fn stash_dialog_stashes_with_the_message() {
        let harness = harness();
        harness.operations.action(ToolbarAction::Stash);
        assert!(harness.window.get_stash_open());
        harness.operations.stash_confirmed("wip".into(), false);
        assert!(!harness.window.get_stash_open());
        assert_eq!(harness.fake.calls(), vec!["stash Some(\"wip\") false"]);
        assert_eq!(last_toast(&harness).0, ToastMessage::Stashed);
        harness.fake.fail("stash", GitError::GitNotFound);
        harness.operations.action(ToolbarAction::Stash);
        harness.operations.stash_confirmed(String::new(), true);
        assert_eq!(last_toast(&harness).0, ToastMessage::StashFailed);
    }

    #[test]
    fn merge_dialog_reports_each_outcome() {
        let harness = harness();
        let merge = |mode, result| {
            harness.fake.queue(result);
            harness.operations.action(ToolbarAction::Merge);
            assert!(harness.window.get_integrate_open());
            assert!(!harness.window.get_integrate().rebase);
            harness.operations.integrate_confirmed(0, mode, true);
            last_toast(&harness).0
        };
        assert_eq!(
            merge(MergeMode::NoFastForward, Ok(IntegrationResult::Completed)),
            ToastMessage::Merged
        );
        assert_eq!(
            merge(MergeMode::Squash, Ok(IntegrationResult::Completed)),
            ToastMessage::MergeSquashed
        );
        assert_eq!(
            merge(MergeMode::default(), Ok(IntegrationResult::UpToDate)),
            ToastMessage::UpToDate
        );
        assert_eq!(
            merge(MergeMode::default(), Err(GitError::GitNotFound)),
            ToastMessage::MergeFailed
        );
        assert_eq!(
            harness.fake.calls()[0],
            "merge feature/agent-panel NoFastForward true"
        );
    }

    #[test]
    fn rebase_dialog_reports_each_outcome() {
        let harness = harness();
        let rebase = |result| {
            harness.fake.queue(result);
            harness.operations.action(ToolbarAction::Rebase);
            assert!(harness.window.get_integrate().rebase);
            harness
                .operations
                .integrate_confirmed(0, MergeMode::default(), false);
            last_toast(&harness).0
        };
        assert_eq!(
            rebase(Ok(IntegrationResult::Completed)),
            ToastMessage::Rebased
        );
        assert_eq!(
            rebase(Ok(IntegrationResult::UpToDate)),
            ToastMessage::UpToDate
        );
        assert_eq!(
            rebase(Err(GitError::GitNotFound)),
            ToastMessage::RebaseFailed
        );
        // An out-of-range branch closes the dialog without running.
        harness.operations.action(ToolbarAction::Rebase);
        harness
            .operations
            .integrate_confirmed(99, MergeMode::default(), false);
        assert!(!harness.window.get_integrate_open());
        assert_eq!(harness.fake.calls().len(), 3);
    }

    #[test]
    fn conflicting_merge_opens_the_resolver() {
        let harness = harness();
        *harness.fake.conflicted.lock().unwrap() = vec![ConflictedFile {
            path: "a.txt".into(),
            kind: ConflictKind::Content,
        }];
        *harness.fake.conflict_text.lock().unwrap() =
            "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> x\n".into();
        harness.fake.queue(Ok(IntegrationResult::Conflicts));
        harness.operations.action(ToolbarAction::Merge);
        harness
            .operations
            .integrate_confirmed(0, MergeMode::default(), false);
        assert_eq!(last_toast(&harness).0, ToastMessage::ConflictsFound);
        assert!(harness.conflicts.is_open());
        assert!(harness.window.get_resolver_open());
        assert_eq!(crate::bindings::resolver_hunk_count(&harness.window), 1);
    }

    #[test]
    fn merge_from_a_sidebar_branch_merges_it_into_the_checked_out_one() {
        let harness = harness();
        // Sidebar branch 1 of the fixture.
        harness.operations.merge_branch(1);
        assert_eq!(
            harness.fake.calls(),
            ["merge fix/rebase-conflict FastForwardIfPossible false"]
        );
        assert!(!harness.window.get_integrate_open());
        assert_eq!(
            last_toast(&harness).0,
            ToastMessage::Merged,
            "the outcome is reported"
        );
        harness.fake.fail("merge", GitError::GitNotFound);
        harness.operations.merge_branch(0);
        assert_eq!(last_toast(&harness).0, ToastMessage::MergeFailed);
    }

    #[test]
    fn merge_in_branch_folders_uses_the_row_of_the_branch() {
        let harness = harness();
        harness
            .repository
            .set_branch_layout(cherry_git_domain::BranchLayout::Folders);
        // Rows: 0 feature, 1 agent-panel, 2 fix, 3 rebase-conflict, ...
        harness.operations.merge_branch(2);
        assert!(harness.fake.calls().is_empty(), "a folder does nothing");
        harness.operations.merge_branch(3);
        assert_eq!(
            harness.fake.calls(),
            ["merge fix/rebase-conflict FastForwardIfPossible false"]
        );
    }

    #[test]
    fn merge_from_a_sidebar_branch_with_conflicts_opens_the_resolver() {
        let harness = harness();
        *harness.fake.conflicted.lock().unwrap() = vec![ConflictedFile {
            path: "a.txt".into(),
            kind: ConflictKind::Content,
        }];
        *harness.fake.conflict_text.lock().unwrap() =
            "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> x\n".into();
        harness.fake.queue(Ok(IntegrationResult::Conflicts));
        harness.operations.merge_branch(0);
        assert!(harness.conflicts.is_open());
    }

    #[test]
    fn merge_from_a_sidebar_branch_needs_another_idle_branch() {
        let harness = harness();
        let current = fixture_snapshot()
            .local_branches
            .iter()
            .position(|branch| branch.name == "main")
            .unwrap();
        harness.operations.merge_branch(current);
        harness.operations.merge_branch(10_000);
        harness.toolbar.borrow_mut().running = Some(ToolbarAction::Fetch);
        harness.operations.merge_branch(0);
        assert!(harness.fake.calls().is_empty());
    }

    #[test]
    fn merge_from_a_sidebar_branch_needs_a_checked_out_branch() {
        let mut detached = fixture_snapshot();
        detached.head = cherry_git_domain::Head::Detached("5d02e7a".into());
        let harness = harness_with(Some(detached));
        harness.operations.merge_branch(0);
        assert!(harness.fake.calls().is_empty());
    }

    #[test]
    fn merge_from_a_sidebar_branch_waits_for_an_unfinished_operation() {
        let mut merging = fixture_snapshot();
        merging.operation = Some(InProgressOperation::Merge);
        let harness = harness_with(Some(merging));
        harness.operations.merge_branch(0);
        assert!(harness.fake.calls().is_empty());
    }

    #[test]
    fn pop_reports_success_conflicts_and_failure() {
        let harness = harness();
        harness.operations.action(ToolbarAction::Pop);
        assert_eq!(last_toast(&harness).0, ToastMessage::StashPopped);
        harness.fake.queue(Ok(IntegrationResult::Conflicts));
        harness.operations.action(ToolbarAction::Pop);
        assert!(harness.conflicts.is_open());
        harness.fake.fail("pop", GitError::GitNotFound);
        harness.operations.action(ToolbarAction::Pop);
        assert_eq!(last_toast(&harness).0, ToastMessage::PopFailed);
    }

    fn stash_id(index: usize) -> String {
        fixture_snapshot().stashes[index].id.clone()
    }

    #[test]
    fn chosen_stash_is_applied_and_kept() {
        let harness = harness();
        harness
            .operations
            .stash_command(StashCommand::Apply, Some(1));
        assert_eq!(
            harness.fake.calls(),
            vec![format!("apply {} false", stash_id(1))]
        );
        let (message, arg, _) = last_toast(&harness);
        assert_eq!(message, ToastMessage::StashApplied);
        assert_eq!(arg, "spike markdown");
    }

    #[test]
    fn stash_shown_in_the_inspector_is_popped() {
        let harness = harness();
        // Nothing is shown yet: nothing to pop.
        harness.operations.stash_command(StashCommand::Pop, None);
        assert!(harness.fake.calls().is_empty());
        harness.repository.select_stash(0);
        harness.operations.stash_command(StashCommand::Pop, None);
        assert_eq!(
            harness.fake.calls(),
            vec![format!("apply {} true", stash_id(0))]
        );
        assert_eq!(last_toast(&harness).0, ToastMessage::StashEntryPopped);
    }

    #[test]
    fn conflicting_pop_of_a_chosen_stash_drops_that_stash_when_finished() {
        let harness = harness();
        harness.fake.queue(Ok(IntegrationResult::Conflicts));
        let mut conflicted = fixture_snapshot();
        conflicted.operation = Some(InProgressOperation::StashApply);
        *harness.git.snapshot.lock().unwrap() = Some(conflicted);
        harness.operations.stash_command(StashCommand::Pop, Some(1));
        assert!(harness.conflicts.is_open());
        *harness.git.snapshot.lock().unwrap() = Some(fixture_snapshot());
        harness.conflicts.continue_operation();
        let calls = harness.fake.calls();
        assert_eq!(calls.last(), Some(&format!("drop {}", stash_id(1))));
    }

    #[test]
    fn conflicting_apply_keeps_the_stash_when_finished() {
        let harness = harness();
        harness.fake.queue(Ok(IntegrationResult::Conflicts));
        let mut conflicted = fixture_snapshot();
        conflicted.operation = Some(InProgressOperation::StashApply);
        *harness.git.snapshot.lock().unwrap() = Some(conflicted);
        harness
            .operations
            .stash_command(StashCommand::Apply, Some(1));
        assert!(harness.conflicts.is_open());
        *harness.git.snapshot.lock().unwrap() = Some(fixture_snapshot());
        harness.conflicts.continue_operation();
        assert!(
            harness
                .fake
                .calls()
                .iter()
                .all(|call| !call.starts_with("drop"))
        );
    }

    #[test]
    fn deleting_a_stash_asks_first() {
        let harness = harness();
        harness
            .operations
            .stash_command(StashCommand::Drop, Some(0));
        assert!(harness.window.get_confirm_open());
        assert_eq!(harness.window.get_confirm().arg, "tweak lane colors");
        harness.confirmations.cancel();
        assert!(harness.fake.calls().is_empty());

        harness
            .operations
            .stash_command(StashCommand::Drop, Some(0));
        harness.confirmations.accept(false);
        assert_eq!(harness.fake.calls(), vec![format!("drop {}", stash_id(0))]);
        let (message, arg, _) = last_toast(&harness);
        assert_eq!(message, ToastMessage::StashDropped);
        assert_eq!(arg, "tweak lane colors");
    }

    #[test]
    fn stash_failures_are_reported_and_missing_stashes_ignored() {
        let harness = harness();
        harness
            .operations
            .stash_command(StashCommand::Apply, Some(9));
        assert!(harness.fake.calls().is_empty());
        harness.fake.fail("apply", GitError::GitNotFound);
        harness
            .operations
            .stash_command(StashCommand::Apply, Some(0));
        assert_eq!(last_toast(&harness).0, ToastMessage::StashApplyFailed);
        harness.fake.fail("drop", GitError::GitNotFound);
        harness
            .operations
            .stash_command(StashCommand::Drop, Some(0));
        harness.confirmations.accept(false);
        assert_eq!(last_toast(&harness).0, ToastMessage::StashDropFailed);
    }

    #[test]
    fn worktrees_are_deleted_after_confirming() {
        let harness = harness();
        let path = fixture_snapshot().worktrees[0].path.clone();
        harness.operations.remove_worktree(9);
        harness.operations.remove_worktree(0);
        assert!(harness.fake.calls().is_empty(), "asks first");
        assert!(harness.window.get_confirm_open());
        assert_eq!(
            harness.window.get_confirm().kind,
            crate::ui::ConfirmKind::RemoveWorktree
        );
        harness.confirmations.accept(false);
        assert_eq!(
            harness.fake.calls(),
            [format!("remove-worktree {}", path.display())]
        );
        let (message, arg, _) = last_toast(&harness);
        assert_eq!(
            (message, arg),
            (ToastMessage::WorktreeRemoved, path.display().to_string())
        );
        harness.fake.fail("remove-worktree", GitError::GitNotFound);
        harness.operations.remove_worktree(0);
        harness.confirmations.accept(false);
        assert_eq!(last_toast(&harness).0, ToastMessage::WorktreeRemoveFailed);
    }

    /// Sidebar rows of the fixture's branches.
    const TRACKED_ROW: usize = 0; // feature/agent-panel, tracks origin
    const GONE_ROW: usize = 1; // fix/rebase-conflict, upstream gone
    const HEAD_ROW: usize = 2; // main, checked out

    fn set(flag: &std::sync::atomic::AtomicBool) {
        flag.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    #[test]
    fn branches_are_deleted_after_confirming() {
        let harness = harness();
        harness.operations.delete_branch(GONE_ROW);
        assert!(harness.fake.calls().is_empty(), "asks first");
        assert!(harness.window.get_confirm_open());
        let confirm = harness.window.get_confirm();
        assert_eq!(confirm.kind, crate::ui::ConfirmKind::DeleteBranch);
        assert_eq!(confirm.arg, "fix/rebase-conflict");
        assert_eq!(confirm.option, "", "a gone upstream is not offered");
        harness.confirmations.accept(true);
        assert_eq!(
            harness.fake.calls(),
            ["delete-branch fix/rebase-conflict false"]
        );
        assert_eq!(
            last_toast(&harness),
            (
                ToastMessage::BranchDeleted,
                "fix/rebase-conflict".to_owned(),
                vec![]
            )
        );
    }

    #[test]
    fn cancelling_keeps_the_branch() {
        let harness = harness();
        harness.operations.delete_branch(GONE_ROW);
        harness.confirmations.cancel();
        assert!(!harness.window.get_confirm_open());
        assert!(harness.fake.calls().is_empty());
    }

    #[test]
    fn unmerged_branches_need_a_second_confirmation() {
        let harness = harness();
        set(&harness.fake.unmerged);
        harness.operations.delete_branch(GONE_ROW);
        harness.confirmations.accept(false);
        assert!(harness.window.get_confirm_open(), "asks again");
        assert_eq!(
            harness.window.get_confirm().kind,
            crate::ui::ConfirmKind::ForceDeleteBranch
        );
        assert!(
            toasts(&harness).is_empty(),
            "no toast while the user decides"
        );
        harness.confirmations.accept(false);
        assert_eq!(
            harness.fake.calls(),
            [
                "delete-branch fix/rebase-conflict false",
                "delete-branch fix/rebase-conflict true"
            ]
        );
        assert_eq!(last_toast(&harness).0, ToastMessage::BranchDeleted);
    }

    #[test]
    fn the_tracked_remote_branch_is_deleted_when_checked() {
        let harness = harness();
        set(&harness.fake.tracking);
        harness.operations.delete_branch(TRACKED_ROW);
        assert_eq!(
            harness.window.get_confirm().option,
            "origin/feature/agent-panel"
        );
        harness.confirmations.accept(true);
        assert_eq!(
            harness.fake.calls(),
            [
                "delete-branch feature/agent-panel false",
                "delete-remote origin feature/agent-panel"
            ]
        );
        let messages: Vec<_> = toasts(&harness).into_iter().map(|toast| toast.0).collect();
        assert_eq!(
            messages,
            [
                ToastMessage::BranchDeleted,
                ToastMessage::RemoteBranchDeleted
            ]
        );
    }

    #[test]
    fn the_remote_branch_is_kept_when_unchecked() {
        let harness = harness();
        set(&harness.fake.tracking);
        harness.operations.delete_branch(TRACKED_ROW);
        harness.confirmations.accept(false);
        assert_eq!(
            harness.fake.calls(),
            ["delete-branch feature/agent-panel false"]
        );
    }

    #[test]
    fn the_remote_choice_survives_the_force_confirmation() {
        let harness = harness();
        set(&harness.fake.tracking);
        set(&harness.fake.unmerged);
        harness.operations.delete_branch(TRACKED_ROW);
        harness.confirmations.accept(true);
        harness.confirmations.accept(false);
        assert_eq!(
            harness.fake.calls(),
            [
                "delete-branch feature/agent-panel false",
                "delete-branch feature/agent-panel true",
                "delete-remote origin feature/agent-panel"
            ]
        );
    }

    #[test]
    fn a_failed_remote_deletion_offers_retry() {
        let harness = harness();
        set(&harness.fake.tracking);
        harness.fake.fail("delete-remote", GitError::GitNotFound);
        harness.operations.delete_branch(TRACKED_ROW);
        harness.confirmations.accept(true);
        let (message, arg, actions) = last_toast(&harness);
        assert_eq!(message, ToastMessage::RemoteBranchDeleteFailed);
        assert_eq!(arg, "origin/feature/agent-panel");
        assert!(actions.contains(&ToastActionKind::Retry));
        pick(&harness, ToastActionKind::Retry);
        assert_eq!(
            harness.fake.calls().last().map(String::as_str),
            Some("delete-remote origin feature/agent-panel")
        );
        assert_eq!(last_toast(&harness).0, ToastMessage::RemoteBranchDeleted);
    }

    #[test]
    fn a_failed_local_deletion_is_reported_and_keeps_the_remote() {
        let harness = harness();
        set(&harness.fake.tracking);
        harness.fake.fail("delete-branch", GitError::GitNotFound);
        harness.operations.delete_branch(TRACKED_ROW);
        harness.confirmations.accept(true);
        assert_eq!(
            harness.fake.calls(),
            ["delete-branch feature/agent-panel false"]
        );
        assert_eq!(last_toast(&harness).0, ToastMessage::BranchDeleteFailed);
    }

    #[test]
    fn an_unreadable_upstream_still_offers_the_local_deletion() {
        let harness = harness();
        set(&harness.fake.tracking);
        harness.fake.fail("push-config", GitError::GitNotFound);
        harness.operations.delete_branch(TRACKED_ROW);
        assert!(harness.window.get_confirm_open());
        assert_eq!(harness.window.get_confirm().option, "");
    }

    #[test]
    fn the_checked_out_branch_folders_and_busy_states_are_not_deleted() {
        let harness = harness();
        harness.operations.delete_branch(HEAD_ROW);
        harness.operations.delete_branch(10_000);
        harness.toolbar.borrow_mut().running = Some(ToolbarAction::Fetch);
        harness.operations.delete_branch(GONE_ROW);
        assert!(!harness.window.get_confirm_open());
        harness.toolbar.borrow_mut().running = None;
        harness
            .repository
            .set_branch_layout(cherry_git_domain::BranchLayout::Folders);
        // Rows: 0 feature, 1 agent-panel, 2 fix, …
        harness.operations.delete_branch(0);
        assert!(!harness.window.get_confirm_open(), "a folder does nothing");
        assert!(harness.fake.calls().is_empty());
    }

    #[test]
    fn remote_branches_are_deleted_from_the_remotes_section_after_confirming() {
        let harness = harness();
        // Flat Remotes rows: 0 origin/develop, 1 origin/feature/agent-panel.
        harness.operations.delete_remote_row(1);
        assert!(harness.fake.calls().is_empty(), "asks first");
        let confirm = harness.window.get_confirm();
        assert_eq!(confirm.kind, crate::ui::ConfirmKind::DeleteRemoteBranch);
        assert_eq!(confirm.arg, "origin/feature/agent-panel");
        assert_eq!(confirm.option, "");
        harness.confirmations.accept(false);
        assert_eq!(
            harness.fake.calls(),
            ["delete-remote origin feature/agent-panel"]
        );
        assert_eq!(last_toast(&harness).0, ToastMessage::RemoteBranchDeleted);
    }

    #[test]
    fn cancelling_keeps_the_remote_branch() {
        let harness = harness();
        harness.operations.delete_remote_row(0);
        harness.confirmations.cancel();
        assert!(harness.fake.calls().is_empty());
    }

    #[test]
    fn remote_folders_unknown_remotes_and_busy_states_delete_nothing() {
        let harness = harness();
        harness.operations.delete_remote_row(10_000);
        harness.toolbar.borrow_mut().running = Some(ToolbarAction::Fetch);
        harness.operations.delete_remote_row(0);
        harness.toolbar.borrow_mut().running = None;
        assert!(!harness.window.get_confirm_open());
        harness
            .repository
            .set_branch_layout(cherry_git_domain::BranchLayout::Folders);
        // Row 0 is the `origin` folder.
        harness.operations.delete_remote_row(0);
        assert!(!harness.window.get_confirm_open(), "a folder does nothing");
    }

    #[test]
    fn remote_branches_of_unknown_remotes_are_not_deleted() {
        let mut unknown = fixture_snapshot();
        unknown.remotes.clear();
        let harness = harness_with(Some(unknown));
        harness.operations.delete_remote_row(0);
        assert!(!harness.window.get_confirm_open(), "no matching remote");
    }

    #[test]
    fn the_open_worktree_is_not_deleted() {
        let mut snapshot = fixture_snapshot();
        snapshot.root = snapshot.worktrees[0].path.clone();
        let harness = harness_with(Some(snapshot));
        harness.operations.remove_worktree(0);
        assert!(!harness.window.get_confirm_open());
        assert!(harness.fake.calls().is_empty());
    }

    #[test]
    fn toolbar_pop_conflicts_drop_the_latest_stash_when_finished() {
        let harness = harness();
        harness.fake.queue(Ok(IntegrationResult::Conflicts));
        let mut conflicted = fixture_snapshot();
        conflicted.operation = Some(InProgressOperation::StashApply);
        *harness.git.snapshot.lock().unwrap() = Some(conflicted);
        harness.operations.action(ToolbarAction::Pop);
        *harness.git.snapshot.lock().unwrap() = Some(fixture_snapshot());
        harness.conflicts.continue_operation();
        let calls = harness.fake.calls();
        assert_eq!(calls.last(), Some(&format!("drop {}", stash_id(0))));
    }

    #[test]
    fn nothing_runs_without_a_repository_or_while_running() {
        let window = window();
        let git = Arc::new(FixtureGit::default());
        let repository = RepositoryController::new(parts_with_services(&window, services(git)));
        let toasts = ToastController::new(&window);
        let confirmations = Confirmations::new(slint::ComponentHandle::as_weak(&window));
        let fake = FixtureOperations::new();
        let conflicts = ConflictController::new(ConflictParts {
            window: slint::ComponentHandle::as_weak(&window),
            services: conflict_services(&fake),
            repository: Rc::clone(&repository),
            toasts: Rc::clone(&toasts),
            confirmations: Rc::clone(&confirmations),
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
        });
        let toolbar = Rc::new(RefCell::new(initial_toolbar()));
        let operations = OperationController::new(OperationParts {
            window: slint::ComponentHandle::as_weak(&window),
            services: operation_services(&fake),
            repository,
            conflicts,
            confirmations,
            toasts,
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
            toolbar: Rc::clone(&toolbar),
            save_picker: Rc::new(FakeSavePicker::default()),
        });
        for action in [
            ToolbarAction::Fetch,
            ToolbarAction::CreateBranch,
            ToolbarAction::SwitchBranch,
        ] {
            operations.action(action);
        }
        assert!(fake.calls().is_empty());
        toolbar.borrow_mut().running = Some(ToolbarAction::Pull);
        operations.action(ToolbarAction::Fetch);
        assert!(fake.calls().is_empty());
    }

    #[test]
    fn detached_head_cannot_pull_push_or_rebase() {
        let mut snapshot = fixture_snapshot();
        snapshot.head = cherry_git_domain::Head::Detached("5d02e7a".into());
        let harness = harness_with(Some(snapshot));
        harness.operations.action(ToolbarAction::Pull);
        harness.operations.action(ToolbarAction::Push);
        harness.operations.action(ToolbarAction::Rebase);
        assert!(harness.fake.calls().is_empty());
        assert!(!harness.window.get_integrate_open());
        assert!(!harness.window.get_confirm_open());
    }
}
