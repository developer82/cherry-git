//! The sidebar's file tree: every file of the open repository's working
//! tree, files with uncommitted changes marked, and files opened in the
//! quick editor. Picking Files in the sidebar shows the tree in place of
//! the sidebar's sections; the main area keeps its screen.
//!
//! Thread ownership: the [`FileExplorerController`] lives on the UI thread
//! and is only used from Slint callbacks, timers, and futures run with the
//! injected local spawner. Listing runs on the repository worker; a result
//! for an older listing is ignored.
//!
//! The files are listed each time the tree is shown, and again while it
//! is shown when files change on disk or the repository reloads. Whether it
//! is shown is kept when another repository opens. Folder
//! expansion and the selection are kept across listings of the same
//! repository.
//!
//! Each row's context menu opens, cuts, copies, pastes, renames (in place),
//! trashes, and reveals entries, discards a file's changes, and hands a
//! file to the agent chat. Cut and Copy remember entries inside the app
//! (not on the system clipboard) until Paste; file changes run one at a
//! time on the repository worker, then the tree is listed again and the
//! repository reloads.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use cherry_git_application::{
    Clipboard, FileEntryError, LoadFileTree, LocateRemoteFile, ManageFileEntries, OpenFolder,
    PasteMode, PasteSource, RemoteFileUrlError,
};
use cherry_git_domain::{
    EntryNameProblem, FileTreeChange, FileTreeEntry, check_entry_name, entry_name,
    is_same_or_inside,
};

use crate::bindings::{apply_file_explorer, file_tree_action};
use crate::operation_controller::Confirmations;
use crate::presenters::{
    FileTreeInput, ancestor_folders, default_remote_branch, mark_file_tree_rows, parent_folder,
    present_file_tree,
};
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::toast_controller::ToastController;
use crate::ui::MainWindow;
use crate::view_models::{
    ConfirmKind, FileExplorerViewModel, FileTreeAction, FileTreeLoad, FileTreeRow, RemoteUrlDialog,
    ToastIcon, ToastMessage, ToastViewModel,
};

/// How long a collapsing folder's rows stay (hidden) before they are
/// removed: the disclosure animation (`Theme.disclosure-duration`) and a
/// little slack.
pub(crate) const COLLAPSE_DELAY: Duration = Duration::from_millis(220);

/// Application use cases behind the sidebar's file tree and the quick editor.
#[derive(Clone)]
pub struct FilesServices {
    /// Lists the working tree's files (repository worker).
    pub tree: LoadFileTree,
    /// Opens, saves, and highlights files in the editor.
    pub editor: crate::file_editor_controller::FileEditorServices,
    /// Renames, pastes, and trashes entries (repository worker).
    pub entries: ManageFileEntries,
    /// Copies paths to the system clipboard (repository worker).
    pub clipboard: Arc<dyn Clipboard>,
    /// Shows entries in the system file manager (repository worker).
    pub reveal: OpenFolder,
    /// Builds web addresses of entries on remote branches (repository
    /// worker).
    pub remote_file: LocateRemoteFile,
    /// Compares versions of files, and reads their history and blame
    /// (repository worker).
    pub view: crate::file_view_controller::FileViewServices,
}

/// Opens a repository file in the quick editor.
pub(crate) type OpenInEditor = Rc<dyn Fn(&str)>;

/// Reports that an entry moved from the first path to the second.
pub(crate) type EntryMoved = Rc<dyn Fn(&str, &str)>;

/// What the file tree asks of its neighbours (the editor, the Changes
/// screen, the agent chat).
#[derive(Clone)]
pub(crate) struct FileTreeLinks {
    /// Opens a file in the quick editor.
    pub open_in_editor: OpenInEditor,
    /// An entry moved from the first path to the second: editor tabs of
    /// files inside follow it.
    pub moved: EntryMoved,
    /// An entry was trashed: editor tabs of files inside without unsaved
    /// changes close.
    pub removed: Rc<dyn Fn(&str)>,
    /// Asks, then discards a file's uncommitted changes.
    pub discard: Rc<dyn Fn(&str)>,
}

/// A request for the agent chat from a file's context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FileAgentRequest {
    /// Pins the file (repository path) in the chat.
    AddContext(String),
    /// Starts a new chat about the file and asks `prompt`.
    Ask {
        /// Repository path.
        path: String,
        /// The question (translated in the UI).
        prompt: String,
    },
}

