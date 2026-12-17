//! The Changes screen: reading the uncommitted files and their diffs,
//! staging, unstaging, and discarding files or hunks, and committing.
//!
//! Thread ownership: the [`ChangesController`] and its [`ChangesState`]
//! live on the UI thread. Reads run on the repository worker; changes and
//! commits run one at a time on the operation worker (the screen is busy
//! meanwhile). AI commit messages are written on the draft worker, apart
//! from both, and can be cancelled. The changes are read whenever the screen is shown, the
//! repository is read again, or the window is activated. Results come back through futures run by the injected
//! spawner. No borrow is held across work or callbacks.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use cherry_git_application::{
    AgentError, ApplicationError, ApplyHunk, CancellationToken, ChangeFiles, ChangesProblem,
    Clipboard, CodeSurfaceEvent, CommitChanges, Committed, DraftCommitMessage, DraftError,
    DraftOutcome, DraftRequest, FileAction, GitError, LoadWorkingCopy,
};
use cherry_git_domain::{
    AiAgent, COMMIT_HISTORY_LIMIT, COMMIT_SUMMARY_SOFT_LIMIT, DiffViewPreference, Head, HunkAction,
    MAX_STYLE_SUBJECTS, TerminalAssistSettings,
};

use crate::bindings::{apply_active_view, apply_changes, apply_commit_message};
use crate::code_surface_controller::{CodeSurfaceController, ShownDiff};
use crate::conflict_controller::ConflictController;
use crate::operation_controller::Confirmations;
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::state::changes::{ChangesState, DiffRequest, HeadInfo};
use crate::toast_controller::ToastController;
use crate::ui::{CodePane, MainWindow};
use crate::view_models::{
    ChangeList, CommitBlock, CommitKind, ConfirmKind, DraftBlock, ToastActionKind, ToastIcon,
    ToastMessage, ToastViewModel, WorkspaceKind,
};

/// Pushes (`CommitKind::Push`) or syncs (`CommitKind::Sync`) the
/// checked-out branch after a commit.
pub(crate) type CommitFollowUp = Rc<dyn Fn(CommitKind)>;

/// Use cases of the Changes screen.
#[derive(Clone)]
pub struct ChangesServices {
    /// Reads the changes, diffs, and the last commit's message.
    pub load: LoadWorkingCopy,
    /// Stages, unstages, or discards whole files.
    pub files: ChangeFiles,
    /// Stages, unstages, or discards one hunk.
    pub hunk: ApplyHunk,
    /// Commits or amends.
    pub commit: CommitChanges,
    /// Receives copied paths.
    pub clipboard: Arc<dyn Clipboard>,
    /// Asks the AI agent for a commit message.
    pub draft: DraftCommitMessage,
}

/// Construction parameters for [`ChangesController`].
pub(crate) struct ChangesParts {
    pub window: slint::Weak<MainWindow>,
    pub services: ChangesServices,
    pub repository: Rc<RepositoryController>,
    pub conflicts: Rc<ConflictController>,
    pub toasts: Rc<ToastController>,
    pub confirmations: Rc<Confirmations>,
    /// Reads changes and diffs.
    pub worker: Rc<RepositoryWorker>,
    /// Runs changes and commits.
    pub operation_worker: Rc<RepositoryWorker>,
    /// Asks the AI agent for commit messages (may take minutes).
    pub draft_worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
}

/// UI-thread handle for the Changes screen; see the module documentation.
pub(crate) struct ChangesController {
    parts: ChangesParts,
    state: RefCell<ChangesState>,
    /// Repository the state describes.
    root: RefCell<Option<PathBuf>>,
    /// Pushes or syncs after a commit (set once the operations exist).
    follow_up: RefCell<Option<CommitFollowUp>>,
    /// A push or sync waiting for the repository to be read again after
    /// its commit, and the repository it is for.
    pending_follow_up: RefCell<Option<(PathBuf, CommitKind)>>,
    /// The AI agent and its settings (`None`: none chosen).
    agent: RefCell<Option<(AiAgent, TerminalAssistSettings)>>,
    /// Cancels the AI commit message being written.
    draft_cancel: RefCell<Option<CancellationToken>>,
    /// Repository and `HEAD` commit the message history was read for.
    history_for: RefCell<Option<(PathBuf, Option<String>)>>,
    /// The embedded code editor, where there is one.
    code: RefCell<Option<Rc<CodeSurfaceController>>>,
}

