//! Opens repositories and loads what the window shows about them.
//!
//! Thread ownership: the [`RepositoryController`] and its
//! [`RepositoryState`] live on the UI thread and are only touched by Slint
//! callbacks and by futures run with the injected local spawner
//! (`slint::spawn_local` in the application). Git and file work runs on the
//! [`RepositoryWorker`] thread; its results come back as futures, so no
//! lock is held across work or UI updates. Authors' photos are loaded by
//! the [`AvatarLoader`] and shown as they arrive.

use std::cell::RefCell;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use cherry_git_application::{
    ApplicationError, Clipboard, FolderPicker, InitializeRepository, LoadChangeDetails,
    LoadEditorRules, LoadFileDiff, LoadRecentBranches, OpenRepository, OpenedRepository,
    PrepareBranchSwitch, SwitchBranch,
};
use cherry_git_domain::RepositorySnapshot;

use crate::avatar_loader::{AvatarLoader, history_requests};
use crate::bindings::{
    StaleViews, apply_author_photo, apply_repository_views, apply_status_bar, apply_toolbar,
    reveal_commit,
};
use crate::code_surface_controller::ShownDiff;
use crate::presenters::show_repository;
use crate::repository_worker::RepositoryWorker;
use crate::state::repository::{
    DetailsRequest, DiffRequest, RefSelection, RepositoryState, RepositoryViews,
};
use crate::ui::MainWindow;
use crate::view_models::{
    CommitDetailViewModel, GraphCell, HistoryFilter, HistoryViewModel, SidebarSectionKind,
    TitleBarViewModel, ToolbarViewModel,
};

/// Runs a future on the UI thread.
pub(crate) type LocalSpawner = Rc<dyn Fn(Pin<Box<dyn Future<Output = ()>>>)>;

/// Current time (injected so tests are deterministic).
pub(crate) type Clock = Rc<dyn Fn() -> SystemTime>;

/// Application use cases for repositories. They block on git and file I/O,
/// so they only run on the repository worker thread.
#[derive(Clone)]
pub struct RepositoryServices {
    /// Opens a repository and records it as recently used.
    pub open_repository: OpenRepository,
    /// Creates a repository in a folder, then opens it.
    pub initialize_repository: InitializeRepository,
    /// Reads the branch of each recent repository.
    pub load_recent_branches: LoadRecentBranches,
    /// Reads the summary and changed files of a commit or the working tree.
    pub load_change_details: LoadChangeDetails,
    /// Reads the diff of one changed file.
    pub load_file_diff: LoadFileDiff,
    /// Checks uncommitted changes before switching branches.
    pub prepare_branch_switch: PrepareBranchSwitch,
    /// Switches branches.
    pub switch_branch: SwitchBranch,
    /// Receives copied commit ids.
    pub clipboard: Arc<dyn Clipboard>,
    /// Reads the `.editorconfig` rules the diff view honors.
    pub load_editor_rules: LoadEditorRules,
}

/// UI-thread handle for repository workflows; see the module documentation.
pub(crate) struct RepositoryController {
    window: slint::Weak<MainWindow>,
    services: RepositoryServices,
    worker: Rc<RepositoryWorker>,
    folder_picker: Rc<dyn FolderPicker>,
    spawn: LocalSpawner,
    clock: Clock,
    state: RefCell<RepositoryState>,
    /// Newest details or diff request; queued older ones are skipped.
    latest_details: Arc<AtomicU64>,
    /// Shared with the toolbar callbacks (panel toggles).
    toolbar: Rc<RefCell<ToolbarViewModel>>,
    /// Shared with the title bar callbacks (theme, layout).
    title_bar: Rc<RefCell<TitleBarViewModel>>,
    /// Loads and keeps authors' photos.
    avatars: Rc<AvatarLoader>,
    /// Authors of the shown history rows, in order (for photo updates).
    row_emails: RefCell<Vec<String>>,
    /// Graph of the shown history rows, in order (for the idle train).
    history_graph: RefCell<Rc<Vec<GraphCell>>>,
    /// What the window shows; renders skip the long lists it has already.
    applied: RefCell<Option<AppliedViews>>,
    /// Author of the shown commit details.
    detail_email: RefCell<String>,
    /// Told the open repository's root (or `None`) on every render.
    repository_listener: RefCell<Option<RepositoryListener>>,
    render_listeners: RefCell<Vec<RenderListener>>,
    /// Called after each repository (re)load finishes.
    opened_listeners: RefCell<Vec<RenderListener>>,
    /// Picks a row of the sidebar's Bookmarks section (set by the
    /// operation controller, which owns bookmarks).
    bookmark_picker: RefCell<Option<BookmarkPicker>>,
    /// Asked before another repository opens (see [`LeaveGuard`]).
    leave_guard: RefCell<Option<LeaveGuard>>,
}

/// The long lists the window was given last. Holding on to them also makes
/// the state replace, not change, them: their addresses tell old from new.
struct AppliedViews {
    history: Rc<HistoryViewModel>,
    commit_detail: Rc<CommitDetailViewModel>,
    /// [`AvatarLoader::revision`] of the photos shown in them.
    photos: u64,
}

/// Asked before the open repository is left for another one: runs the
/// continuation to go ahead (at once, or after asking the user), or drops
/// it to stay.
pub(crate) type LeaveGuard = Rc<dyn Fn(Box<dyn FnOnce()>)>;

/// Receives the open repository's root, or `None` when none is open.
pub(crate) type RepositoryListener = Box<dyn Fn(Option<&std::path::Path>)>;

/// Picks row `index` of the sidebar's Bookmarks section.
pub(crate) type BookmarkPicker = Rc<dyn Fn(usize)>;

/// Called after each render, with no state borrowed (it may read the
/// snapshot with [`RepositoryController::with_snapshot`]).
pub(crate) type RenderListener = Box<dyn Fn()>;

/// Construction parameters for [`RepositoryController`].
pub(crate) struct ControllerParts {
    pub window: slint::Weak<MainWindow>,
    pub services: RepositoryServices,
    pub worker: Rc<RepositoryWorker>,
    pub folder_picker: Rc<dyn FolderPicker>,
    pub spawn: LocalSpawner,
    pub clock: Clock,
    pub state: RepositoryState,
    pub toolbar: Rc<RefCell<ToolbarViewModel>>,
    pub title_bar: Rc<RefCell<TitleBarViewModel>>,
    pub avatars: Rc<AvatarLoader>,
}

impl RepositoryController {
    pub(crate) fn new(parts: ControllerParts) -> Rc<Self> {
        let controller = Rc::new(Self {
            window: parts.window,
            services: parts.services,
            worker: parts.worker,
            folder_picker: parts.folder_picker,
            spawn: parts.spawn,
            clock: parts.clock,
            state: RefCell::new(parts.state),
            latest_details: Arc::new(AtomicU64::new(0)),
            toolbar: parts.toolbar,
            title_bar: parts.title_bar,
            avatars: parts.avatars,
            row_emails: RefCell::default(),
            history_graph: RefCell::default(),
            applied: RefCell::default(),
            detail_email: RefCell::default(),
            repository_listener: RefCell::default(),
            render_listeners: RefCell::default(),
            opened_listeners: RefCell::default(),
            bookmark_picker: RefCell::default(),
            leave_guard: RefCell::default(),
        });
        let weak = Rc::downgrade(&controller);
        controller
            .avatars
            .set_listener(Box::new(move |email, photo| {
                if let Some(controller) = weak.upgrade() {
                    controller.show_photo(email, photo);
                }
            }));
        controller
    }

    /// Shows the initial state, reads the recent repositories' branches,
    /// and, when `open_latest` is set, reopens the most recent repository.
    pub(crate) fn start(self: &Rc<Self>, open_latest: bool) {
        self.render();
        let latest = self
            .state
            .borrow()
            .recent()
            .most_recent()
            .map(std::path::Path::to_owned);
        match latest.filter(|_| open_latest) {
            Some(path) => self.open(path),
            None => self.refresh_recent_branches(),
        }
    }

    /// Opens the repository containing `path` in the background.
    pub(crate) fn open(self: &Rc<Self>, path: PathBuf) {
        let open = self.services.open_repository.clone();
        self.load(path, move |path| open.execute(path));
    }

    /// Sets what is asked before the open repository is left for another.
    pub(crate) fn set_leave_guard(&self, guard: LeaveGuard) {
        *self.leave_guard.borrow_mut() = Some(guard);
    }

    /// Shows the repository `job` opens at `path`, running it on the
    /// worker; the window shows `path` as opening meanwhile. Leaving the
    /// open repository for another asks the leave guard first.
    fn load<F>(self: &Rc<Self>, path: PathBuf, job: F)
    where
        F: FnOnce(&std::path::Path) -> Result<OpenedRepository, ApplicationError> + Send + 'static,
    {
        let leaving = self
            .repository_root()
            .is_some_and(|root| !path.starts_with(&root));
        let guard = self.leave_guard.borrow().clone();
        match guard.filter(|_| leaving) {
            Some(guard) => {
                let this = Rc::clone(self);
                guard(Box::new(move || this.load_now(path, job)));
            }
            None => self.load_now(path, job),
        }
    }