/// Hands file tree requests to the agent chat (set once it exists).
pub(crate) type FileAgentHook = Rc<dyn Fn(FileAgentRequest)>;

/// A request for the file view from an entry's context menu: `action` (one
/// of the "Open Changes", history, timeline, or "Open Remotely" items) on
/// entry `path`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FileViewRequest {
    /// The menu item.
    pub action: FileTreeAction,
    /// Repository path.
    pub path: String,
    /// Whether the entry is a folder.
    pub folder: bool,
    /// Whether the file has uncommitted changes.
    pub dirty: bool,
}

/// Hands file tree requests to the file view (set once it exists).
pub(crate) type FileViewHook = Rc<dyn Fn(FileViewRequest)>;

/// Entries remembered by Cut or Copy, waiting for Paste.
#[derive(Debug, Clone, PartialEq, Eq)]
struct FileClipboard {
    mode: PasteMode,
    sources: Vec<PasteSource>,
}

#[derive(Default)]
struct State {
    root: Option<PathBuf>,
    shown: bool,
    load: FileTreeLoad,
    entries: Vec<FileTreeEntry>,
    expanded: BTreeSet<String>,
    collapsing: BTreeSet<String>,
    selected: Option<String>,
    /// The rows shown (for mapping row indexes back to paths).
    rows: Vec<FileTreeRow>,
    generation: u64,
    /// What Paste pastes.
    clipboard: Option<FileClipboard>,
    /// The entry being renamed in place, and why the typed name is refused.
    renaming: Option<String>,
    rename_problem: Option<EntryNameProblem>,
    /// A file change (rename, paste, trash) is running.
    busy: bool,
    /// The "Copy Remote File URL From…" dialog, when open.
    remote_url_dialog: Option<RemoteUrlDialog>,
}

/// Construction parameters for [`FileExplorerController`].
pub(crate) struct FileExplorerParts {
    pub window: slint::Weak<MainWindow>,
    pub load: LoadFileTree,
    pub worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
    pub repository: Rc<RepositoryController>,
    pub entries: ManageFileEntries,
    pub clipboard: Arc<dyn Clipboard>,
    pub reveal: OpenFolder,
    pub remote_file: LocateRemoteFile,
    pub toasts: Rc<ToastController>,
    pub confirmations: Rc<Confirmations>,
    pub links: FileTreeLinks,
    /// Pause before a collapsed folder's rows are removed; zero removes
    /// them at once (tests).
    pub collapse_delay: Duration,
}

/// UI-thread handle of the sidebar's file tree; see the module documentation.
pub(crate) struct FileExplorerController {
    window: slint::Weak<MainWindow>,
    load: LoadFileTree,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    repository: Rc<RepositoryController>,
    entries: ManageFileEntries,
    clipboard: Arc<dyn Clipboard>,
    reveal: OpenFolder,
    remote_file: LocateRemoteFile,
    toasts: Rc<ToastController>,
    confirmations: Rc<Confirmations>,
    links: FileTreeLinks,
    agent: RefCell<Option<FileAgentHook>>,
    file_view: RefCell<Option<FileViewHook>>,
    collapse_delay: Duration,
    collapse_timer: slint::Timer,
    state: RefCell<State>,
}

impl FileExplorerController {
    pub(crate) fn new(parts: FileExplorerParts) -> Rc<Self> {
        Rc::new(Self {
            window: parts.window,
            load: parts.load,
            worker: parts.worker,
            spawn: parts.spawn,
            repository: parts.repository,
            entries: parts.entries,
            clipboard: parts.clipboard,
            reveal: parts.reveal,
            remote_file: parts.remote_file,
            toasts: parts.toasts,
            confirmations: parts.confirmations,
            links: parts.links,
            agent: RefCell::new(None),
            file_view: RefCell::new(None),
            collapse_delay: parts.collapse_delay,
            collapse_timer: slint::Timer::default(),
            state: RefCell::new(State::default()),
        })
    }

    /// Shows the tree in the sidebar (`show`) or the sections again.
    pub(crate) fn set_shown(self: &Rc<Self>, show: bool) {
        self.state.borrow_mut().shown = show;
        if show {
            self.list();
        } else {
            self.render();
        }
    }