/// What a change does with whole files.
enum FileJob {
    Files(FileAction, Vec<String>),
    All(FileAction),
}

/// Most characters of git's message shown in a failure toast.
const MAX_DETAIL_CHARS: usize = 300;

impl ChangesController {
    pub(crate) fn new(parts: ChangesParts) -> Rc<Self> {
        Rc::new(Self {
            parts,
            state: RefCell::default(),
            root: RefCell::default(),
            follow_up: RefCell::default(),
            pending_follow_up: RefCell::default(),
            agent: RefCell::default(),
            draft_cancel: RefCell::default(),
            history_for: RefCell::default(),
            code: RefCell::default(),
        })
    }

    /// The Auto stage setting changed: when on, committing with nothing
    /// staged stages every change first.
    pub(crate) fn set_auto_stage(&self, enabled: bool) {
        self.state.borrow_mut().set_auto_stage(enabled);
        self.render();
    }

    /// How diffs are shown changed (a setting): reads the shown diff again
    /// when other lines are to be shown.
    pub(crate) fn set_diff_view(self: &Rc<Self>, diff_view: DiffViewPreference) {
        let request = self.state.borrow_mut().set_diff_view(diff_view);
        self.render();
        if let Some(request) = request {
            self.load_diff(request);
        }
    }

    /// The AI agent chosen in the settings changed (`None`: none chosen).
    pub(crate) fn set_agent(&self, agent: Option<AiAgent>, settings: TerminalAssistSettings) {
        *self.agent.borrow_mut() = agent.map(|agent| (agent, settings));
        self.state.borrow_mut().set_agent_ready(agent.is_some());
        self.render();
    }

    /// Commit & Push and Commit & Sync call `follow_up` once the commit is
    /// made and the repository was read again.
    pub(crate) fn set_follow_up(&self, follow_up: CommitFollowUp) {
        *self.follow_up.borrow_mut() = Some(follow_up);
    }

    fn is_shown(&self) -> bool {
        self.parts.repository.active_view() == WorkspaceKind::Changes
    }

    /// Shows the `view` workspace screen.
    pub(crate) fn show_view(self: &Rc<Self>, view: WorkspaceKind) {
        self.parts.repository.set_active_view(view);
        if let Some(window) = self.parts.window.upgrade() {
            apply_active_view(&window, view);
        }
        if view == WorkspaceKind::Changes {
            self.refresh();
        }
    }

    /// A repository was opened or read again: follows it, and reads the
    /// changes when the screen is shown (otherwise when it is next shown).
    pub(crate) fn repository_changed(self: &Rc<Self>) {
        let (root, head, head_commit) =
            self.parts
                .repository
                .with_snapshot(|snapshot| match snapshot {
                    Some(snapshot) => (
                        Some(snapshot.root.clone()),
                        head_info(snapshot),
                        snapshot.head_commit.clone(),
                    ),
                    None => (None, HeadInfo::default(), None),
                });
        let changed_repository = *self.root.borrow() != root;
        if changed_repository {
            self.cancel_draft_request();
            self.state.borrow_mut().reset();
            *self.root.borrow_mut() = root;
            if let Some(window) = self.parts.window.upgrade() {
                apply_commit_message(&window, "");
            }
        }
        self.state.borrow_mut().set_head(head);
        self.load_history(head_commit);
        if self.is_shown() && self.root.borrow().is_some() {
            self.refresh();
        } else {
            self.render();
        }
        self.run_pending_follow_up();
    }