    fn load_now<F>(self: &Rc<Self>, path: PathBuf, job: F)
    where
        F: FnOnce(&std::path::Path) -> Result<OpenedRepository, ApplicationError> + Send + 'static,
    {
        let generation = self.state.borrow_mut().begin_open(path.clone());
        // The new repository's authors go first.
        self.avatars.cancel_pending();
        self.render();
        let result = self.worker.run(move || job(&path));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else { return };
            let request = this.state.borrow_mut().finish_open(generation, result);
            this.render();
            // The selected row (the checked-out commit, or the uncommitted
            // changes) may be scrolled out of view, e.g. after switching
            // branches.
            this.reveal_selection();
            this.request_avatars();
            if let Some(request) = request {
                this.load_details(request);
            }
            this.refresh_recent_branches();
            for listener in this.opened_listeners.borrow().iter() {
                listener();
            }
        }));
    }

    /// Opens the recent repository at `index` in the menu.
    pub(crate) fn open_recent(self: &Rc<Self>, index: usize) {
        let path = self
            .state
            .borrow()
            .recent()
            .get(index)
            .map(std::path::Path::to_owned);
        if let Some(path) = path {
            self.leave_welcome();
            self.open(path);
        }
    }

    /// When the Welcome screen was picked in the View menu, returns to the
    /// history, so a repository the user opens shows instead of it.
    /// Through the sidebar's path, so every screen follows.
    fn leave_welcome(&self) {
        if self.active_view() != crate::view_models::WorkspaceKind::Welcome {
            return;
        }
        if let Some(window) = self.window.upgrade() {
            slint::ComponentHandle::global::<crate::ui::ChangesBridge>(&window)
                .invoke_view_selected(crate::ui::ActiveView::History);
        }
    }

    /// Shows the folder chooser, starting next to the open repository, and
    /// opens the chosen folder. Cancelling does nothing.
    pub(crate) fn choose_folder(self: &Rc<Self>) {
        let start = self
            .state
            .borrow()
            .snapshot()
            .and_then(|snapshot| snapshot.root.parent().map(std::path::Path::to_owned));
        let picked = self.folder_picker.pick_folder(start.as_deref());
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            if let Some(path) = picked.await {
                this.open_chosen(path);
            }
        }));
    }

    /// Shows the folder chooser, starting next to the open repository,
    /// creates a new repository in the chosen folder, and opens it.
    /// Cancelling does nothing.
    pub(crate) fn choose_folder_to_initialize(self: &Rc<Self>) {
        let picked = self
            .folder_picker
            .pick_folder(self.clone_parent_hint().as_deref());
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            if let Some(path) = picked.await {
                this.leave_welcome();
                let initialize = this.services.initialize_repository.clone();
                this.load(path, move |path| initialize.execute(path));
            }
        }));
    }

    /// Opens the repository at `path` the user just chose (or cloned),
    /// leaving the Welcome screen if it was picked in the View menu.
    pub(crate) fn open_chosen(self: &Rc<Self>, path: PathBuf) {
        self.leave_welcome();
        self.open(path);
    }

    /// Where a new clone goes by default: next to the open repository, or
    /// else next to the most recently used one.
    pub(crate) fn clone_parent_hint(&self) -> Option<PathBuf> {
        let state = self.state.borrow();
        let root = state
            .snapshot()
            .map(|snapshot| snapshot.root.as_path())
            .or_else(|| state.recent().most_recent())?;
        root.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(std::path::Path::to_owned)
    }

    /// Selects history row `index` and loads its details.
    pub(crate) fn select_row(self: &Rc<Self>, index: usize) {
        let request = self.state.borrow_mut().select_row(index);
        self.render();
        if let Some(request) = request {
            self.load_details(request);
        }
    }

    /// Moves the history selection `delta` rows (negative is up; arrow
    /// keys), scrolls it into view, and loads its details. Nothing happens
    /// at either end of the list.
    pub(crate) fn step_selection(self: &Rc<Self>, delta: isize) {
        let Some(index) = self.state.borrow().row_after_step(delta) else {
            return;
        };
        self.select_row(index);
        self.reveal_selection();
    }

    /// Copies the abbreviated id of the selected history commit (⌘C /
    /// Ctrl+C), like [`Self::copy_commit_id`].
    pub(crate) fn copy_selected_commit_id(&self) {
        let selected = self.state.borrow().selected_row();
        if let Some(index) = selected {
            self.copy_commit_id(index);
        }
    }

    /// Turns history filter `filter` on (replacing any other), or off when
    /// it is on, listing every commit again. The selection stays when it is
    /// still listed (and is scrolled into view); otherwise the first listed
    /// row is selected and its details load.
    pub(crate) fn toggle_history_filter(self: &Rc<Self>, filter: HistoryFilter) {
        let filter = if self.state.borrow().history_filter() == filter {
            HistoryFilter::All
        } else {
            filter
        };
        let request = self.state.borrow_mut().set_history_filter(filter);
        self.render();
        self.reveal_selection();
        if let Some(request) = request {
            self.load_details(request);
        }
    }

    /// Hides the commit details in the inspector; the selection stays.
    pub(crate) fn close_details(&self) {
        self.state.borrow_mut().close_details();
        self.render();
    }

    /// Copies the abbreviated id of the commit in history row `index` (as
    /// shown in the table) to the clipboard, in the background. The working-tree row and out-of-range
    /// rows have no id and copy nothing.
    pub(crate) fn copy_commit_id(&self, index: usize) {
        let Some(id) = self
            .state
            .borrow()
            .short_commit_id(index)
            .map(str::to_owned)
        else {
            return;
        };
        let clipboard = Arc::clone(&self.services.clipboard);
        let written = self.worker.run(move || clipboard.write_text(&id));
        (self.spawn)(Box::pin(async move {
            match written.await {
                Some(Ok(())) => {}
                Some(Err(error)) => tracing::warn!(%error, "could not copy the commit id"),
                None => tracing::warn!("copying the commit id did not finish"),
            }
        }));
    }

    /// Copies the full id of the commit in history row `index` to the
    /// clipboard, in the background, like [`Self::copy_commit_id`].
    pub(crate) fn copy_full_commit_id(&self, index: usize) {
        let Some((id, _)) = self.commit_ids(index) else {
            return;
        };
        self.copy_text(id, "commit id");
    }

    /// Copies the web address of the commit in history row `index` (on the
    /// site of the main remote) to the clipboard, in the background, like
    /// [`Self::copy_commit_id`]. Nothing is copied for the working-tree row
    /// or when the remote has no commit pages.
    pub(crate) fn copy_commit_link(&self, index: usize) {
        let Some(link) = self.state.borrow().commit_link(index) else {
            return;
        };
        self.copy_text(link, "commit link");
    }

    /// Writes `text` to the clipboard on the worker; failures are logged
    /// as failing to copy `what`.
    fn copy_text(&self, text: String, what: &'static str) {
        let clipboard = Arc::clone(&self.services.clipboard);
        let written = self.worker.run(move || clipboard.write_text(&text));
        (self.spawn)(Box::pin(async move {
            match written.await {
                Some(Ok(())) => {}
                Some(Err(error)) => tracing::warn!(%error, what, "could not copy"),
                None => tracing::warn!(what, "copying did not finish"),
            }
        }));
    }

    /// Shows the working directory compared with the commit in history row
    /// `index` in the inspector (nothing for the working-tree row).
    pub(crate) fn compare_with_working_tree(self: &Rc<Self>, index: usize) {
        let request = self.state.borrow_mut().select_comparison(index);
        self.render();
        if let Some(request) = request {
            self.load_details(request);
        }
    }

    /// Sets what picking a row of the sidebar's Bookmarks section does.
    pub(crate) fn set_bookmark_picker(&self, pick: BookmarkPicker) {
        *self.bookmark_picker.borrow_mut() = Some(pick);
    }

    /// The user picked row `index` of the sidebar's Bookmarks section.
    pub(crate) fn pick_bookmark(&self, index: usize) {
        let pick = self.bookmark_picker.borrow().clone();
        if let Some(pick) = pick {
            pick(index);
        }
    }

    /// Shows `bookmarks` as the open repository's commit bookmarks.
    pub(crate) fn set_bookmarks(&self, bookmarks: cherry_git_domain::Bookmarks) {
        self.state.borrow_mut().set_bookmarks(bookmarks);
        self.render();
    }

    /// The bookmark on row `index` of the sidebar's Bookmarks section.
    pub(crate) fn bookmark_row(&self, index: usize) -> Option<cherry_git_domain::Bookmark> {
        self.state.borrow().bookmark_row(index).cloned()
    }

    /// The name of the bookmark of commit `id`, if it has one.
    pub(crate) fn bookmark_name(&self, id: &str) -> Option<String> {
        self.state
            .borrow()
            .bookmarks()
            .get(id)
            .map(|bookmark| bookmark.name.clone())
    }

    /// Marks history row `index` for the agent chat (or a range of rows
    /// with `range`).
    pub(crate) fn mark_row(&self, index: usize, range: bool) {
        self.state.borrow_mut().mark_row(index, range);
        self.render();
    }

    /// Unmarks every history row.
    pub(crate) fn clear_marks(&self) {
        if self.state.borrow().marked_count() == 0 {
            return;
        }
        self.state.borrow_mut().clear_marks();
        self.render();
    }

    /// Number of marked history rows.
    pub(crate) fn marked_count(&self) -> usize {
        self.state.borrow().marked_count()
    }

    /// What to pin to the agent chat for history row `index` (the marked
    /// rows when it is marked or `None`).
    pub(crate) fn context_items(
        &self,
        index: Option<usize>,
    ) -> Vec<cherry_git_domain::ContextItem> {
        self.state.borrow().context_items(index)
    }

    /// What to pin for history row `index` alone (ignoring the marks).
    pub(crate) fn row_context(&self, index: usize) -> Vec<cherry_git_domain::ContextItem> {
        self.state.borrow().row_context(index).into_iter().collect()
    }

    /// What to pin for the selected history row (the commit or the
    /// uncommitted changes).
    pub(crate) fn selected_context(&self) -> Vec<cherry_git_domain::ContextItem> {
        let selected = self.state.borrow().selected_row();
        selected.map_or_else(Vec::new, |row| self.state.borrow().context_items(Some(row)))
    }

    /// Selects and shows the commit whose id starts with `prefix`, if it is
    /// in the loaded history. Returns whether it was found.
    pub(crate) fn select_commit(self: &Rc<Self>, prefix: &str) -> bool {
        let Some(row) = self.state.borrow().row_of_commit(prefix) else {
            return false;
        };
        self.select_row(row);
        self.reveal_selection();
        true
    }

    /// Runs `read` with the open repository, if any (without copying it).
    pub(crate) fn with_snapshot<R>(
        &self,
        read: impl FnOnce(Option<&RepositorySnapshot>) -> R,
    ) -> R {
        read(self.state.borrow().snapshot())
    }

    /// Full and abbreviated ids of the commit in history row `index`, if
    /// it is a commit row.
    pub(crate) fn commit_ids(&self, index: usize) -> Option<(String, String)> {
        let state = self.state.borrow();
        let (id, short_id) = state.commit_ids(index)?;
        Some((id.to_owned(), short_id.to_owned()))
    }

    /// Full id of the commit selected in the history, if any.
    pub(crate) fn selected_commit(&self) -> Option<String> {
        self.state.borrow().selected_commit().map(str::to_owned)
    }

    /// Picks sidebar tag `index`: highlights it, then selects and scrolls to
    /// the commit it points at (when that commit is in the loaded history).
    pub(crate) fn select_tag(self: &Rc<Self>, index: usize) {
        let selection = self.state.borrow_mut().select_tag(index);
        self.apply_ref_selection(selection);
    }

    /// Picks sidebar local branch `index`, like [`Self::select_tag`].
    pub(crate) fn select_branch(self: &Rc<Self>, index: usize) {
        let selection = self.state.borrow_mut().select_branch(index);
        self.apply_ref_selection(selection);
    }

    /// Picks sidebar remote-tracking branch `index`, like
    /// [`Self::select_tag`].
    pub(crate) fn select_remote(self: &Rc<Self>, index: usize) {
        let selection = self.state.borrow_mut().select_remote(index);
        self.apply_ref_selection(selection);
    }

    /// Picks sidebar stash `index`: highlights it and shows its changes in
    /// the inspector.
    pub(crate) fn select_stash(self: &Rc<Self>, index: usize) {
        let request = self.state.borrow_mut().select_stash(index);
        self.render();
        if let Some(request) = request {
            self.load_details(request);
        }
    }

    /// Index in the stash list of the stash shown in the inspector, if one
    /// is.
    pub(crate) fn shown_stash(&self) -> Option<usize> {
        self.state.borrow().shown_stash().map(|(_, index)| index)
    }

    /// Shows a picked branch or tag and reveals and loads its commit.
    fn apply_ref_selection(self: &Rc<Self>, selection: RefSelection) {
        self.render();
        if selection.row.is_some() {
            self.reveal_selection();
        } else {
            tracing::debug!("picked ref's commit is not in the loaded history");
        }
        if let Some(request) = selection.details {
            self.load_details(request);
        }
    }

    /// Shows `folders` as the open repository's tag folders.
    pub(crate) fn set_tag_folders(&self, folders: cherry_git_domain::TagFolderTree) {
        self.state.borrow_mut().set_tag_folders(folders);
        self.render();
    }

    /// Replaces the description links and shows them in the commit details.
    pub(crate) fn set_description_links(&self, links: cherry_git_domain::DescriptionLinks) {
        self.state.borrow_mut().set_description_links(links);
        self.render();
    }

    /// The open repository's description links.
    pub(crate) fn description_links(&self) -> cherry_git_domain::DescriptionLinks {
        self.state.borrow().description_links().clone()
    }

    /// The open repository's tag folders.
    pub(crate) fn tag_folders(&self) -> cherry_git_domain::TagFolderTree {
        self.state.borrow().tag_folders().clone()
    }

    /// What row `index` of the sidebar's Tags section is.
    pub(crate) fn tag_row(&self, index: usize) -> Option<crate::presenters::TagRow> {
        self.state.borrow().tag_row(index)
    }

    /// Names of the open repository's tags.
    pub(crate) fn tag_names(&self) -> Vec<String> {
        self.state.borrow().tag_names()
    }

    /// Shows or hides the contents of tag folder `path`.
    pub(crate) fn toggle_folder(&self, path: &cherry_git_domain::FolderPath) {
        self.state.borrow_mut().toggle_folder(path);
        self.render();
    }

    /// What row `index` of the sidebar's Branches section is.
    pub(crate) fn branch_row(&self, index: usize) -> Option<crate::presenters::BranchRow> {
        self.state.borrow().branch_row(index)
    }

    /// Index in the local branches of the branch on row `index` of the
    /// sidebar's Branches section; `None` for a folder or a missing row.
    pub(crate) fn branch_at_row(&self, index: usize) -> Option<usize> {
        self.state.borrow().branch_at_row(index)
    }

    /// Shows or hides the contents of branch folder `path`.
    pub(crate) fn toggle_branch_folder(&self, path: &str) {
        self.state.borrow_mut().toggle_branch_folder(path);
        self.render();
    }

    /// What row `index` of the sidebar's Remotes section is.
    pub(crate) fn remote_row(&self, index: usize) -> Option<crate::presenters::BranchRow> {
        self.state.borrow().remote_row(index)
    }

    /// Shows or hides the contents of remote branch folder `path`.
    pub(crate) fn toggle_remote_folder(&self, path: &str) {
        self.state.borrow_mut().toggle_remote_folder(path);
        self.render();
    }

    /// Lists the sidebar's local and remote-tracking branches as `layout`
    /// says.
    /// Shows what the agents of each repository are doing in the
    /// repository menu.
    pub(crate) fn set_agent_badges(
        &self,
        badges: Vec<(PathBuf, crate::view_models::AgentTabStateView)>,
    ) {
        let changed = self.state.borrow_mut().set_agent_badges(badges);
        if changed {
            self.render();
        }
    }

    pub(crate) fn set_branch_layout(&self, layout: cherry_git_domain::BranchLayout) {
        self.state.borrow_mut().set_branch_layout(layout);
        self.render();
    }

    /// Shows the contents of tag folder `path` and its parents.
    pub(crate) fn expand_folder(&self, path: &cherry_git_domain::FolderPath) {
        self.state.borrow_mut().expand_folder(path);
        self.render();
    }

    /// Shows the `view` workspace screen (highlighted in the sidebar).
    pub(crate) fn set_active_view(&self, view: crate::view_models::WorkspaceKind) {
        self.state.borrow_mut().set_active_view(view);
        self.render();
    }

    /// Offers or withdraws the sidebar's Readme entry.
    pub(crate) fn set_readme_offered(&self, offered: bool) {
        self.state.borrow_mut().set_readme_offered(offered);
        self.render();
    }

    /// Offers or withdraws the sidebar's Dashboard entry.
    pub(crate) fn set_dashboard_offered(&self, offered: bool) {
        self.state.borrow_mut().set_dashboard_offered(offered);
        self.render();
    }

    /// Whether the sidebar offers the Dashboard entry.
    pub(crate) fn dashboard_offered(&self) -> bool {
        self.state.borrow().dashboard_offered()
    }

    /// Offers or withdraws the sidebar's Files entry.
    pub(crate) fn set_files_offered(&self, offered: bool) {
        self.state.borrow_mut().set_files_offered(offered);
        self.render();
    }

    /// The workspace screen shown in the main content.
    pub(crate) fn active_view(&self) -> crate::view_models::WorkspaceKind {
        self.state.borrow().active_view()
    }

    /// Shows newly read counts of the uncommitted changes (files changed on
    /// disk), reading the whole repository again only when the history's
    /// uncommitted-changes row appears or goes away.
    pub(crate) fn update_working_tree(
        self: &Rc<Self>,
        status: cherry_git_domain::WorkingTreeStatus,
    ) {
        let update = self.state.borrow_mut().update_working_tree(status);
        match update {
            None => self.reload(),
            Some(request) => {
                self.render();
                if let Some(request) = request {
                    self.load_details(request);
                }
            }
        }
    }

    /// Reads the open repository again (after a change to its files).
    pub(crate) fn reload(self: &Rc<Self>) {
        if let Some(root) = self.repository_root() {
            self.open(root);
        }
    }

    /// Shows or hides the items of sidebar section `kind`.
    pub(crate) fn toggle_section(&self, kind: SidebarSectionKind) {
        self.state.borrow_mut().toggle_section(kind);
        self.render();
    }

    /// How diffs are shown changed (a setting): reads the shown diff again
    /// when other lines are to be shown.
    pub(crate) fn set_diff_view(self: &Rc<Self>, diff_view: cherry_git_domain::DiffViewPreference) {
        let request = self.state.borrow_mut().set_diff_view(diff_view);
        self.render();
        if let Some(request) = request {
            self.load_diff(request);
        }
    }

    /// Selects changed file `index` and loads its diff.
    pub(crate) fn select_file(self: &Rc<Self>, index: usize) {
        let request = self.state.borrow_mut().select_file(index);
        self.render();
        if let Some(request) = request {
            self.load_diff(request);
        }
    }

    fn load_details(self: &Rc<Self>, request: DetailsRequest) {
        let DetailsRequest {
            generation,
            root,
            target,
            file,
            context,
        } = request;
        self.latest_details.store(generation, Ordering::SeqCst);
        let latest = Arc::clone(&self.latest_details);
        let details = self.services.load_change_details.clone();
        let diff = self.services.load_file_diff.clone();
        let result = self.worker.run(move || {
            if latest.load(Ordering::SeqCst) != generation {
                return None;
            }
            Some(details.execute(&root, &target).map(|details| {
                let shown = crate::state::repository::shown_file(
                    details.files.iter().map(|file| file.path.as_str()),
                    file.as_deref(),
                );
                let lines = match shown.and_then(|index| details.files.get(index)) {
                    Some(file) => diff
                        .execute(&root, &target, &file.path, context)
                        .unwrap_or_else(|error| {
                            tracing::warn!(
                                error = &error as &dyn std::error::Error,
                                "could not load diff"
                            );
                            Vec::new()
                        }),
                    None => Vec::new(),
                };
                (details, lines)
            }))
        });
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            if let Some(Some(result)) = result.await {
                this.state.borrow_mut().finish_details(generation, result);
                this.render();
                this.load_diff_rules();
            }
        }));
    }

    fn load_diff(self: &Rc<Self>, request: DiffRequest) {
        let DiffRequest {
            generation,
            root,
            target,
            path,
            context,
        } = request;
        self.latest_details.store(generation, Ordering::SeqCst);
        let latest = Arc::clone(&self.latest_details);
        let diff = self.services.load_file_diff.clone();
        let result = self.worker.run(move || {
            (latest.load(Ordering::SeqCst) == generation)
                .then(|| diff.execute(&root, &target, &path, context))
        });
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            if let Some(Some(result)) = result.await {
                this.state.borrow_mut().finish_diff(generation, result);
                this.render();
                this.load_diff_rules();
            }
        }));
    }

    /// Reads the `.editorconfig` rules of the shown diff's file in the
    /// background, then shows the diff with them.
    fn load_diff_rules(self: &Rc<Self>) {
        let (Some(path), Some(root)) = (self.state.borrow().diff_path(), self.repository_root())
        else {
            return;
        };
        let query = self.services.load_editor_rules.clone();
        let file = path.clone();
        let result = self
            .worker
            .run(move || query.execute(&root, &[file.as_str()]));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            if let Some(Some(rules)) = result.await.map(|rules| rules.into_iter().next()) {
                this.state.borrow_mut().set_diff_rules(path, rules);
                this.render();
            }
        }));
    }

    /// Reads the branch of every recent repository in the background.
    fn refresh_recent_branches(self: &Rc<Self>) {
        let recent = self.state.borrow().recent().clone();
        if recent.is_empty() {
            return;
        }
        let query = self.services.load_recent_branches.clone();
        let listed = recent.clone();
        let result = self.worker.run(move || query.execute(&listed));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            if let Some(branches) = result.await {
                this.state
                    .borrow_mut()
                    .set_recent_branches(&recent, branches);
                this.render();
            }
        }));
    }

    /// Looks up the photos of the open repository's authors (those not
    /// looked up yet), newest commits first.
    pub(crate) fn request_avatars(&self) {
        let requests = self
            .state
            .borrow()
            .snapshot()
            .map(history_requests)
            .unwrap_or_default();
        self.avatars.request(requests);
    }

    /// Shows a photo that just arrived, fading it in where its author is
    /// shown.
    fn show_photo(&self, email: &str, photo: &slint::Image) {
        if let Some(window) = self.window.upgrade() {
            apply_author_photo(
                &window,
                email,
                photo,
                &self.row_emails.borrow(),
                &self.detail_email.borrow(),
            );
        }
    }

    /// Scrolls the history so the selected row is in view.
    fn reveal_selection(&self) {
        let selected = self.state.borrow().selected_row();
        if let (Some(window), Some(index)) = (self.window.upgrade(), selected) {
            reveal_commit(&window, index);
        }
    }

    /// The commit details' diff for the embedded code editor.
    pub(crate) fn shown_diff(&self) -> ShownDiff {
        self.state.borrow().shown_diff()
    }

    /// Shows the current state in the window.
    pub(crate) fn render(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let state = self.state.borrow();
        let views = state.views((self.clock)());

        let mut toolbar = self.toolbar.borrow_mut();
        show_repository(&mut toolbar, state.snapshot());
        apply_toolbar(&window, &toolbar);
        drop(toolbar);

        // Only the name: the title bar's theme is managed by its own
        // callbacks and must not be re-applied from here.
        self.title_bar
            .borrow_mut()
            .repo_name
            .clone_from(&views.title);
        window.set_repo_name(views.title.as_str().into());

        apply_status_bar(&window, &views.status_bar);
        let avatars = &self.avatars;
        let stale = self.take_stale(&views);
        apply_repository_views(&window, &views, &|email| avatars.photo(email), stale);
        if stale.history {
            *self.history_graph.borrow_mut() = Rc::new(
                views
                    .history
                    .rows
                    .iter()
                    .map(|row| row.graph.clone())
                    .collect(),
            );
            *self.row_emails.borrow_mut() = views
                .history
                .rows
                .iter()
                .map(|row| row.author_email.clone())
                .collect();
        }
        self.detail_email
            .borrow_mut()
            .clone_from(&views.commit_detail.author_email);
        let root = state.snapshot().map(|snapshot| snapshot.root.clone());
        drop(state);
        if let Some(listener) = self.repository_listener.borrow().as_ref() {
            listener(root.as_deref());
        }
        for listener in self.render_listeners.borrow().iter() {
            listener();
        }
    }

    /// Which lists of `views` the window does not show yet. They count as
    /// shown from now on.
    fn take_stale(&self, views: &RepositoryViews) -> StaleViews {
        let photos = self.avatars.revision();
        let before = self.applied.replace(Some(AppliedViews {
            history: Rc::clone(&views.history),
            commit_detail: Rc::clone(&views.commit_detail),
            photos,
        }));
        let before = before.filter(|before| before.photos == photos);
        StaleViews {
            history: before
                .as_ref()
                .is_none_or(|before| !Rc::ptr_eq(&before.history, &views.history)),
            commit_detail: before
                .as_ref()
                .is_none_or(|before| !Rc::ptr_eq(&before.commit_detail, &views.commit_detail)),
        }
    }

    /// Graph of the shown history rows, newest first.
    pub(crate) fn history_graph(&self) -> Rc<Vec<GraphCell>> {
        Rc::clone(&self.history_graph.borrow())
    }

    /// Adds a function called after every render, and calls it now.
    pub(crate) fn add_render_listener(&self, listener: RenderListener) {
        listener();
        self.render_listeners.borrow_mut().push(listener);
    }

    /// Adds a function called each time opening or reloading a repository
    /// finishes (after the render), with no state borrowed.
    pub(crate) fn add_opened_listener(&self, listener: RenderListener) {
        self.opened_listeners.borrow_mut().push(listener);
    }

    /// The recent repositories, as the menu and Welcome screen list them.
    pub(crate) fn recent(&self) -> cherry_git_domain::RecentRepositories {
        self.state.borrow().recent().clone()
    }

    /// Shows `recent` (after the user changed it) as the recent
    /// repositories, and reads their branches again.
    pub(crate) fn set_recent(self: &Rc<Self>, recent: cherry_git_domain::RecentRepositories) {
        self.state.borrow_mut().set_recent(recent);
        self.render();
        self.refresh_recent_branches();
    }

    /// The working directory of the open repository, if any.
    pub(crate) fn repository_root(&self) -> Option<PathBuf> {
        self.state
            .borrow()
            .snapshot()
            .map(|snapshot| snapshot.root.clone())
    }

    /// Sets the function told the open repository after each render
    /// (replacing any earlier one) and tells it the current one.
    pub(crate) fn set_repository_listener(&self, listener: RepositoryListener) {
        let root = self
            .state
            .borrow()
            .snapshot()
            .map(|snapshot| snapshot.root.clone());
        listener(root.as_deref());
        *self.repository_listener.borrow_mut() = Some(listener);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;
    use std::sync::Mutex;
    use std::task::{Context, Poll, Waker};

    use cherry_git_application::{
        BranchCheckout, ClipboardError, GitError, GitRepository, PickFolderFuture,
        RecentRepositoriesStore, RecentRepositoriesStoreError, RepositoryInitializer,
    };
    use cherry_git_domain::{
        ChangeDetails, ChangeTarget, DiffLine, RecentRepositories, RepositorySnapshot,
    };

    use super::*;
    use crate::avatar_loader::tests as avatar_tests;
    use crate::presenters::fixtures::{fixture_details, fixture_diff, fixture_snapshot};
    use crate::presenters::{initial_title_bar, initial_toolbar};
    use crate::view_models::{ThemeMode, WorkspaceKind};

    /// Fake git knowing only the fixture repository (at its root).
    #[derive(Default)]
    pub(crate) struct FixtureGit {
        pub diffs_requested: Mutex<Vec<String>>,
        /// Returned by `snapshot` instead of the fixture when set.
        pub snapshot: Mutex<Option<RepositorySnapshot>>,
        /// Path → contents in `HEAD` (missing = not in `HEAD`).
        pub head_files: Mutex<std::collections::HashMap<String, Vec<u8>>>,
        /// When set, `file_at_head` fails.
        pub head_fails: std::sync::atomic::AtomicBool,
    }

    impl GitRepository for FixtureGit {
        fn resolve_root(&self, path: &Path) -> Result<PathBuf, GitError> {
            if path == fixture_snapshot().root {
                Ok(path.to_owned())
            } else if path.starts_with("/missing") {
                Err(GitError::MissingDirectory(path.to_owned()))
            } else {
                Err(GitError::NotARepository(path.to_owned()))
            }
        }

        fn snapshot(&self, _: &Path, _: usize) -> Result<RepositorySnapshot, GitError> {
            Ok(self
                .snapshot
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_else(fixture_snapshot))
        }

        fn current_branch(&self, root: &Path) -> Result<Option<String>, GitError> {
            self.resolve_root(root).map(|_| Some("main".to_owned()))
        }

        fn last_commit_time(&self, root: &Path) -> Result<Option<std::time::SystemTime>, GitError> {
            self.resolve_root(root)
                .map(|_| Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000)))
        }

        fn change_details(
            &self,
            _: &Path,
            target: &ChangeTarget,
        ) -> Result<ChangeDetails, GitError> {
            Ok(ChangeDetails {
                target: target.clone(),
                ..fixture_details()
            })
        }

        fn commit_message(&self, _root: &Path, _id: &str) -> Result<String, GitError> {
            Ok(String::new())
        }

        fn file_diff(
            &self,
            _: &Path,
            _: &ChangeTarget,
            path: &str,
            _: cherry_git_domain::DiffContext,
        ) -> Result<Vec<DiffLine>, GitError> {
            self.diffs_requested.lock().unwrap().push(path.to_owned());
            Ok(fixture_diff())
        }

        fn file_at_head(&self, _: &Path, path: &str) -> Result<Option<Vec<u8>>, GitError> {
            if self.head_fails.load(std::sync::atomic::Ordering::SeqCst) {
                return Err(GitError::GitNotFound);
            }
            Ok(self.head_files.lock().unwrap().get(path).cloned())
        }
    }

    /// In-memory recent list.
    #[derive(Default)]
    pub(crate) struct MemoryRecent(Mutex<RecentRepositories>);

    impl MemoryRecent {
        /// A store holding `recent`.
        pub(crate) fn with(recent: RecentRepositories) -> Self {
            Self(Mutex::new(recent))
        }
    }

    impl RecentRepositoriesStore for MemoryRecent {
        fn load(&self) -> Result<RecentRepositories, RecentRepositoriesStoreError> {
            Ok(self.0.lock().unwrap().clone())
        }

        fn save(&self, recent: &RecentRepositories) -> Result<(), RecentRepositoriesStoreError> {
            *self.0.lock().unwrap() = recent.clone();
            Ok(())
        }
    }

    /// Initializer recording the folders it was asked to initialize, or
    /// failing each time.
    #[derive(Default)]
    pub(crate) struct FixtureInitializer {
        pub initialized: Mutex<Vec<PathBuf>>,
        pub fail: bool,
    }

    impl RepositoryInitializer for FixtureInitializer {
        fn initialize_repository(&self, folder: &Path) -> Result<(), GitError> {
            self.initialized.lock().unwrap().push(folder.to_owned());
            if self.fail {
                Err(GitError::CommandFailed {
                    command: "init".to_owned(),
                    message: "permission denied".to_owned(),
                })
            } else {
                Ok(())
            }
        }
    }

    /// Folder picker answering with a fixed folder (or a cancel), recording
    /// where it was asked to start.
    #[derive(Default)]
    pub(crate) struct FakePicker {
        pub answer: RefCell<Option<PathBuf>>,
        pub started_in: RefCell<Vec<Option<PathBuf>>>,
    }

    impl FolderPicker for FakePicker {
        fn pick_folder(&self, start_dir: Option<&Path>) -> PickFolderFuture {
            self.started_in
                .borrow_mut()
                .push(start_dir.map(Path::to_owned));
            let answer = self.answer.borrow().clone();
            Box::pin(async move { answer })
        }
    }

    /// Clipboard recording written text, or failing every write.
    #[derive(Default)]
    pub(crate) struct RecordingClipboard {
        pub written: Mutex<Vec<String>>,
        pub fail: bool,
    }

    impl Clipboard for RecordingClipboard {
        fn read_text(&self) -> Result<Option<String>, ClipboardError> {
            Ok(self.written.lock().unwrap().last().cloned())
        }

        fn write_text(&self, text: &str) -> Result<(), ClipboardError> {
            if self.fail {
                return Err(ClipboardError("no clipboard".to_owned()));
            }
            self.written.lock().unwrap().push(text.to_owned());
            Ok(())
        }
    }

    /// Fake branch checkout recording calls; one operation (`status`,
    /// `diff`, `switch`, `track`, or `stash`) can be made to fail.
    #[derive(Default)]
    pub(crate) struct FixtureCheckout {
        pub changed: Vec<String>,
        pub differing: Vec<String>,
        pub fail: Mutex<Option<&'static str>>,
        pub calls: Mutex<Vec<String>>,
    }

    impl FixtureCheckout {
        pub(crate) fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }

        fn check(&self, operation: &'static str, call: Option<String>) -> Result<(), GitError> {
            if let Some(call) = call {
                self.calls.lock().unwrap().push(call);
            }
            if *self.fail.lock().unwrap() == Some(operation) {
                return Err(GitError::CommandFailed {
                    command: operation.to_owned(),
                    message: "refused".to_owned(),
                });
            }
            Ok(())
        }
    }

    impl BranchCheckout for FixtureCheckout {
        fn changed_paths(&self, _: &Path) -> Result<Vec<String>, GitError> {
            self.check("status", None)?;
            Ok(self.changed.clone())
        }

        fn paths_differing_from_head(
            &self,
            _: &Path,
            target: &str,
        ) -> Result<Vec<String>, GitError> {
            self.check("diff", Some(format!("diff {target}")))?;
            Ok(self.differing.clone())
        }

        fn switch_to(&self, _: &Path, name: &str) -> Result<(), GitError> {
            self.check("switch", Some(format!("switch {name}")))
        }

        fn create_tracking(&self, _: &Path, remote: &str, local: &str) -> Result<(), GitError> {
            self.check("track", Some(format!("track {remote} {local}")))
        }

        fn detach_at(&self, _: &Path, commit: &str) -> Result<(), GitError> {
            self.check("detach", Some(format!("detach {commit}")))
        }

        fn stash_all(&self, _: &Path, _: &str) -> Result<(), GitError> {
            self.check("stash", Some("stash".to_owned()))
        }
    }

    /// A working tree without `.editorconfig` files.
    pub(crate) struct NoFiles;

    impl cherry_git_application::RepositoryFiles for NoFiles {
        fn read_text(
            &self,
            _root: &std::path::Path,
            _relative: &str,
        ) -> Result<Option<String>, cherry_git_application::RepositoryFileError> {
            Ok(None)
        }

        fn write_text(
            &self,
            _root: &std::path::Path,
            relative: &str,
            _text: &str,
        ) -> Result<(), cherry_git_application::RepositoryFileError> {
            Err(cherry_git_application::RepositoryFileError::OutsideRepository(relative.to_owned()))
        }

        fn read_bytes(
            &self,
            _root: &std::path::Path,
            relative: &str,
        ) -> Result<Option<Vec<u8>>, cherry_git_application::RepositoryFileError> {
            // Except images, for the previews.
            Ok(cherry_git_domain::is_media_path(relative)
                .then(|| crate::code_surface_controller::tests::PICTURE.to_vec()))
        }

        fn write_bytes(
            &self,
            _root: &std::path::Path,
            relative: &str,
            _bytes: &[u8],
        ) -> Result<(), cherry_git_application::RepositoryFileError> {
            Err(cherry_git_application::RepositoryFileError::OutsideRepository(relative.to_owned()))
        }

        fn find_root_file(
            &self,
            _root: &std::path::Path,
            _names: &[&str],
        ) -> Result<Option<String>, cherry_git_application::RepositoryFileError> {
            Ok(None)
        }

        fn remove(
            &self,
            _root: &std::path::Path,
            _relative: &str,
        ) -> Result<(), cherry_git_application::RepositoryFileError> {
            Ok(())
        }
    }

    pub(crate) fn services(git: Arc<FixtureGit>) -> RepositoryServices {
        services_with(git, Arc::new(FixtureCheckout::default()))
    }

    /// Fake services using `checkout` for branch switching.
    pub(crate) fn services_with(
        git: Arc<FixtureGit>,
        checkout: Arc<FixtureCheckout>,
    ) -> RepositoryServices {
        let open_repository =
            OpenRepository::new(Arc::clone(&git) as _, Arc::new(MemoryRecent::default()));
        RepositoryServices {
            initialize_repository: InitializeRepository::new(
                Arc::new(FixtureInitializer::default()),
                open_repository.clone(),
            ),
            open_repository,
            load_recent_branches: LoadRecentBranches::new(Arc::clone(&git) as _),
            load_change_details: LoadChangeDetails::new(Arc::clone(&git) as _),
            load_file_diff: LoadFileDiff::new(git),
            prepare_branch_switch: PrepareBranchSwitch::new(Arc::clone(&checkout) as _),
            switch_branch: SwitchBranch::new(checkout),
            clipboard: Arc::new(RecordingClipboard::default()),
            load_editor_rules: LoadEditorRules::new(Arc::new(NoFiles)),
        }
    }

    /// Spawner polling each future once; with the inline worker every
    /// future is ready at once.
    pub(crate) fn immediate_spawner() -> LocalSpawner {
        Rc::new(|mut future| {
            let mut context = Context::from_waker(Waker::noop());
            assert!(
                future.as_mut().poll(&mut context) == Poll::Ready(()),
                "future did not complete immediately"
            );
        })
    }

    /// A controller for `window` with fake services, an inline worker, and a
    /// fixed clock.
    pub(crate) fn controller(
        window: &MainWindow,
        picker: Rc<FakePicker>,
        recent: RecentRepositories,
    ) -> Rc<RepositoryController> {
        RepositoryController::new(ControllerParts {
            window: slint::ComponentHandle::as_weak(window),
            services: services(Arc::new(FixtureGit::default())),
            worker: Rc::new(RepositoryWorker::inline()),
            folder_picker: picker,
            spawn: immediate_spawner(),
            clock: Rc::new(|| SystemTime::UNIX_EPOCH),
            state: RepositoryState::new(recent),
            toolbar: Rc::new(RefCell::new(initial_toolbar())),
            title_bar: Rc::new(RefCell::new(initial_title_bar(ThemeMode::Dark))),
            avatars: no_avatars(),
        })
    }

    /// An avatar loader that finds no photos.
    pub(crate) fn no_avatars() -> Rc<AvatarLoader> {
        avatar_tests::loader(&avatar_tests::gravatar_with(&[]), immediate_spawner(), true)
    }

    fn window() -> MainWindow {
        i_slint_backend_testing::init_no_event_loop();
        MainWindow::new().unwrap()
    }

    #[test]
    fn start_shows_welcome_without_opening() {
        let window = window();
        let recent = RecentRepositories::from_paths([fixture_snapshot().root]);
        let controller = controller(&window, Rc::default(), recent);
        controller.start(false);
        assert!(!window.get_sidebar().has_repository);
        assert!(!window.get_repository_open());
        assert_eq!(window.get_repo_name(), "");
        assert_eq!(
            slint::Model::row_data(&window.get_sidebar().recent, 0)
                .unwrap()
                .branch,
            "main",
            "recent branches are read at startup"
        );
    }

    #[test]
    fn history_filters_list_commits_to_push_or_the_current_branch_in_the_window() {
        use crate::ui::{HistoryBridge, HistoryFilterKind};
        use i_slint_backend_testing::ElementHandle;
        use slint::ComponentHandle;

        let window = window();
        let recent = RecentRepositories::from_paths([fixture_snapshot().root]);
        window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        let controller = controller(&window, Rc::default(), recent);
        controller.start(true);
        let bridge = window.global::<HistoryBridge>();
        assert_eq!(bridge.get_filter(), HistoryFilterKind::All);
        assert_eq!(bridge.get_unpushed_count(), 1);
        assert!(bridge.get_has_head_commit());
        let unpushed: Vec<bool> = slint::Model::iter(&window.get_commits())
            .map(|row| row.unpushed)
            .collect();
        assert_eq!(unpushed.iter().filter(|&&flag| flag).count(), 1);
        assert!(unpushed[2], "the checked-out commit 5d02e7a");
        let filter_button =
            ElementHandle::find_by_accessible_label(&window, "Show only commits to push")
                .next()
                .expect("filter button shown while there are commits to push");
        assert_eq!(filter_button.accessible_checked(), Some(false));

        controller.toggle_history_filter(HistoryFilter::Unpushed);
        assert_eq!(bridge.get_filter(), HistoryFilterKind::Unpushed);
        assert_eq!(slint::Model::row_count(&window.get_commits()), 1);
        assert_eq!(filter_button.accessible_checked(), Some(true));
        let detail = window.get_commit_detail();
        assert!(
            !detail.working_tree,
            "the uncommitted changes are not listed"
        );

        // Another filter replaces it.
        controller.toggle_history_filter(HistoryFilter::CurrentBranch);
        assert_eq!(bridge.get_filter(), HistoryFilterKind::CurrentBranch);
        let shas: Vec<String> = slint::Model::iter(&window.get_commits())
            .map(|row| row.sha.to_string())
            .collect();
        assert!(shas.contains(&"5d02e7a".to_owned()));
        assert!(
            !shas.contains(&"a1f3c92".to_owned()),
            "feature/agent-panel's tip is not on main"
        );
        assert!(shas.len() < 19);
        let branch_button =
            ElementHandle::find_by_accessible_label(&window, "Show only the current branch")
                .next()
                .expect("current-branch button");
        assert_eq!(branch_button.accessible_checked(), Some(true));
        assert_eq!(filter_button.accessible_checked(), Some(false));

        controller.toggle_history_filter(HistoryFilter::CurrentBranch);
        assert_eq!(bridge.get_filter(), HistoryFilterKind::All);
        assert_eq!(slint::Model::row_count(&window.get_commits()), 19);
    }

    #[test]
    fn start_reopens_latest_repository_when_asked() {
        let window = window();
        let recent = RecentRepositories::from_paths([fixture_snapshot().root]);
        let controller = controller(&window, Rc::default(), recent);
        controller.start(true);
        assert!(window.get_sidebar().has_repository);
        assert!(window.get_repository_open());
        assert_eq!(window.get_repo_name(), "orbit-api");
        assert_eq!(window.get_branch_name(), "main");
        assert_eq!(window.get_push_badge(), "1");
        assert_eq!(window.get_pull_badge(), "");
        assert_eq!(window.get_status_changed_files(), 3);
        assert_eq!(slint::Model::row_count(&window.get_commits()), 19);
        let detail = window.get_commit_detail();
        assert!(detail.working_tree, "uncommitted changes selected first");
        assert_eq!(slint::Model::row_count(&detail.diff), fixture_diff().len());
    }

    #[test]
    fn opened_listeners_run_after_each_load_with_the_root_known() {
        let window = window();
        let controller = controller(&window, Rc::default(), RecentRepositories::default());
        let seen = Rc::new(RefCell::new(Vec::new()));
        let weak = Rc::downgrade(&controller);
        let record = Rc::clone(&seen);
        controller.add_opened_listener(Box::new(move || {
            let root = weak
                .upgrade()
                .and_then(|controller| controller.repository_root());
            record.borrow_mut().push(root);
        }));
        assert!(seen.borrow().is_empty(), "not called when added");
        assert_eq!(controller.repository_root(), None);
        controller.open(fixture_snapshot().root);
        controller.open(fixture_snapshot().root);
        assert_eq!(
            *seen.borrow(),
            [Some(fixture_snapshot().root), Some(fixture_snapshot().root)]
        );
    }

    /// Wires the Changes bridge's view selection like the app does (to the
    /// active view), and records each selected view.
    fn record_view_selection(
        window: &MainWindow,
        controller: &Rc<RepositoryController>,
    ) -> Rc<RefCell<Vec<WorkspaceKind>>> {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let record = Rc::clone(&seen);
        let weak = Rc::downgrade(controller);
        slint::ComponentHandle::global::<crate::ui::ChangesBridge>(window).on_view_selected(
            move |view| {
                let view = crate::bindings::active_view_from_slint(view);
                record.borrow_mut().push(view);
                if let Some(controller) = weak.upgrade() {
                    controller.set_active_view(view);
                }
            },
        );
        seen
    }

    #[test]
    fn opening_a_recent_repository_leaves_the_welcome_screen() {
        let window = window();
        let recent = RecentRepositories::from_paths([fixture_snapshot().root]);
        let controller = controller(&window, Rc::default(), recent);
        let seen = record_view_selection(&window, &controller);
        controller.start(true);
        controller.set_active_view(WorkspaceKind::Welcome);
        controller.open_recent(0);
        assert_eq!(*seen.borrow(), [WorkspaceKind::History]);
        assert_eq!(controller.active_view(), WorkspaceKind::History);
        assert!(window.get_sidebar().has_repository);
    }

    #[test]
    fn opening_a_chosen_folder_leaves_the_welcome_screen() {
        let window = window();
        let picker = Rc::new(FakePicker::default());
        *picker.answer.borrow_mut() = Some(fixture_snapshot().root);
        let controller = controller(&window, picker, RecentRepositories::default());
        let seen = record_view_selection(&window, &controller);
        controller.set_active_view(WorkspaceKind::Welcome);
        controller.choose_folder();
        assert_eq!(*seen.borrow(), [WorkspaceKind::History]);
        assert_eq!(controller.active_view(), WorkspaceKind::History);
    }

    #[test]
    fn cancelling_the_folder_chooser_keeps_the_welcome_screen() {
        let window = window();
        let controller = controller(&window, Rc::default(), RecentRepositories::default());
        let seen = record_view_selection(&window, &controller);
        controller.set_active_view(WorkspaceKind::Welcome);
        controller.choose_folder();
        assert!(seen.borrow().is_empty());
        assert_eq!(controller.active_view(), WorkspaceKind::Welcome);
    }

    #[test]
    fn opening_a_repository_keeps_any_other_screen() {
        let window = window();
        let recent = RecentRepositories::from_paths([fixture_snapshot().root]);
        let controller = controller(&window, Rc::default(), recent);
        let seen = record_view_selection(&window, &controller);
        controller.set_active_view(WorkspaceKind::Dashboard);
        controller.open_recent(0);
        assert!(seen.borrow().is_empty());
        assert_eq!(controller.active_view(), WorkspaceKind::Dashboard);
    }

    #[test]
    fn reloading_the_repository_keeps_the_welcome_screen() {
        let window = window();
        let controller = controller(&window, Rc::default(), RecentRepositories::default());
        let seen = record_view_selection(&window, &controller);
        controller.open(fixture_snapshot().root);
        controller.set_active_view(WorkspaceKind::Welcome);
        controller.open(fixture_snapshot().root);
        assert!(seen.borrow().is_empty());
        assert_eq!(controller.active_view(), WorkspaceKind::Welcome);
    }

    #[test]
    fn reloading_the_repository_keeps_the_shown_history_rows() {
        let window = window();
        let controller = controller(&window, Rc::default(), RecentRepositories::default());
        controller.open(fixture_snapshot().root);
        let shown = window.get_commits();
        let refs = slint::Model::row_data(&shown, 1).expect("row").refs;
        // A refresh must not rebuild the rows: rebuilt rows replay their
        // appear animations (the upstream status badge fades in again),
        // which flickers.
        controller.open(fixture_snapshot().root);
        assert_eq!(window.get_commits(), shown);
        assert_eq!(
            slint::Model::row_data(&window.get_commits(), 1)
                .expect("row")
                .refs,
            refs
        );
        assert_eq!(slint::Model::row_count(&shown), 19);
    }

    #[test]
    fn reloading_the_repository_keeps_the_shown_commit_details() {
        let window = window();
        let controller = controller(&window, Rc::default(), RecentRepositories::default());
        controller.open(fixture_snapshot().root);
        let shown = window.get_commit_detail();
        assert!(slint::Model::row_count(&shown.files) > 0, "details shown");
        // A fetch reads the repository again: the inspector must neither
        // blank nor rebuild its rows meanwhile (it flickered).
        controller.open(fixture_snapshot().root);
        let detail = window.get_commit_detail();
        assert_eq!(detail.title, shown.title);
        assert_eq!(detail.files, shown.files);
        assert_eq!(detail.diff, shown.diff);
        assert_eq!(detail.body_lines, shown.body_lines);
    }

    #[test]
    fn reloading_the_repository_keeps_the_shown_side_by_side_rows() {
        let window = window();
        let controller = controller(&window, Rc::default(), RecentRepositories::default());
        controller.set_diff_view(cherry_git_domain::DiffViewPreference {
            layout: cherry_git_domain::DiffLayout::SideBySide,
            ..Default::default()
        });
        controller.open(fixture_snapshot().root);
        let shown = window.get_commit_detail();
        assert!(slint::Model::row_count(&shown.split_diff) > 0, "rows shown");
        assert!(shown.diff_columns > 0);
        controller.open(fixture_snapshot().root);
        assert_eq!(window.get_commit_detail().split_diff, shown.split_diff);
    }

    #[test]
    fn renders_leave_lists_alone_that_did_not_change() {
        let window = window();
        let controller = controller(&window, Rc::default(), RecentRepositories::default());
        controller.open(fixture_snapshot().root);
        let graph = controller.history_graph();
        // Emptied behind the controller's back, to see what it sets.
        let empty = || {
            window.set_commits(slint::ModelRc::default());
            window.set_commit_detail(crate::ui::CommitDetailData::default());
        };
        let shown = || {
            (
                slint::Model::row_count(&window.get_commits()) > 0,
                slint::Model::row_count(&window.get_commit_detail().files) > 0,
            )
        };
        empty();
        controller.toggle_section(SidebarSectionKind::Tags);
        assert_eq!(shown(), (false, false), "only the sidebar changed");
        assert!(Rc::ptr_eq(&graph, &controller.history_graph()));
        controller.select_file(1);
        assert_eq!(shown(), (false, true), "the file changed");
        controller.mark_row(3, false);
        assert_eq!(shown(), (true, true), "a row was marked");
        // Photos turned off must go from rows that did not change.
        empty();
        controller.avatars.set_enabled(false);
        controller.render();
        assert_eq!(shown(), (true, true));
    }

    #[test]
    fn start_without_recent_repositories_shows_welcome() {
        let window = window();
        let controller = controller(&window, Rc::default(), RecentRepositories::default());
        controller.start(true);
        assert!(!window.get_sidebar().has_repository);
    }

    #[test]
    fn missing_latest_repository_shows_welcome_with_error_and_keeps_it() {
        let window = window();
        let recent = RecentRepositories::from_paths([PathBuf::from("/missing/repo")]);
        let controller = controller(&window, Rc::default(), recent);
        controller.start(true);
        let sidebar = window.get_sidebar();
        assert!(!sidebar.has_repository);
        assert_eq!(sidebar.error, crate::ui::RepositoryError::MissingDirectory);
        assert_eq!(sidebar.error_path, "/missing/repo");
        assert_eq!(slint::Model::row_count(&sidebar.recent), 1);
    }

    #[test]
    fn choosing_a_folder_opens_it_and_cancel_does_nothing() {
        let window = window();
        let picker = Rc::new(FakePicker::default());
        let controller = controller(&window, Rc::clone(&picker), RecentRepositories::default());
        controller.choose_folder();
        assert!(!window.get_sidebar().has_repository, "cancelled");

        *picker.answer.borrow_mut() = Some(fixture_snapshot().root);
        controller.choose_folder();
        assert!(window.get_sidebar().has_repository);
        let recent = window.get_sidebar().recent;
        assert_eq!(slint::Model::row_count(&recent), 1);
        assert!(slint::Model::row_data(&recent, 0).unwrap().current);

        controller.choose_folder();
        let started_in = picker.started_in.borrow();
        assert_eq!(started_in[0], None);
        assert_eq!(
            started_in[2].as_deref(),
            fixture_snapshot().root.parent(),
            "starts next to the open repository"
        );
    }

    /// A controller whose folder chooser is `picker` and whose new
    /// repositories are created by `initializer`.
    fn initializing_controller(
        window: &MainWindow,
        picker: Rc<FakePicker>,
        initializer: Arc<FixtureInitializer>,
    ) -> Rc<RepositoryController> {
        let base = services(Arc::new(FixtureGit::default()));
        let services = RepositoryServices {
            initialize_repository: InitializeRepository::new(
                initializer,
                base.open_repository.clone(),
            ),
            ..base
        };
        RepositoryController::new(ControllerParts {
            folder_picker: picker,
            ..parts_with_services(window, services)
        })
    }

    #[test]
    fn initializing_a_chosen_folder_creates_and_opens_the_repository() {
        let window = window();
        let picker = Rc::new(FakePicker::default());
        *picker.answer.borrow_mut() = Some(fixture_snapshot().root);
        let initializer = Arc::new(FixtureInitializer::default());
        let controller =
            initializing_controller(&window, Rc::clone(&picker), Arc::clone(&initializer));
        let seen = record_view_selection(&window, &controller);
        controller.set_active_view(WorkspaceKind::Welcome);
        controller.choose_folder_to_initialize();
        assert_eq!(
            *initializer.initialized.lock().unwrap(),
            [fixture_snapshot().root]
        );
        assert!(window.get_sidebar().has_repository);
        assert_eq!(*seen.borrow(), [WorkspaceKind::History]);
        let recent = window.get_sidebar().recent;
        assert_eq!(slint::Model::row_count(&recent), 1);
        assert_eq!(picker.started_in.borrow()[0], None);
    }

    #[test]
    fn cancelling_the_initialize_chooser_does_nothing() {
        let window = window();
        let initializer = Arc::new(FixtureInitializer::default());
        let controller = initializing_controller(&window, Rc::default(), Arc::clone(&initializer));
        controller.set_active_view(WorkspaceKind::Welcome);
        controller.choose_folder_to_initialize();
        assert!(initializer.initialized.lock().unwrap().is_empty());
        assert!(!window.get_sidebar().has_repository);
        assert_eq!(controller.active_view(), WorkspaceKind::Welcome);
    }

    #[test]
    fn a_failed_initialization_shows_the_error() {
        let window = window();
        let picker = Rc::new(FakePicker::default());
        *picker.answer.borrow_mut() = Some(PathBuf::from("/locked/folder"));
        let initializer = Arc::new(FixtureInitializer {
            fail: true,
            ..FixtureInitializer::default()
        });
        let controller = initializing_controller(&window, picker, initializer);
        controller.choose_folder_to_initialize();
        let sidebar = window.get_sidebar();
        assert!(!sidebar.has_repository);
        assert_ne!(sidebar.error, crate::ui::RepositoryError::None);
        assert_eq!(sidebar.error_path, "/locked/folder");
    }

    #[test]
    fn initializing_starts_next_to_the_open_repository() {
        let window = window();
        let picker = Rc::new(FakePicker::default());
        let controller = initializing_controller(
            &window,
            Rc::clone(&picker),
            Arc::new(FixtureInitializer::default()),
        );
        controller.open(fixture_snapshot().root);
        controller.choose_folder_to_initialize();
        assert_eq!(
            picker.started_in.borrow()[0].as_deref(),
            fixture_snapshot().root.parent()
        );
    }

    #[test]
    fn opening_a_recent_repository_by_index() {
        let window = window();
        let recent = RecentRepositories::from_paths([fixture_snapshot().root]);
        let controller = controller(&window, Rc::default(), recent);
        controller.open_recent(5);
        assert!(!window.get_sidebar().has_repository);
        controller.open_recent(0);
        assert!(window.get_sidebar().has_repository);
    }

    #[test]
    fn selecting_rows_and_files_loads_details_and_diffs() {
        let window = window();
        let git = Arc::new(FixtureGit::default());
        let controller = RepositoryController::new(ControllerParts {
            services: services(Arc::clone(&git)),
            ..parts(&window)
        });
        controller.open(fixture_snapshot().root);
        controller.select_row(2);
        let detail = window.get_commit_detail();
        assert!(!detail.working_tree);
        assert_eq!(detail.sha, "5d02e7a");
        let rows = window.get_commits();
        assert!(slint::Model::row_data(&rows, 2).unwrap().selected);

        controller.select_file(1);
        assert_eq!(window.get_commit_detail().diff_path, "CHANGELOG.md");
        assert_eq!(
            git.diffs_requested
                .lock()
                .unwrap()
                .last()
                .map(String::as_str),
            Some("CHANGELOG.md")
        );
        // Out-of-range selections are ignored.
        controller.select_row(500);
        controller.select_file(500);
    }

    fn controller_with_clipboard(
        window: &MainWindow,
        clipboard: Arc<RecordingClipboard>,
    ) -> Rc<RepositoryController> {
        let controller = RepositoryController::new(ControllerParts {
            services: RepositoryServices {
                clipboard,
                ..services(Arc::new(FixtureGit::default()))
            },
            ..parts(window)
        });
        controller.open(fixture_snapshot().root);
        controller
    }

    #[test]
    fn copying_a_commit_row_writes_its_displayed_id() {
        let window = window();
        let clipboard = Arc::new(RecordingClipboard::default());
        let controller = controller_with_clipboard(&window, Arc::clone(&clipboard));
        controller.copy_commit_id(2);
        assert_eq!(*clipboard.written.lock().unwrap(), ["5d02e7a"]);
        // Copying does not change the selection.
        let rows = window.get_commits();
        assert!(!slint::Model::row_data(&rows, 2).unwrap().selected);
    }

    #[test]
    fn copying_the_full_id_writes_the_whole_commit_id() {
        let window = window();
        let clipboard = Arc::new(RecordingClipboard::default());
        let controller = controller_with_clipboard(&window, Arc::clone(&clipboard));
        let (full, short) = controller.commit_ids(2).unwrap();
        assert!(full.starts_with(&short));
        assert!(
            fixture_snapshot()
                .commits
                .iter()
                .any(|commit| commit.id == full)
        );
        controller.copy_full_commit_id(2);
        controller.copy_full_commit_id(0);
        controller.copy_full_commit_id(500);
        assert_eq!(*clipboard.written.lock().unwrap(), [full]);
    }

    #[test]
    fn copying_a_link_writes_the_commit_page_of_the_main_remote() {
        let window = window();
        let clipboard = Arc::new(RecordingClipboard::default());
        let controller = controller_with_clipboard(&window, Arc::clone(&clipboard));
        let (full, _) = controller.commit_ids(2).unwrap();
        controller.copy_commit_link(2);
        controller.copy_commit_link(0);
        controller.copy_commit_link(500);
        assert_eq!(
            *clipboard.written.lock().unwrap(),
            [format!("https://github.com/orbit/orbit-api/commit/{full}")]
        );
        assert!(
            slint::ComponentHandle::global::<crate::ui::HistoryBridge>(&window)
                .get_has_commit_links()
        );
    }

    #[test]
    fn bookmarks_are_shown_and_picked_through_the_controller() {
        let window = window();
        let clipboard = Arc::new(RecordingClipboard::default());
        let controller = controller_with_clipboard(&window, clipboard);
        let (id, _) = controller.commit_ids(2).unwrap();
        controller.set_bookmarks(cherry_git_domain::Bookmarks::from_entries([
            cherry_git_domain::Bookmark {
                name: "Good".into(),
                commit_id: id.clone(),
            },
        ]));
        assert_eq!(controller.bookmark_name(&id).as_deref(), Some("Good"));
        assert_eq!(controller.bookmark_name("nope"), None);
        assert_eq!(controller.bookmark_row(0).unwrap().commit_id, id);
        assert!(controller.bookmark_row(1).is_none());
        // Picking does nothing until a picker is set, then calls it.
        controller.pick_bookmark(0);
        let picked = Rc::new(RefCell::new(Vec::new()));
        let seen = Rc::clone(&picked);
        controller.set_bookmark_picker(Rc::new(move |index| seen.borrow_mut().push(index)));
        controller.pick_bookmark(3);
        assert_eq!(*picked.borrow(), [3]);
        let sections = window.get_sidebar().sections;
        assert!(
            slint::Model::iter(&sections)
                .any(|section| { section.kind == crate::ui::SidebarSectionKind::Bookmarks })
        );
    }

    #[test]
    fn copying_the_working_tree_or_a_missing_row_writes_nothing() {
        let window = window();
        let clipboard = Arc::new(RecordingClipboard::default());
        let controller = controller_with_clipboard(&window, Arc::clone(&clipboard));
        controller.copy_commit_id(0);
        controller.copy_commit_id(500);
        assert!(clipboard.written.lock().unwrap().is_empty());
    }

    #[test]
    fn copying_the_selection_writes_the_selected_commits_id() {
        let window = window();
        let clipboard = Arc::new(RecordingClipboard::default());
        let controller = controller_with_clipboard(&window, Arc::clone(&clipboard));
        controller.select_row(0);
        controller.copy_selected_commit_id();
        assert!(
            clipboard.written.lock().unwrap().is_empty(),
            "the uncommitted changes have no id"
        );
        controller.step_selection(2);
        controller.copy_selected_commit_id();
        assert_eq!(*clipboard.written.lock().unwrap(), ["5d02e7a"]);
        let rows = window.get_commits();
        assert!(slint::Model::row_data(&rows, 2).unwrap().selected);
        // At the top, stepping up changes nothing.
        controller.select_row(0);
        controller.step_selection(-1);
        let rows = window.get_commits();
        assert!(slint::Model::row_data(&rows, 0).unwrap().selected);
    }

    #[test]
    fn a_failing_clipboard_is_reported_not_fatal() {
        let window = window();
        let clipboard = Arc::new(RecordingClipboard {
            fail: true,
            ..RecordingClipboard::default()
        });
        let controller = controller_with_clipboard(&window, Arc::clone(&clipboard));
        controller.copy_commit_id(2);
        assert!(clipboard.written.lock().unwrap().is_empty());
    }

    fn parts(window: &MainWindow) -> ControllerParts {
        parts_with_services(window, services(Arc::new(FixtureGit::default())))
    }

    /// Controller parts for `window` with `services`, an inline worker, and
    /// a fixed clock.
    pub(crate) fn parts_with_services(
        window: &MainWindow,
        services: RepositoryServices,
    ) -> ControllerParts {
        ControllerParts {
            window: slint::ComponentHandle::as_weak(window),
            services,
            worker: Rc::new(RepositoryWorker::inline()),
            folder_picker: Rc::new(FakePicker::default()),
            spawn: immediate_spawner(),
            clock: Rc::new(|| SystemTime::UNIX_EPOCH),
            state: RepositoryState::default(),
            toolbar: Rc::new(RefCell::new(initial_toolbar())),
            title_bar: Rc::new(RefCell::new(initial_title_bar(ThemeMode::Dark))),
            avatars: no_avatars(),
        }
    }

    #[test]
    fn author_photos_fade_in_where_their_author_is_shown() {
        use crate::presenters::fixtures::{FIXTURE_HISTORY, FIXTURE_SELECTED_ROW, fixture_email};

        let window = window();
        // The fixture git always details the commit of this row.
        let author = FIXTURE_HISTORY[FIXTURE_SELECTED_ROW].author.to_owned();
        let author = &author;
        let email = fixture_email(author);
        let gravatar = avatar_tests::gravatar_with(&[email.as_str()]);
        let lookups = avatar_tests::QueuedSpawner::default();
        let avatars = avatar_tests::loader(&gravatar, lookups.spawner(), true);
        let controller = RepositoryController::new(ControllerParts {
            avatars: Rc::clone(&avatars),
            ..parts(&window)
        });
        controller.open(fixture_snapshot().root);
        controller.select_row(FIXTURE_SELECTED_ROW);
        let rows = window.get_commits();
        let has_photo = |index| slint::Model::row_data(&rows, index).unwrap().has_photo;
        assert!(
            !has_photo(FIXTURE_SELECTED_ROW),
            "initials until the photo arrives"
        );
        assert!(!window.get_commit_detail().has_photo);

        lookups.run_queued();
        let authors: Vec<String> = fixture_snapshot()
            .commits
            .iter()
            .map(|commit| commit.author.clone())
            .collect();
        for (index, commit_author) in authors.iter().enumerate() {
            assert_eq!(
                has_photo(index + 1),
                commit_author == author,
                "row {}",
                index + 1
            );
        }
        assert!(!has_photo(0), "the uncommitted changes have no author");
        assert!(
            window.get_commit_detail().has_photo,
            "the inspector shows the selected commit's author"
        );

        // Rows built later show known photos at once.
        controller.select_row(1);
        let rows = window.get_commits();
        assert!(
            slint::Model::row_data(&rows, FIXTURE_SELECTED_ROW)
                .unwrap()
                .has_photo
        );
        assert_eq!(gravatar.looked_up.lock().unwrap().len(), {
            let unique: std::collections::HashSet<_> = authors.iter().collect();
            unique.len()
        });
    }

    #[test]
    fn photos_are_not_shown_while_off() {
        let window = window();
        let author = &fixture_snapshot().commits[0].author;
        let email = crate::presenters::fixtures::fixture_email(author);
        let gravatar = avatar_tests::gravatar_with(&[email.as_str()]);
        let avatars = avatar_tests::loader(&gravatar, immediate_spawner(), false);
        let controller = RepositoryController::new(ControllerParts {
            avatars,
            ..parts(&window)
        });
        controller.open(fixture_snapshot().root);
        let rows = window.get_commits();
        assert!(!slint::Model::row_data(&rows, 1).unwrap().has_photo);
        assert!(gravatar.looked_up.lock().unwrap().is_empty());
    }

    #[test]
    fn rendering_keeps_panel_toggles_and_title_theme() {
        let window = window();
        let toolbar = Rc::new(RefCell::new(initial_toolbar()));
        toolbar.borrow_mut().agent_open = false;
        let title_bar = Rc::new(RefCell::new(initial_title_bar(ThemeMode::Light)));
        let controller = RepositoryController::new(ControllerParts {
            toolbar: Rc::clone(&toolbar),
            title_bar: Rc::clone(&title_bar),
            ..parts(&window)
        });
        controller.open(fixture_snapshot().root);
        assert!(!toolbar.borrow().agent_open);
        assert!(toolbar.borrow().repository_open);
        assert_eq!(title_bar.borrow().repo_name, "orbit-api");
        assert_eq!(title_bar.borrow().theme, ThemeMode::Light);
    }

    #[test]
    fn repository_listener_hears_the_open_repository() {
        let window = window();
        let controller = controller(
            &window,
            Rc::new(FakePicker::default()),
            RecentRepositories::default(),
        );
        let heard = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&heard);
        controller.set_repository_listener(Box::new(move |root| {
            sink.borrow_mut().push(root.map(Path::to_owned));
        }));
        controller.open(fixture_snapshot().root);
        let heard = heard.borrow();
        assert_eq!(heard.first(), Some(&None));
        assert_eq!(heard.last(), Some(&Some(fixture_snapshot().root)));
    }

    #[test]
    fn rendering_after_the_window_is_gone_does_nothing() {
        let window = window();
        let controller = RepositoryController::new(parts(&window));
        drop(window);
        controller.render();
    }
}