    /// The open repository was (re)loaded.
    pub(crate) fn repository_opened(self: &Rc<Self>) {
        let root = self.repository.repository_root();
        {
            let mut state = self.state.borrow_mut();
            if state.root != root {
                *state = State {
                    root,
                    shown: state.shown,
                    generation: state.generation + 1,
                    ..State::default()
                };
            }
        }
        self.render();
        if self.state.borrow().shown {
            self.list();
        }
    }

    /// Files changed on disk.
    pub(crate) fn files_changed(self: &Rc<Self>) {
        if self.state.borrow().shown {
            self.list();
        }
    }

    /// Lists the files again (the refresh button, "Try again").
    pub(crate) fn refresh(self: &Rc<Self>) {
        self.list();
    }

    /// Row `index` was clicked: selects it; a folder also opens or closes.
    pub(crate) fn row_clicked(self: &Rc<Self>, index: usize) {
        let Some(row) = self.row(index) else { return };
        self.state.borrow_mut().selected = Some(row.path.clone());
        if row.folder {
            self.toggle(&row.path);
        } else {
            self.render();
        }
    }

    /// Row `index` was double-clicked (or Enter pressed on it): opens a
    /// file in the editor, or opens or closes a folder.
    pub(crate) fn row_activated(self: &Rc<Self>, index: usize) {
        let Some(row) = self.row(index) else { return };
        if row.folder {
            self.state.borrow_mut().selected = Some(row.path.clone());
            self.toggle(&row.path);
        } else {
            self.state.borrow_mut().selected = Some(row.path.clone());
            self.render();
            (self.links.open_in_editor)(&row.path);
        }
    }

    /// Moves the selection by `delta` rows.
    pub(crate) fn move_selection(&self, delta: isize) {
        let next = {
            let state = self.state.borrow();
            let visible: Vec<&FileTreeRow> = state.rows.iter().filter(|row| !row.hidden).collect();
            if visible.is_empty() {
                return;
            }
            let current = state
                .selected
                .as_ref()
                .and_then(|path| visible.iter().position(|row| &row.path == path));
            let next = match current {
                Some(current) => current.saturating_add_signed(delta).min(visible.len() - 1),
                None if delta < 0 => visible.len() - 1,
                None => 0,
            };
            visible[next].path.clone()
        };
        self.state.borrow_mut().selected = Some(next);
        self.render();
    }

    /// Right (`expand`) or Left on the selected row: opens or closes a
    /// folder; Left on a file or a closed folder selects its folder.
    pub(crate) fn expand_selected(self: &Rc<Self>, expand: bool) {
        let Some(selected) = self.state.borrow().selected.clone() else {
            return;
        };
        let Some(row) = self
            .state
            .borrow()
            .rows
            .iter()
            .find(|row| row.path == selected)
            .cloned()
        else {
            return;
        };
        if row.folder && row.expanded != expand {
            self.toggle(&row.path);
        } else if !expand && let Some(parent) = parent_folder(&row.path) {
            self.state.borrow_mut().selected = Some(parent.to_owned());
            self.render();
        }
    }

    /// Connects "AI: Add to context" and "AI: Explain changes" to the
    /// agent chat (created after the tree).
    pub(crate) fn set_agent(&self, hook: FileAgentHook) {
        *self.agent.borrow_mut() = Some(hook);
    }

    /// Connects the history, comparison, and "Open Remotely" items to the
    /// file view (created after the tree).
    pub(crate) fn set_file_view(&self, hook: FileViewHook) {
        *self.file_view.borrow_mut() = Some(hook);
    }