    /// Reads the repository's recent commit messages (browsed with Up and
    /// Down in the message box) when the repository or its `HEAD` commit
    /// changed since they were last read.
    fn load_history(self: &Rc<Self>, head_commit: Option<String>) {
        let Some(root) = self.root() else {
            self.history_for.borrow_mut().take();
            return;
        };
        let key = Some((root.clone(), head_commit));
        if *self.history_for.borrow() == key {
            return;
        }
        *self.history_for.borrow_mut() = key;
        let load = self.parts.services.load.clone();
        let reading = root.clone();
        let result = self
            .parts
            .worker
            .run(move || load.recent_messages(&reading, COMMIT_HISTORY_LIMIT));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            match result.await {
                // Dropped when another repository was opened meanwhile.
                Some(Ok(messages)) if this.root.borrow().as_ref() == Some(&root) => {
                    this.state.borrow_mut().set_history(messages);
                }
                Some(Ok(_)) => {}
                Some(Err(error)) => tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "could not read the commit message history"
                ),
                None => tracing::warn!("reading the commit message history did not finish"),
            }
        }));
    }

    /// Up (`older`) or Down in the message box with the caret at byte
    /// offset `cursor` of `text`: shows an earlier commit message, or the
    /// user's own text again. Returns whether the message changed (the key
    /// is then used up).
    pub(crate) fn history_step(&self, older: bool, text: &str, cursor: usize) -> bool {
        if !self.state.borrow_mut().history_step(older, text, cursor) {
            return false;
        }
        self.show_message();
        true
    }

    /// Pushes or syncs after a commit, now that the repository was read
    /// again (dropped when another repository was opened meanwhile).
    fn run_pending_follow_up(&self) {
        let Some((root, kind)) = self.pending_follow_up.borrow_mut().take() else {
            return;
        };
        if self.root.borrow().as_ref() != Some(&root) {
            return;
        }
        let follow_up = self.follow_up.borrow().clone();
        if let Some(follow_up) = follow_up {
            follow_up(kind);
        }
    }

    /// Reads the changes again (and the selected file's diff).
    pub(crate) fn refresh(self: &Rc<Self>) {
        self.load_changes(false);
    }

    /// Files changed on disk (reported by the file watcher; `repository`
    /// when branches, tags, or `HEAD` changed too). Ignored while a change
    /// or commit runs: it reads everything again when it finishes.
    pub(crate) fn files_changed(self: &Rc<Self>, repository: bool) {
        if self.state.borrow().is_busy() || self.root.borrow().is_none() {
            return;
        }
        if repository {
            // Reading the repository again reads the changes too.
            self.parts.repository.reload();
        } else {
            self.load_changes(true);
        }
    }

    /// Reads the changes; with `update_counts`, also shows their counts in
    /// the history, sidebar, and status bar.
    fn load_changes(self: &Rc<Self>, update_counts: bool) {
        let Some(root) = self.root() else {
            self.render();
            return;
        };
        let generation = self.state.borrow_mut().begin_load();
        self.render();
        let load = self.parts.services.load.clone();
        let result = self.parts.worker.run(move || load.changes(&root));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let changes = match result.await {
                Some(Ok(changes)) => Some(changes),
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not read the changes"
                    );
                    None
                }
                None => None,
            };
            if update_counts && let Some(changes) = &changes {
                this.parts.repository.update_working_tree(changes.status());
            }
            let request = this.state.borrow_mut().finish_load(generation, changes);
            this.render();
            if let Some(request) = request {
                this.load_diff(request);
            }
        }));
    }

    /// Reads the changes again when the screen is shown (e.g. the window
    /// was activated: files may have changed in other programs). Hidden,
    /// they are read when the screen is next shown.
    pub(crate) fn refresh_if_shown(self: &Rc<Self>) {
        if self.is_shown() {
            self.refresh();
        }
    }

    fn root(&self) -> Option<PathBuf> {
        self.root.borrow().clone()
    }

    fn load_diff(self: &Rc<Self>, request: DiffRequest) {
        let Some(root) = self.root() else { return };
        let load = self.parts.services.load.clone();
        let DiffRequest {
            generation,
            side,
            path,
            context,
        } = request;
        let result = self
            .parts
            .worker
            .run(move || load.diff(&root, side, &path, context));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let diff = match result.await {
                Some(Ok(diff)) => Some(diff),
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not read a diff"
                    );
                    None
                }
                None => None,
            };
            this.state.borrow_mut().finish_diff(generation, diff);
            this.render();
        }));
    }

    fn render(&self) {
        let view = self.state.borrow().view();
        if let Some(window) = self.parts.window.upgrade() {
            apply_changes(&window, &view);
        }
        let code = self.code.borrow().clone();
        if let Some(code) = code {
            let diff = match self.root() {
                Some(root) => self.state.borrow().shown_diff(&root),
                None => ShownDiff::Nothing,
            };
            code.show_diff(CodePane::Changes, diff);
        }
    }

    /// Shows diffs in the embedded code editor, where there is one.
    pub(crate) fn set_code(self: &Rc<Self>, code: Rc<CodeSurfaceController>) {
        let weak = Rc::downgrade(self);
        code.listen(
            CodePane::Changes,
            Rc::new(move |event| {
                if let (CodeSurfaceEvent::Hunk { index, action, .. }, Some(this)) =
                    (event, weak.upgrade())
                {
                    this.hunk_action(*index, *action);
                }
            }),
        );
        *self.code.borrow_mut() = Some(code);
    }

    /// The user picked row `index` of `list`.
    pub(crate) fn select(self: &Rc<Self>, list: ChangeList, index: usize) {
        let request = self.state.borrow_mut().select(list, index);
        self.render();
        if let Some(request) = request {
            self.load_diff(request);
        }
    }

    /// Keyboard: moves the selection by `delta` rows.
    pub(crate) fn move_selection(self: &Rc<Self>, delta: isize) {
        let request = self.state.borrow_mut().move_selection(delta);
        self.render();
        if let Some(request) = request {
            self.load_diff(request);
        }
    }

    /// Stages (unstaged list) or unstages (staged list) row `index`.
    pub(crate) fn toggle_row(self: &Rc<Self>, list: ChangeList, index: usize) {
        let action = match list {
            ChangeList::Unstaged => FileAction::Stage,
            ChangeList::Staged => FileAction::Unstage,
            ChangeList::Conflicts => return,
        };
        let Some(path) = self
            .state
            .borrow()
            .entry(list, index)
            .map(|entry| entry.path.clone())
        else {
            return;
        };
        self.change_files(FileJob::Files(action, vec![path]));
    }

    /// Keyboard: stages or unstages the selected row.
    pub(crate) fn toggle_selected(self: &Rc<Self>) {
        let selected = self.selected_index();
        if let Some((list, index)) = selected {
            self.toggle_row(list, index);
        }
    }

    fn selected_index(&self) -> Option<(ChangeList, usize)> {
        let state = self.state.borrow();
        let (list, entry) = state.selected()?;
        let index = state
            .rows(list)
            .iter()
            .position(|row| row.path == entry.path)?;
        Some((list, index))
    }

    /// Stages every unstaged file, or unstages every staged one.
    pub(crate) fn toggle_all(self: &Rc<Self>, list: ChangeList) {
        let action = match list {
            ChangeList::Unstaged => FileAction::Stage,
            ChangeList::Staged => FileAction::Unstage,
            ChangeList::Conflicts => return,
        };
        self.change_files(FileJob::All(action));
    }

    /// Asks, then discards the unstaged changes of unstaged row `index`.
    pub(crate) fn discard_row(self: &Rc<Self>, index: usize) {
        let Some((path, name)) = self
            .state
            .borrow()
            .entry(ChangeList::Unstaged, index)
            .map(|entry| (entry.path.clone(), file_name(&entry.path)))
        else {
            return;
        };
        let this = Rc::clone(self);
        self.parts.confirmations.ask(
            ConfirmKind::DiscardFile { name },
            Box::new(move || {
                this.change_files(FileJob::Files(FileAction::Discard, vec![path]));
            }),
        );
    }

    /// Asks, then discards the uncommitted changes of the file at
    /// repository path `path` (the file tree's "Discard changes…"): its
    /// unstaged changes, or deletes it when it is untracked.
    pub(crate) fn discard_path(self: &Rc<Self>, path: &str) {
        let path = path.to_owned();
        let name = file_name(&path);
        let this = Rc::clone(self);
        self.parts.confirmations.ask(
            ConfirmKind::DiscardFile { name },
            Box::new(move || {
                this.change_files(FileJob::Files(FileAction::Discard, vec![path]));
            }),
        );
    }

    /// Keyboard: discards the selected row when it is unstaged.
    pub(crate) fn discard_selected(self: &Rc<Self>) {
        if let Some((ChangeList::Unstaged, index)) = self.selected_index() {
            self.discard_row(index);
        }
    }

    /// Asks, then discards every unstaged change.
    pub(crate) fn discard_all(self: &Rc<Self>) {
        let count = self.state.borrow().rows(ChangeList::Unstaged).len();
        if count == 0 {
            return;
        }
        let this = Rc::clone(self);
        self.parts.confirmations.ask(
            ConfirmKind::DiscardAll { count },
            Box::new(move || this.change_files(FileJob::All(FileAction::Discard))),
        );
    }

    /// A hunk button: stages or unstages hunk `index` of the shown diff, or
    /// discards it after asking.
    pub(crate) fn hunk_action(self: &Rc<Self>, index: usize, action: HunkAction) {
        let Some((path, hunk)) = self.state.borrow().hunk(index, action) else {
            return;
        };
        let run = {
            let this = Rc::clone(self);
            move || {
                let command = this.parts.services.hunk.clone();
                let failure = if action == HunkAction::Discard {
                    ToastMessage::DiscardFailed
                } else {
                    ToastMessage::StageFailed
                };
                this.write(
                    move |root| command.execute(root, &path, action, &hunk),
                    move |this, result: Result<(), ApplicationError>| {
                        if let Err(error) = result {
                            this.report_failure(&error, failure);
                        }
                    },
                );
            }
        };
        if action == HunkAction::Discard {
            let name = self
                .state
                .borrow()
                .selected()
                .map(|(_, entry)| file_name(&entry.path))
                .unwrap_or_default();
            self.parts
                .confirmations
                .ask(ConfirmKind::DiscardHunk { name }, Box::new(run));
        } else {
            run();
        }
    }

    fn change_files(self: &Rc<Self>, job: FileJob) {
        let command = self.parts.services.files.clone();
        let failure = match &job {
            FileJob::Files(FileAction::Discard, _) | FileJob::All(FileAction::Discard) => {
                ToastMessage::DiscardFailed
            }
            _ => ToastMessage::StageFailed,
        };
        self.write(
            move |root| match &job {
                FileJob::Files(action, paths) => command.execute(root, *action, paths),
                FileJob::All(action) => command.execute_all(root, *action),
            },
            move |this, result| {
                if let Err(error) = result {
                    this.report_failure(&error, failure);
                }
            },
        );
    }

    /// The user edited the commit message.
    pub(crate) fn message_edited(&self, text: &str) {
        self.state.borrow_mut().set_message(text);
        self.render();
    }

    fn show_message(&self) {
        let message = self.state.borrow().message().to_owned();
        if let Some(window) = self.parts.window.upgrade() {
            apply_commit_message(&window, &message);
        }
        self.render();
    }

    /// Runs `kind` from the Commit button or its menu: commits the staged
    /// changes (then pushes or syncs), or amends the last commit.
    pub(crate) fn commit(self: &Rc<Self>, kind: CommitKind) {
        // A message still being written would replace the committed one.
        if self.state.borrow().is_drafting()
            && self.state.borrow().commit_block() == CommitBlock::None
        {
            self.stop_draft();
        }
        if kind == CommitKind::Amend {
            self.amend();
            return;
        }
        let (message, auto_stage) = {
            let state = self.state.borrow();
            let blocked = state.commit_block() != CommitBlock::None
                || (kind != CommitKind::Commit && !state.can_push());
            if blocked {
                return;
            }
            (state.message().to_owned(), state.auto_stage())
        };
        let command = self.parts.services.commit.clone();
        let follow_up = (kind != CommitKind::Commit).then_some(kind);
        self.run_commit(
            move |root| {
                if auto_stage {
                    command.execute_auto_staging(root, &message)
                } else {
                    command.execute(root, &message, false)
                }
            },
            follow_up,
        );
    }

    /// Amends the last commit, asking first when it was already pushed.
    fn amend(self: &Rc<Self>) {
        let (allowed, pushed) = {
            let state = self.state.borrow();
            (state.can_amend(), state.head_pushed())
        };
        if !allowed {
            return;
        }
        if pushed {
            let this = Rc::clone(self);
            self.parts
                .confirmations
                .ask(ConfirmKind::AmendPushed, Box::new(move || this.amend_now()));
        } else {
            self.amend_now();
        }
    }

    /// Amends with the written message, or keeps the last commit's message
    /// when none is written.
    fn amend_now(self: &Rc<Self>) {
        let message = self.state.borrow().message().to_owned();
        let command = self.parts.services.commit.clone();
        let load = self.parts.services.load.clone();
        self.run_commit(
            move |root| {
                let message = if message.trim().is_empty() {
                    load.head_message(root)?.unwrap_or_default()
                } else {
                    message
                };
                command.execute(root, &message, true)
            },
            None,
        );
    }

    /// Runs the commit `job`; on success clears the message, reports it,
    /// and queues `follow_up` (push or sync) for after the repository is
    /// read again.
    fn run_commit(
        self: &Rc<Self>,
        job: impl FnOnce(&Path) -> Result<Committed, ApplicationError> + Send + 'static,
        follow_up: Option<CommitKind>,
    ) {
        let root = self.root();
        self.write(
            job,
            move |this, result: Result<Committed, ApplicationError>| match result {
                Ok(committed) => {
                    this.state.borrow_mut().committed();
                    this.show_message();
                    let message = if committed.amended {
                        ToastMessage::Amended
                    } else {
                        ToastMessage::Committed
                    };
                    this.parts.toasts.show(
                        ToastViewModel::new(message, committed.short_id, ToastIcon::Success)
                            .dismissable(),
                        None,
                    );
                    if let (Some(root), Some(kind)) = (root, follow_up) {
                        *this.pending_follow_up.borrow_mut() = Some((root, kind));
                    }
                }
                Err(error) => this.report_failure(&error, ToastMessage::CommitFailed),
            },
        );
    }

    /// Copies the path of row `index` of `list`.
    /// The repository path of row `index` in `list`.
    pub(crate) fn row_path(&self, list: ChangeList, index: usize) -> Option<String> {
        self.state
            .borrow()
            .entry(list, index)
            .map(|entry| entry.path.clone())
    }

    pub(crate) fn copy_path(&self, list: ChangeList, index: usize) {
        let Some(path) = self
            .state
            .borrow()
            .entry(list, index)
            .map(|entry| entry.path.clone())
        else {
            return;
        };
        let clipboard = Arc::clone(&self.parts.services.clipboard);
        let written = self.parts.worker.run(move || clipboard.write_text(&path));
        (self.parts.spawn)(Box::pin(async move {
            match written.await {
                Some(Ok(())) => {}
                Some(Err(error)) => tracing::warn!(%error, "could not copy the path"),
                None => tracing::warn!("copying the path did not finish"),
            }
        }));
    }

    /// The AI button was clicked: asks the agent for a commit message for
    /// the staged changes (or every change when nothing is staged), or,
    /// while one is being written, stops the agent and leaves the message
    /// as it was.
    pub(crate) fn draft_message(self: &Rc<Self>) {
        if self.state.borrow().is_drafting() {
            self.stop_draft();
            return;
        }
        if self.state.borrow().draft_block() != DraftBlock::None {
            return;
        }
        let Some(root) = self.root() else { return };
        let Some((agent, settings)) = *self.agent.borrow() else {
            return;
        };
        let recent_subjects = self.parts.repository.with_snapshot(|snapshot| {
            snapshot
                .map(|snapshot| {
                    snapshot
                        .commits
                        .iter()
                        .take(MAX_STYLE_SUBJECTS)
                        .map(|commit| commit.subject.clone())
                        .collect()
                })
                .unwrap_or_default()
        });
        let request = DraftRequest {
            agent,
            repository_root: root.clone(),
            recent_subjects,
            summary_limit: COMMIT_SUMMARY_SOFT_LIMIT,
            redact_secrets: settings.redact_secrets,
        };
        let cancel = CancellationToken::new();
        *self.draft_cancel.borrow_mut() = Some(cancel.clone());
        let generation = self.state.borrow_mut().begin_draft();
        self.render();
        let draft = self.parts.services.draft.clone();
        let result = self
            .parts
            .draft_worker
            .run(move || draft.execute(&request, &cancel));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let result = result.await;
            if !this.state.borrow_mut().finish_draft(generation) {
                return;
            }
            this.draft_cancel.borrow_mut().take();
            this.render();
            match result {
                Some(result) => this.finish_draft(&root, result),
                None => tracing::warn!("the AI commit message request did not finish"),
            }
        }));
    }

    /// Stops the agent writing a commit message; its answer is dropped and
    /// the message is left as it was.
    fn stop_draft(&self) {
        self.cancel_draft_request();
        self.state.borrow_mut().cancel_draft();
        self.render();
    }

    /// Stops the AI commit message being written (the window is closing).
    pub(crate) fn finish(&self) {
        self.cancel_draft_request();
    }

    fn cancel_draft_request(&self) {
        if let Some(cancel) = self.draft_cancel.borrow_mut().take() {
            cancel.cancel();
        }
    }

    /// Shows the agent's message, or why there is none.
    fn finish_draft(self: &Rc<Self>, root: &Path, result: Result<DraftOutcome, DraftError>) {
        if self.root.borrow().as_deref() != Some(root) {
            return;
        }
        let toast = match result {
            Ok(DraftOutcome::Drafted { message, .. }) => {
                self.show_draft(message);
                return;
            }
            Ok(DraftOutcome::NothingToDescribe) => {
                ToastViewModel::new(ToastMessage::DraftNothing, "", ToastIcon::Info).dismissable()
            }
            Ok(DraftOutcome::NoAnswer) => {
                ToastViewModel::new(ToastMessage::DraftNoAnswer, "", ToastIcon::Warning)
                    .with_actions(vec![ToastActionKind::Retry, ToastActionKind::Dismiss])
            }
            Err(DraftError::Agent(AgentError::Cancelled)) => return,
            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "the AI agent could not write a commit message"
                );
                draft_failure_toast(&error)
            }
        };
        let retry = toast.actions.contains(&ToastActionKind::Retry);
        let weak = Rc::downgrade(self);
        let handler = retry.then(|| -> crate::toast_controller::ToastActionHandler {
            Box::new(move |action| {
                if action == ToastActionKind::Retry
                    && let Some(this) = weak.upgrade()
                {
                    this.draft_message();
                }
            })
        });
        self.parts.toasts.show(toast, handler);
    }

    /// Puts `message` in the commit box. A message the user had written is
    /// replaced, and a toast offers to put it back.
    fn show_draft(self: &Rc<Self>, message: String) {
        let previous = self.state.borrow().message().to_owned();
        self.state.borrow_mut().set_message(&message);
        self.show_message();
        if previous.trim().is_empty() || previous == message {
            return;
        }
        let weak = Rc::downgrade(self);
        let root = self.root();
        self.parts.toasts.show(
            ToastViewModel::new(ToastMessage::DraftReplaced, "", ToastIcon::Info)
                .with_actions(vec![ToastActionKind::Undo, ToastActionKind::Dismiss]),
            Some(Box::new(move |action| {
                let Some(this) = weak.upgrade() else { return };
                // Only while the agent's message is still there, unedited.
                let unchanged = this.state.borrow().message() == message;
                if action == ToastActionKind::Undo && unchanged && this.root() == root {
                    this.state.borrow_mut().set_message(&previous);
                    this.show_message();
                }
            })),
        );
    }

    /// Opens the conflict resolver.
    pub(crate) fn resolve_conflicts(&self) {
        self.parts.conflicts.open();
    }

    /// Runs `job` on the operation worker while the screen is busy, then
    /// `finish` with its result, and reads the repository again.
    fn write<T: Send + 'static>(
        self: &Rc<Self>,
        job: impl FnOnce(&Path) -> Result<T, ApplicationError> + Send + 'static,
        finish: impl FnOnce(&Rc<Self>, Result<T, ApplicationError>) + 'static,
    ) {
        let Some(root) = self.root() else { return };
        if self.state.borrow().is_busy() {
            return;
        }
        self.state.borrow_mut().set_busy(true);
        self.render();
        let result = self.parts.operation_worker.run(move || job(&root));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let result = result.await;
            this.state.borrow_mut().set_busy(false);
            match result {
                Some(result) => finish(&this, result),
                None => tracing::warn!("a change to the working tree did not finish"),
            }
            this.refresh();
            // The history row, status bar, and sidebar counts follow.
            this.parts.repository.reload();
        }));
    }

    fn report_failure(&self, error: &ApplicationError, message: ToastMessage) {
        tracing::warn!(
            error = error as &dyn std::error::Error,
            ?message,
            "change to the working tree failed"
        );
        let toast = match error {
            ApplicationError::Repository(GitError::HunkChanged) => {
                ToastViewModel::new(ToastMessage::HunkChanged, "", ToastIcon::Info).dismissable()
            }
            ApplicationError::ChangesRejected(ChangesProblem::Conflicted(path)) => {
                ToastViewModel::new(
                    ToastMessage::ConflictsFound,
                    file_name(path),
                    ToastIcon::Warning,
                )
            }
            _ => ToastViewModel::new(message, failure_detail(error), ToastIcon::Error),
        };
        self.parts.toasts.show(toast, None);
    }
}