    /// Context menu item (or shortcut) `action` on row `index`; the row
    /// becomes the selected one.
    pub(crate) fn row_action(self: &Rc<Self>, action: FileTreeAction, index: usize) {
        let Some(row) = self.row(index) else { return };
        if action == FileTreeAction::Open {
            self.row_activated(index);
            return;
        }
        self.state.borrow_mut().selected = Some(row.path.clone());
        match action {
            FileTreeAction::Open => {}
            FileTreeAction::Cut => self.remember(PasteMode::Move, &row),
            FileTreeAction::Copy => self.remember(PasteMode::Copy, &row),
            FileTreeAction::Paste => self.paste_into(&row),
            FileTreeAction::CopyPath => {
                if let Some(path) = self.absolute(&row.path) {
                    self.copy_text(path.display().to_string());
                }
            }
            FileTreeAction::CopyRelativePath => self.copy_text(row.path.clone()),
            FileTreeAction::CopyRemoteUrl => self.copy_remote_url(&row, None),
            FileTreeAction::CopyRemoteUrlFrom => self.open_remote_url_dialog(&row),
            FileTreeAction::Rename => self.start_rename(&row),
            FileTreeAction::Delete => self.ask_trash(&row),
            FileTreeAction::Reveal => self.reveal(&row.path),
            FileTreeAction::Discard => {
                if discardable(&row) {
                    (self.links.discard)(&row.path);
                }
            }
            FileTreeAction::AddContext => {
                if !row.folder {
                    self.ask_agent(FileAgentRequest::AddContext(row.path.clone()));
                }
            }
            FileTreeAction::OpenChangesPrevious
            | FileTreeAction::OpenChangesRevision
            | FileTreeAction::OpenChangesRef
            | FileTreeAction::FileHistory
            | FileTreeAction::Timeline
            | FileTreeAction::OpenRemote
            | FileTreeAction::OpenRemoteFrom
            | FileTreeAction::OpenRemoteCommit => {
                let hook = self.file_view.borrow().clone();
                if let Some(hook) = hook {
                    hook(FileViewRequest {
                        action,
                        path: row.path.clone(),
                        folder: row.folder,
                        dirty: row.change.is_some() || row.changed_inside > 0,
                    });
                }
            }
        }
        self.render();
    }

    /// "AI: Explain changes" on row `index`: a new agent chat about the
    /// changed file asking `prompt`.
    pub(crate) fn ask_about_row(self: &Rc<Self>, index: usize, prompt: &str) {
        let Some(row) = self.row(index) else { return };
        if row.folder || row.change.is_none() {
            return;
        }
        self.state.borrow_mut().selected = Some(row.path.clone());
        self.render();
        self.ask_agent(FileAgentRequest::Ask {
            path: row.path,
            prompt: prompt.to_owned(),
        });
    }

    fn ask_agent(&self, request: FileAgentRequest) {
        let hook = self.agent.borrow().clone();
        if let Some(hook) = hook {
            hook(request);
        }
    }

    fn remember(&self, mode: PasteMode, row: &FileTreeRow) {
        self.state.borrow_mut().clipboard = Some(FileClipboard {
            mode,
            sources: vec![PasteSource {
                path: row.path.clone(),
                folder: row.folder,
            }],
        });
    }

    /// Pastes what Cut or Copy remembered into the row's folder (a file's
    /// own folder).
    fn paste_into(self: &Rc<Self>, row: &FileTreeRow) {
        let Some(clipboard) = self.state.borrow().clipboard.clone() else {
            return;
        };
        let folder = if row.folder {
            row.path.clone()
        } else {
            cherry_git_domain::parent_folder(&row.path).to_owned()
        };
        let entries = self.entries.clone();
        let sources = clipboard.sources.clone();
        let job_folder = folder.clone();
        let name = clipboard
            .sources
            .first()
            .map(|source| entry_name(&source.path).to_owned())
            .unwrap_or_default();
        self.change(
            move |root| entries.paste(root, &sources, &job_folder, clipboard.mode),
            move |this, result| match result {
                Ok(pasted) => {
                    {
                        let mut state = this.state.borrow_mut();
                        if clipboard.mode == PasteMode::Move {
                            state.clipboard = None;
                        }
                        if !folder.is_empty() {
                            state
                                .expanded
                                .extend(ancestor_folders(&format!("{folder}/x")));
                        }
                        state.selected = pasted.last().cloned();
                    }
                    if clipboard.mode == PasteMode::Move {
                        for (source, target) in clipboard.sources.iter().zip(&pasted) {
                            if source.path != *target {
                                (this.links.moved)(&source.path, target);
                            }
                        }
                    }
                }
                Err(FileEntryError::MoveIntoItself) => {
                    this.show_failure(ToastMessage::PasteIntoItself, &name);
                }
                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not paste in the file tree"
                    );
                    this.show_failure(ToastMessage::PasteFailed, &name);
                }
            },
        );
    }

    /// `path` (repository-relative) as an absolute path in the open
    /// repository.
    fn absolute(&self, path: &str) -> Option<PathBuf> {
        let root = self.state.borrow().root.clone()?;
        Some(path.split('/').fold(root, |path, part| path.join(part)))
    }

    /// Copies the web address of `row` on remote branch `branch`, or on the
    /// checked-out branch's upstream (`None`; without one, asks for a
    /// branch).
    fn copy_remote_url(self: &Rc<Self>, row: &FileTreeRow, branch: Option<String>) {
        let Some(root) = self.state.borrow().root.clone() else {
            return;
        };
        let locate = self.remote_file.clone();
        let clipboard = Arc::clone(&self.clipboard);
        let path = row.path.clone();
        let folder = row.folder;
        let result = self.worker.run(move || {
            let url = locate.execute(&root, &path, folder, branch.as_deref())?;
            if let Err(error) = clipboard.write_text(&url) {
                tracing::warn!(%error, "could not copy the remote file URL");
            }
            Ok::<_, RemoteFileUrlError>(())
        });
        let this = Rc::clone(self);
        let row = row.clone();
        (self.spawn)(Box::pin(async move {
            match result.await {
                Some(Ok(())) => {
                    this.toasts.show(
                        ToastViewModel::new(
                            ToastMessage::RemoteUrlCopied,
                            &row.name,
                            ToastIcon::Success,
                        ),
                        None,
                    );
                }
                Some(Err(RemoteFileUrlError::NoUpstream)) => this.open_remote_url_dialog(&row),
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not make the remote file URL"
                    );
                    this.show_failure(ToastMessage::RemoteUrlFailed, &row.name);
                }
                None => tracing::warn!("making the remote file URL did not finish"),
            }
        }));
    }

    /// Opens the dialog picking a remote branch for `row`'s web address.
    fn open_remote_url_dialog(&self, row: &FileTreeRow) {
        let Some((branches, head)) = self.repository.with_snapshot(|snapshot| {
            let snapshot = snapshot?;
            let branches: Vec<String> = snapshot
                .remote_branches
                .iter()
                .map(|branch| branch.name.clone())
                .collect();
            Some((branches, snapshot.head.branch_name().map(str::to_owned)))
        }) else {
            return;
        };
        if branches.is_empty() {
            return;
        }
        let selected = default_remote_branch(&branches, head.as_deref());
        self.state.borrow_mut().remote_url_dialog = Some(RemoteUrlDialog {
            path: row.path.clone(),
            folder: row.folder,
            branches,
            selected,
        });
        self.render();
    }

    /// The dialog's Copy: copies the web address on branch `index`.
    pub(crate) fn remote_url_confirmed(self: &Rc<Self>, index: usize) {
        let Some(dialog) = self.state.borrow_mut().remote_url_dialog.take() else {
            return;
        };
        self.render();
        let Some(branch) = dialog.branches.get(index).cloned() else {
            return;
        };
        let row = FileTreeRow {
            name: entry_name(&dialog.path).to_owned(),
            path: dialog.path,
            folder: dialog.folder,
            ..FileTreeRow::default()
        };
        self.copy_remote_url(&row, Some(branch));
    }

    /// The dialog's Cancel (or Escape).
    pub(crate) fn remote_url_cancelled(&self) {
        if self.state.borrow_mut().remote_url_dialog.take().is_some() {
            self.render();
        }
    }

    fn copy_text(&self, text: String) {
        let clipboard = Arc::clone(&self.clipboard);
        let written = self.worker.run(move || clipboard.write_text(&text));
        (self.spawn)(Box::pin(async move {
            match written.await {
                Some(Ok(())) => {}
                Some(Err(error)) => tracing::warn!(%error, "could not copy the path"),
                None => tracing::warn!("copying the path did not finish"),
            }
        }));
    }

    fn start_rename(&self, row: &FileTreeRow) {
        let mut state = self.state.borrow_mut();
        if state.busy {
            return;
        }
        state.renaming = Some(row.path.clone());
        state.rename_problem = None;
    }

    /// The name typed while renaming changed: checks it.
    pub(crate) fn rename_edited(&self, text: &str) {
        {
            let mut state = self.state.borrow_mut();
            if state.renaming.is_none() {
                return;
            }
            state.rename_problem = check_entry_name(text).err();
        }
        self.render();
    }

    /// Renaming ended: renames to `text` when `accept`ed, else cancels. A
    /// refused name keeps the field open with the problem shown.
    pub(crate) fn rename_finished(self: &Rc<Self>, text: &str, accept: bool) {
        let path = {
            let mut state = self.state.borrow_mut();
            if state.busy {
                return;
            }
            let Some(path) = state.renaming.clone() else {
                return;
            };
            if !accept {
                state.renaming = None;
                state.rename_problem = None;
                drop(state);
                self.render();
                return;
            }
            if let Err(problem) = check_entry_name(text) {
                state.rename_problem = Some(problem);
                drop(state);
                self.render();
                return;
            }
            path
        };
        let entries = self.entries.clone();
        let name = text.to_owned();
        let job_path = path.clone();
        self.change(
            move |root| entries.rename(root, &job_path, &name),
            move |this, result| match result {
                Ok(renamed) => {
                    let mut state = this.state.borrow_mut();
                    state.renaming = None;
                    state.rename_problem = None;
                    state.selected = Some(renamed.clone());
                    rename_paths(&mut state.expanded, &path, &renamed);
                    if let Some(clipboard) = &mut state.clipboard {
                        for source in &mut clipboard.sources {
                            if let Some(moved) = moved_path(&source.path, &path, &renamed) {
                                source.path = moved;
                            }
                        }
                    }
                    drop(state);
                    if renamed != path {
                        (this.links.moved)(&path, &renamed);
                    }
                }
                Err(FileEntryError::Name(problem)) => {
                    this.state.borrow_mut().rename_problem = Some(problem);
                }
                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not rename in the file tree"
                    );
                    {
                        let mut state = this.state.borrow_mut();
                        state.renaming = None;
                        state.rename_problem = None;
                    }
                    this.show_failure(ToastMessage::RenameFailed, entry_name(&path));
                }
            },
        );
    }

    /// Asks, then moves the row's entry to the system Trash.
    fn ask_trash(self: &Rc<Self>, row: &FileTreeRow) {
        let path = row.path.clone();
        let this = Rc::clone(self);
        self.confirmations.ask(
            ConfirmKind::TrashEntry {
                name: row.name.clone(),
                folder: row.folder,
            },
            Box::new(move || this.trash(path)),
        );
    }

    fn trash(self: &Rc<Self>, path: String) {
        let entries = self.entries.clone();
        let job_path = path.clone();
        self.change(
            move |root| entries.trash(root, &[job_path]),
            move |this, result| match result {
                Ok(()) => {
                    {
                        let mut state = this.state.borrow_mut();
                        if let Some(clipboard) = &mut state.clipboard {
                            clipboard
                                .sources
                                .retain(|source| !is_same_or_inside(&source.path, &path));
                            if clipboard.sources.is_empty() {
                                state.clipboard = None;
                            }
                        }
                        if state
                            .selected
                            .as_deref()
                            .is_some_and(|selected| is_same_or_inside(selected, &path))
                        {
                            state.selected = parent_folder(&path).map(str::to_owned);
                        }
                    }
                    (this.links.removed)(&path);
                }
                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not move to the Trash"
                    );
                    this.show_failure(ToastMessage::TrashFailed, entry_name(&path));
                }
            },
        );
    }

    fn reveal(&self, path: &str) {
        let Some(absolute) = self.absolute(path) else {
            return;
        };
        let reveal = self.reveal.clone();
        let job_path = absolute.clone();
        let result = self.worker.run(move || reveal.reveal(&job_path));
        let toasts = Rc::clone(&self.toasts);
        (self.spawn)(Box::pin(async move {
            if let Some(Err(error)) = result.await {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "could not reveal the file"
                );
                toasts.show(
                    ToastViewModel::new(
                        ToastMessage::FolderOpenFailed,
                        absolute.display().to_string(),
                        ToastIcon::Error,
                    )
                    .dismissable(),
                    None,
                );
            }
        }));
    }

    /// Runs a file change on the repository worker (one at a time), then
    /// `finish`es on the UI thread, lists the files again, and reloads the
    /// repository (the Changes screen and counts follow).
    fn change<T: Send + 'static>(
        self: &Rc<Self>,
        job: impl FnOnce(&Path) -> T + Send + 'static,
        finish: impl FnOnce(&Rc<Self>, T) + 'static,
    ) {
        let root = {
            let mut state = self.state.borrow_mut();
            let Some(root) = state.root.clone() else {
                return;
            };
            if state.busy {
                return;
            }
            state.busy = true;
            root
        };
        let job_root = root.clone();
        let result = self.worker.run(move || job(&job_root));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await;
            this.state.borrow_mut().busy = false;
            if this.state.borrow().root.as_ref() != Some(&root) {
                return;
            }
            match result {
                Some(result) => finish(&this, result),
                None => tracing::warn!("a file tree change did not finish"),
            }
            this.list();
            this.repository.reload();
        }));
    }

    fn show_failure(&self, message: ToastMessage, name: &str) {
        self.toasts.show(
            ToastViewModel::new(message, name, ToastIcon::Error).dismissable(),
            None,
        );
    }

    fn row(&self, index: usize) -> Option<FileTreeRow> {
        self.state
            .borrow()
            .rows
            .get(index)
            .filter(|row| !row.hidden)
            .cloned()
    }

    fn toggle(self: &Rc<Self>, folder: &str) {
        let collapsed = {
            let mut state = self.state.borrow_mut();
            if state.expanded.remove(folder) {
                state.collapsing.insert(folder.to_owned());
                true
            } else {
                state.collapsing.remove(folder);
                state.expanded.insert(folder.to_owned());
                false
            }
        };
        self.render();
        if collapsed {
            self.finish_collapse_later();
        }
    }

    /// Removes the rows of collapsed folders once they have closed up.
    fn finish_collapse_later(self: &Rc<Self>) {
        if self.collapse_delay.is_zero() {
            self.finish_collapse();
            return;
        }
        let weak = Rc::downgrade(self);
        self.collapse_timer.start(
            slint::TimerMode::SingleShot,
            self.collapse_delay,
            move || {
                if let Some(this) = weak.upgrade() {
                    this.finish_collapse();
                }
            },
        );
    }

    fn finish_collapse(&self) {
        self.state.borrow_mut().collapsing.clear();
        self.render();
    }

    fn list(self: &Rc<Self>) {
        let (root, generation) = {
            let mut state = self.state.borrow_mut();
            let Some(root) = state.root.clone() else {
                return;
            };
            state.generation += 1;
            if state.load != FileTreeLoad::Ready {
                state.load = FileTreeLoad::Loading;
            }
            (root, state.generation)
        };
        self.render();
        let load = self.load.clone();
        let job_root = root.clone();
        let result = self.worker.run(move || load.execute(&job_root));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else {
                return;
            };
            {
                let mut state = this.state.borrow_mut();
                if state.generation != generation || state.root.as_ref() != Some(&root) {
                    return;
                }
                match result {
                    Ok(entries) => {
                        state.load = if entries.is_empty() {
                            FileTreeLoad::Empty
                        } else {
                            FileTreeLoad::Ready
                        };
                        state.entries = entries;
                    }
                    Err(error) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "could not list the repository's files"
                        );
                        state.load = FileTreeLoad::Failed;
                        state.entries.clear();
                    }
                }
            }
            this.render();
        }));
    }

    fn render(&self) {
        let view = {
            let mut state = self.state.borrow_mut();
            let mut rows = present_file_tree(&FileTreeInput {
                entries: &state.entries,
                expanded: &state.expanded,
                collapsing: &state.collapsing,
                selected: state.selected.as_deref(),
            });
            // The renamed entry is gone (changed on disk): stop renaming.
            if state.renaming.as_ref().is_some_and(|renaming| {
                state.load == FileTreeLoad::Ready && !rows.iter().any(|row| &row.path == renaming)
            }) {
                state.renaming = None;
                state.rename_problem = None;
            }
            let cut: Vec<String> = state
                .clipboard
                .iter()
                .filter(|clipboard| clipboard.mode == PasteMode::Move)
                .flat_map(|clipboard| clipboard.sources.iter().map(|source| source.path.clone()))
                .collect();
            mark_file_tree_rows(&mut rows, &cut, state.renaming.as_deref());
            let selected_index = rows.iter().position(|row| row.selected);
            let view = FileExplorerViewModel {
                shown: state.shown,
                load: state.load,
                file_count: state.entries.len(),
                changed_count: state
                    .entries
                    .iter()
                    .filter(|entry| entry.change.is_some())
                    .count(),
                selected_index,
                rows,
                can_paste: state.clipboard.is_some(),
                renaming: state.renaming.is_some(),
                has_remote_branches: self.repository.with_snapshot(|snapshot| {
                    snapshot.is_some_and(|snapshot| !snapshot.remote_branches.is_empty())
                }),
                has_remote: self.repository.with_snapshot(|snapshot| {
                    snapshot.is_some_and(|snapshot| snapshot.remote_url.is_some())
                }),
                has_commits: self.repository.with_snapshot(|snapshot| {
                    snapshot.is_some_and(|snapshot| snapshot.head_commit.is_some())
                }),
                remote_url_dialog: state.remote_url_dialog.clone(),
                rename_problem: state.rename_problem,
            };
            state.rows.clone_from(&view.rows);
            view
        };
        if let Some(window) = self.window.upgrade() {
            apply_file_explorer(&window, &view);
        }
    }
}