/// The toast for an AI commit message that could not be written.
fn draft_failure_toast(error: &DraftError) -> ToastViewModel {
    let retry = vec![ToastActionKind::Retry, ToastActionKind::Dismiss];
    match error {
        DraftError::Agent(AgentError::NotInstalled) => {
            ToastViewModel::new(ToastMessage::DraftNotInstalled, "", ToastIcon::Error)
        }
        DraftError::Agent(AgentError::TimedOut) => {
            ToastViewModel::new(ToastMessage::DraftTimedOut, "", ToastIcon::Warning)
                .with_actions(retry)
        }
        DraftError::Agent(AgentError::Failed(detail)) => {
            ToastViewModel::new(ToastMessage::DraftFailed, shorten(detail), ToastIcon::Error)
                .with_actions(retry)
        }
        DraftError::Agent(AgentError::Io(_) | AgentError::Cancelled) => {
            ToastViewModel::new(ToastMessage::DraftFailed, "", ToastIcon::Error).with_actions(retry)
        }
        DraftError::Repository(error) => ToastViewModel::new(
            ToastMessage::DraftFailed,
            failure_detail(error),
            ToastIcon::Error,
        )
        .with_actions(retry),
    }
}

/// `text` cut to [`MAX_DETAIL_CHARS`] characters.
fn shorten(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() > MAX_DETAIL_CHARS {
        let mut short: String = text.chars().take(MAX_DETAIL_CHARS).collect();
        short.push('…');
        short
    } else {
        text.to_owned()
    }
}

/// What the commit box needs from `snapshot`.
fn head_info(snapshot: &cherry_git_domain::RepositorySnapshot) -> HeadInfo {
    let has_commit = snapshot.head_commit.is_some();
    HeadInfo {
        branch: match &snapshot.head {
            Head::Branch(name) | Head::Unborn(name) => Some(name.clone()),
            Head::Detached(_) => None,
        },
        has_commit,
        pushed: has_commit && snapshot.upstream.is_some_and(|counts| counts.ahead == 0),
    }
}

/// The last part of a repository path.
fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_owned()
}

/// What git (or a hook) said about a failure, shortened for a toast; empty
/// when there is nothing useful to show.
pub(crate) fn failure_detail(error: &ApplicationError) -> String {
    let Some(GitError::CommandFailed { message, .. }) = error.git_error() else {
        return String::new();
    };
    let lines: Vec<&str> = message
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .take(3)
        .collect();
    shorten(&lines.join(" "))
}

#[cfg(test)]
mod tests;