/// Connects the sidebar's file tree's intents to `explorer`, and keeps it
/// following the repository `repository` opens.
pub(crate) fn wire_file_explorer(
    window: &MainWindow,
    explorer: &Rc<FileExplorerController>,
    repository: &Rc<RepositoryController>,
) {
    use slint::ComponentHandle;

    use crate::ui::FileExplorerBridge;
    let opened = Rc::downgrade(explorer);
    repository.add_opened_listener(Box::new(move || {
        if let Some(explorer) = opened.upgrade() {
            explorer.repository_opened();
        }
    }));
    let bridge = window.global::<FileExplorerBridge>();
    let controller = Rc::clone(explorer);
    bridge.on_row_clicked(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.row_clicked(index);
        }
    });
    let controller = Rc::clone(explorer);
    bridge.on_row_activated(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.row_activated(index);
        }
    });
    let controller = Rc::clone(explorer);
    bridge.on_move_selection(move |delta| {
        controller.move_selection(isize::try_from(delta).unwrap_or_default());
    });
    let controller = Rc::clone(explorer);
    bridge.on_expand_selected(move |expand| controller.expand_selected(expand));
    let controller = Rc::clone(explorer);
    bridge.on_row_action(move |action, index| {
        if let Ok(index) = usize::try_from(index) {
            controller.row_action(file_tree_action(action), index);
        }
    });
    let controller = Rc::clone(explorer);
    bridge.on_ask_agent(move |index, prompt| {
        if let Ok(index) = usize::try_from(index) {
            controller.ask_about_row(index, &prompt);
        }
    });
    let controller = Rc::clone(explorer);
    bridge.on_remote_url_confirmed(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.remote_url_confirmed(index);
        }
    });
    let controller = Rc::clone(explorer);
    bridge.on_remote_url_cancelled(move || controller.remote_url_cancelled());
    let controller = Rc::clone(explorer);
    bridge.on_rename_edited(move |text| controller.rename_edited(&text));
    let controller = Rc::clone(explorer);
    bridge.on_rename_finished(move |text, accept| controller.rename_finished(&text, accept));
    let controller = Rc::clone(explorer);
    bridge.on_refresh(move || controller.refresh());
    let controller = Rc::clone(explorer);
    bridge.on_show_requested(move |show| controller.set_shown(show));
}

/// Whether the row is a file whose changes can be discarded (changed, not
/// conflicted: conflicts are resolved, not discarded).
fn discardable(row: &FileTreeRow) -> bool {
    !row.folder
        && row
            .change
            .is_some_and(|change| change != FileTreeChange::Conflicted)
}

/// `path` after the entry `from` was renamed to `to`, or `None` when it is
/// not `from` or inside it.
fn moved_path(path: &str, from: &str, to: &str) -> Option<String> {
    is_same_or_inside(path, from).then(|| format!("{to}{}", &path[from.len()..]))
}

/// Renames `from` (and folders inside it) to `to` in a set of folder paths.
fn rename_paths(paths: &mut BTreeSet<String>, from: &str, to: &str) {
    let moved: Vec<String> = paths
        .iter()
        .filter(|path| is_same_or_inside(path, from))
        .cloned()
        .collect();
    for path in moved {
        paths.remove(&path);
        if let Some(renamed) = moved_path(&path, from, to) {
            paths.insert(renamed);
        }
    }
}

#[cfg(test)]
mod tests;
