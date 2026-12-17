//! The file view: comparing two versions of a file ("Open Changes"), a
//! file's or folder's history with its Diff, File, and Blame views, and a
//! file's timeline; plus the picker dialog for revisions, branches, and
//! tags, and opening files on their remote ("Open Remotely").
//!
//! Thread ownership: the [`FileViewController`] lives on the UI thread and
//! is only used from Slint callbacks and futures run with the injected
//! local spawner. git and the file system are read on the repository
//! worker thread; results come back as futures, so no lock is held across
//! work or UI updates. Each load carries a generation number (one for what
//! the view shows, one for the selected commit's detail, one for the
//! picker); a late result for an older one is ignored, and a running
//! history or blame read is cancelled when it is replaced.
//!
//! Whether the file has uncommitted changes is read from git with every
//! load, so the "Uncommitted changes" row follows commits and edits.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use cherry_git_application::{
    CancellationToken, CodeContent, CodeDocument, CodeSurfaceEvent, CompareFile, FILE_HISTORY_PAGE,
    FileHistoryError, LoadChangeDetails, LoadFileBlame, LoadFileDiff, LoadFileHistory,
    LocateRemoteFile, OpenLink, ReadFileVersion, RemoteFileTarget, RemoteFileUrlError, WallClock,
};
use cherry_git_domain::{
    BlameLine, ChangeKind, ChangeTarget, DiffLayout, DiffLine, DiffViewPreference, FileChange,
    FileComparison, FileHistoryEntry, FileHistoryPreference, FileHistoryView, FileSide,
    TimelineRange, is_media_path, previous_revision,
};
use slint::ComponentHandle;

use crate::bindings::{apply_file_view, history_view_from_slint, timeline_range_from_slint};
use crate::code_surface_controller::{CodeSurfaceController, DiffOrigin, DiffSpec, ShownDiff};
use crate::file_explorer_controller::FileViewRequest;
use crate::presenters::commit_detail::present_diff_line;
use crate::presenters::split_diff::side_by_side;
use crate::presenters::{
    PickerChoice, blame_labels, blame_rows, commit_choices, first_pickable, folder_files,
    history_row_of, history_rows, inside_folder, numbered_lines, picker_items, side_label,
    timeline_view,
};
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::toast_controller::ToastController;
use crate::ui::{CodePane, FileViewBridge, MainWindow};
use crate::view_models::{
    FileTreeAction, FileViewLoad, FileViewMode, FileViewProblem, FileViewViewModel, PickerKind,
    PickerSection, PickerView, ToastIcon, ToastMessage, ToastViewModel,
};

#[cfg(test)]
mod tests;

/// Application use cases behind the file view. They block on git or the
/// file system, so they only run on the repository worker.
#[derive(Clone)]
pub struct FileViewServices {
    /// Lists the commits that changed a file or folder.
    pub history: LoadFileHistory,
    /// Compares two versions of a file.
    pub compare: CompareFile,
    /// Reads one version of a file.
    pub read: ReadFileVersion,
    /// Blames a version of a file.
    pub blame: LoadFileBlame,
    /// Lists a commit's (or the working tree's) changed files.
    pub details: LoadChangeDetails,
    /// Reads one changed file's diff (folder history).
    pub diff: LoadFileDiff,
    /// Builds web addresses of files on the remote.
    pub remote_file: LocateRemoteFile,
    /// Opens web addresses in the browser.
    pub open_link: OpenLink,
    /// The current time (the timeline's end).
    pub clock: Arc<dyn WallClock>,
}

/// Saves the history view and timeline range the user picked.
pub(crate) type PreferenceChanged = Rc<dyn Fn(FileHistoryPreference)>;

/// What a picker entry does when confirmed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PickTarget {
    /// Shows this comparison.
    Compare(FileComparison),
    /// Opens the entry's web page there.
    Remote(RemoteFileTarget),
}

/// The open picker.
struct Picker {
    kind: PickerKind,
    path: String,
    folder: bool,
    loading: bool,
    choices: Vec<PickerChoice>,
    targets: Vec<PickTarget>,
    filter: String,
    /// The file's history (commit pickers), handed to the view.
    history: Vec<FileHistoryEntry>,
}

/// What to do once the history is read.
#[derive(Debug, Clone, PartialEq, Eq)]
enum AfterHistory {
    /// Compare the file with its previous version.
    Previous,
    /// Show the history, selecting the commit with this id (or the first
    /// row).
    History(Option<String>),
    /// Show the timeline.
    Timeline,
    /// Keep the comparison; the history only titles its sides.
    Compare,
}

/// What is shown. UI thread only.
#[derive(Default)]
struct State {
    root: Option<PathBuf>,
    open: bool,
    mode: FileViewMode,
    path: String,
    folder: bool,
    /// The file (or something in the folder) has uncommitted changes.
    dirty: bool,
    load: FileViewLoad,
    problem: FileViewProblem,
    comparison: Option<FileComparison>,
    /// The diff shown (comparison, or the selected commit's).
    diff: Vec<DiffLine>,
    /// Raised each time `diff` is read.
    diff_version: u64,
    history: Vec<FileHistoryEntry>,
    /// Pages of history read.
    pages: usize,
    has_more: bool,
    loading_more: bool,
    /// Selected history row (the uncommitted row first when dirty).
    selected: Option<usize>,
    detail_load: FileViewLoad,
    detail_problem: FileViewProblem,
    /// Folder history: the selected commit's files inside the folder.
    folder_files: Vec<FileChange>,
    folder_selected: Option<usize>,
    /// The File view's text.
    file_text: Option<String>,
    blame: Vec<BlameLine>,
    preference: FileHistoryPreference,
    diff_view: DiffViewPreference,
    picker: Option<Picker>,
    generation: u64,
    detail_generation: u64,
    picker_generation: u64,
    cancel: Option<CancellationToken>,
    detail_cancel: Option<CancellationToken>,
}

impl State {
    /// The commit of history row `row`, or `None` for the uncommitted row.
    fn entry(&self, row: usize) -> Option<&FileHistoryEntry> {
        let index = row.checked_sub(usize::from(self.dirty))?;
        self.history.get(index)
    }

    fn uncommitted(&self, row: usize) -> bool {
        self.dirty && row == 0
    }

    fn row_count(&self) -> usize {
        self.history.len() + usize::from(self.dirty)
    }

    fn clear_detail(&mut self) {
        self.detail_generation += 1;
        if let Some(cancel) = self.detail_cancel.take() {
            cancel.cancel();
        }
        self.detail_load = FileViewLoad::Idle;
        self.detail_problem = FileViewProblem::None;
        self.diff.clear();
        self.folder_files.clear();
        self.folder_selected = None;
        self.file_text = None;
        self.blame.clear();
    }
}

/// Construction parameters for [`FileViewController`].
pub(crate) struct FileViewParts {
    pub window: slint::Weak<MainWindow>,
    pub services: FileViewServices,
    pub worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
    pub repository: Rc<RepositoryController>,
    pub toasts: Rc<ToastController>,
    /// The saved history view and timeline range.
    pub preference: FileHistoryPreference,
    /// Saves them when the user picks others.
    pub preference_changed: PreferenceChanged,
}

/// UI-thread handle of the file view; see the module documentation.
pub(crate) struct FileViewController {
    window: slint::Weak<MainWindow>,
    services: FileViewServices,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    repository: Rc<RepositoryController>,
    toasts: Rc<ToastController>,
    preference_changed: PreferenceChanged,
    state: RefCell<State>,
    /// The embedded code editor, where there is one.
    code: RefCell<Option<Rc<CodeSurfaceController>>>,
    /// The detail generation whose file or blame it was given.
    code_shown: Cell<Option<u64>>,
}

/// What the embedded code editor shows for the file view.
enum ShownCode {
    /// What it shows already.
    Keep,
    Diff(ShownDiff),
    /// A file or blame, with the detail generation it was read for.
    Content(u64, Box<CodeContent>),
}

/// The comparison showing what history row `row` changed: the commit
/// against its parent (following a rename), or the working file against
/// the last commit for the uncommitted row.
fn row_comparison(state: &State, row: usize) -> Option<FileComparison> {
    if state.uncommitted(row) {
        let left = state
            .history
            .first()
            .map(|last| FileSide::commit(last.id.as_str(), last.path.as_str()));
        return Some(FileComparison {
            left,
            right: FileSide::working(state.path.as_str()),
        });
    }
    let entry = state.entry(row)?;
    let left = (entry.change != ChangeKind::Added).then(|| {
        FileSide::commit(
            format!("{}^", entry.id),
            entry.old_path.as_deref().unwrap_or(&entry.path),
        )
    });
    Some(FileComparison {
        left,
        right: FileSide::commit(entry.id.as_str(), entry.path.as_str()),
    })
}

/// The version of the file history row `row` shows (File and Blame).
fn row_side(state: &State, row: usize) -> Option<FileSide> {
    if state.uncommitted(row) {
        return Some(FileSide::working(state.path.as_str()));
    }
    let entry = state.entry(row)?;
    Some(FileSide::commit(entry.id.as_str(), entry.path.as_str()))
}

/// Why a version cannot be shown.
fn problem_of(error: &FileHistoryError) -> FileViewProblem {
    match error {
        FileHistoryError::NotText(_) => FileViewProblem::NotText,
        FileHistoryError::Missing => FileViewProblem::Missing,
        FileHistoryError::Git(_)
        | FileHistoryError::Files(_)
        | FileHistoryError::BadRevision(_) => FileViewProblem::Failed,
    }
}

/// The changes target of history row `row` (folder history).
fn row_target(state: &State, row: usize) -> Option<ChangeTarget> {
    if state.uncommitted(row) {
        return Some(ChangeTarget::WorkingTree);
    }
    state
        .entry(row)
        .map(|entry| ChangeTarget::Commit(entry.id.clone()))
}

/// Whether `path` (a folder when `folder`) is among the working tree's
/// changed files.
fn is_dirty(files: &[FileChange], path: &str, folder: bool) -> bool {
    if folder {
        return inside_folder(files, path).next().is_some();
    }
    files
        .iter()
        .any(|file| file.path == path || file.old_path.as_deref() == Some(path))
}

impl FileViewController {
    pub(crate) fn new(parts: FileViewParts) -> Rc<Self> {
        Rc::new(Self {
            window: parts.window,
            services: parts.services,
            worker: parts.worker,
            spawn: parts.spawn,
            repository: parts.repository,
            toasts: parts.toasts,
            preference_changed: parts.preference_changed,
            state: RefCell::new(State {
                preference: parts.preference,
                ..State::default()
            }),
            code: RefCell::default(),
            code_shown: Cell::new(None),
        })
    }

    /// Shows comparisons, files, and blames in the embedded code editor.
    pub(crate) fn set_code(self: &Rc<Self>, code: Rc<CodeSurfaceController>) {
        let weak = Rc::downgrade(self);
        code.listen(
            CodePane::File,
            Rc::new(move |event| {
                if let (CodeSurfaceEvent::BlameRow(row), Some(this)) = (event, weak.upgrade()) {
                    this.select_row(*row);
                }
            }),
        );
        *self.code.borrow_mut() = Some(code);
    }

    /// Gives the embedded code editor what the view shows.
    fn show_code(&self) {
        let Some(code) = self.code.borrow().clone() else {
            return;
        };
        let shown = self.shown_code(&code);
        match shown {
            ShownCode::Keep => {}
            ShownCode::Diff(diff) => {
                self.code_shown.set(None);
                code.show_diff(CodePane::File, diff);
            }
            ShownCode::Content(generation, content) => {
                self.code_shown.set(Some(generation));
                code.show(CodePane::File, Some(*content));
            }
        }
    }

    fn shown_code(&self, code: &CodeSurfaceController) -> ShownCode {
        let state = self.state.borrow();
        let nothing = ShownCode::Diff(ShownDiff::Nothing);
        let (true, Some(root)) = (state.open, state.root.as_ref()) else {
            return nothing;
        };
        let (load, problem) = match state.mode {
            FileViewMode::Compare => (state.load, state.problem),
            FileViewMode::History => (state.detail_load, state.detail_problem),
            FileViewMode::Timeline => return nothing,
        };
        let spec = |origin: DiffOrigin, path: &str| {
            let has_lines = load == FileViewLoad::Ready && !state.diff.is_empty();
            if !has_lines && !is_media_path(path) {
                return ShownCode::Diff(ShownDiff::Nothing);
            }
            ShownCode::Diff(ShownDiff::Ready(Box::new(DiffSpec {
                root: root.clone(),
                origin,
                path: path.to_owned(),
                version: state.diff_version,
                has_lines,
                view: state.diff_view,
                hunks: Vec::new(),
                actions: Vec::new(),
                guide_column: None,
                trailing_whitespace: Vec::new(),
            })))
        };
        match load {
            FileViewLoad::Ready => {}
            // Not text, but perhaps an image or video.
            FileViewLoad::Failed if problem == FileViewProblem::NotText => {}
            FileViewLoad::Loading => return ShownCode::Keep,
            _ => return nothing,
        }
        if state.mode == FileViewMode::Compare {
            return match &state.comparison {
                Some(comparison) => spec(
                    DiffOrigin::Compared(comparison.clone()),
                    &comparison.right.path,
                ),
                None => nothing,
            };
        }
        let Some(row) = state.selected else {
            return nothing;
        };
        if state.folder {
            let file = state
                .folder_selected
                .and_then(|index| state.folder_files.get(index));
            return match (row_target(&state, row), file) {
                (Some(target), Some(file)) => spec(DiffOrigin::Target(target), &file.path),
                _ => nothing,
            };
        }
        if state.preference.view == FileHistoryView::Diff {
            return match row_comparison(&state, row) {
                Some(comparison) => {
                    let path = comparison.right.path.clone();
                    spec(DiffOrigin::Compared(comparison), &path)
                }
                None => nothing,
            };
        }
        let generation = state.detail_generation;
        if self.code_shown.get() == Some(generation) {
            return ShownCode::Keep;
        }
        let Some(side) = row_side(&state, row) else {
            return nothing;
        };
        if load == FileViewLoad::Failed {
            let path = side.path.clone();
            return spec(DiffOrigin::File(side), &path);
        }
        let document = |text: String| CodeDocument {
            // Named after the version, so the same one keeps its place.
            key: format!("version:{side:?}"),
            revision: generation,
            path: side.path.clone(),
            text,
            read_only: true,
        };
        let content = if state.preference.view == FileHistoryView::File {
            match &state.file_text {
                Some(text) => CodeContent::Document(document(text.clone())),
                None => return nothing,
            }
        } else {
            let rows = blame_rows(&state.blame, &state.history, state.dirty);
            let text: Vec<&str> = rows.iter().map(|row| row.text.as_str()).collect();
            CodeContent::Blame(
                document(text.join("\n")),
                blame_labels(&rows, &code.not_committed()),
            )
        };
        ShownCode::Content(generation, Box::new(content))
    }

    /// A file tree context menu item for the file view.
    pub(crate) fn request(self: &Rc<Self>, request: FileViewRequest) {
        let FileViewRequest {
            action,
            path,
            folder,
            dirty,
        } = request;
        match action {
            FileTreeAction::OpenChangesPrevious if !folder => {
                self.begin(FileViewMode::Compare, &path, false, dirty);
                self.load_history(AfterHistory::Previous);
            }
            FileTreeAction::OpenChangesRevision if !folder => {
                self.open_picker(PickerKind::Commits, &path, false);
            }
            FileTreeAction::OpenChangesRef if !folder => {
                self.open_picker(PickerKind::Refs, &path, false);
            }
            FileTreeAction::FileHistory => {
                self.begin(FileViewMode::History, &path, folder, dirty);
                self.load_history(AfterHistory::History(None));
            }
            FileTreeAction::Timeline if !folder => {
                self.begin(FileViewMode::Timeline, &path, false, dirty);
                self.load_history(AfterHistory::Timeline);
            }
            FileTreeAction::OpenRemote => {
                self.open_remote(&path, folder, RemoteFileTarget::Upstream);
            }
            FileTreeAction::OpenRemoteFrom => self.open_picker(PickerKind::Remote, &path, folder),
            FileTreeAction::OpenRemoteCommit => {
                let head = self
                    .repository
                    .with_snapshot(|snapshot| snapshot.and_then(|s| s.head_commit.clone()));
                if let Some(head) = head {
                    self.open_remote(&path, folder, RemoteFileTarget::Commit(head));
                }
            }
            _ => {}
        }
    }

    /// Shows the view in `mode` for `path`, empty, until its content loads.
    fn begin(&self, mode: FileViewMode, path: &str, folder: bool, dirty: bool) {
        let mut state = self.state.borrow_mut();
        if let Some(cancel) = state.cancel.take() {
            cancel.cancel();
        }
        state.clear_detail();
        state.generation += 1;
        state.root = self.repository.repository_root();
        state.open = true;
        state.mode = mode;
        path.clone_into(&mut state.path);
        state.folder = folder;
        state.dirty = dirty;
        state.load = FileViewLoad::Loading;
        state.problem = FileViewProblem::None;
        state.comparison = None;
        state.history.clear();
        state.pages = 0;
        state.has_more = false;
        state.loading_more = false;
        state.selected = None;
    }

    /// Reads the first page of history (and whether the file is dirty),
    /// then does `after`.
    fn load_history(self: &Rc<Self>, after: AfterHistory) {
        let (root, path, folder, generation, cancel) = {
            let mut state = self.state.borrow_mut();
            let Some(root) = state.root.clone() else {
                return;
            };
            if let Some(cancel) = state.cancel.take() {
                cancel.cancel();
            }
            let cancel = CancellationToken::new();
            state.cancel = Some(cancel.clone());
            state.load = FileViewLoad::Loading;
            state.problem = FileViewProblem::None;
            (
                root,
                state.path.clone(),
                state.folder,
                state.generation,
                cancel,
            )
        };
        self.render();
        let history = self.services.history.clone();
        let details = self.services.details.clone();
        let result = self.worker.run(move || {
            let dirty = details
                .execute(&root, &ChangeTarget::WorkingTree)
                .ok()
                .map(|changes| is_dirty(&changes.files, &path, folder));
            history
                .execute(&root, &path, folder, 0, &cancel)
                .map(|entries| (entries, dirty))
        });
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else { return };
            {
                let mut state = this.state.borrow_mut();
                if state.generation != generation {
                    return;
                }
                state.cancel = None;
                match result {
                    Ok((entries, dirty)) => {
                        if let Some(dirty) = dirty {
                            state.dirty = dirty;
                        }
                        state.has_more = entries.len() >= FILE_HISTORY_PAGE;
                        state.pages = 1;
                        state.history = entries;
                    }
                    Err(error) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "could not read the file history"
                        );
                        state.load = FileViewLoad::Failed;
                        state.problem = problem_of(&error);
                        drop(state);
                        this.render();
                        return;
                    }
                }
            }
            this.after_history(after);
        }));
    }

    fn after_history(self: &Rc<Self>, after: AfterHistory) {
        match after {
            AfterHistory::Previous => {
                let comparison = {
                    let mut state = self.state.borrow_mut();
                    let comparison = previous_revision(&state.path, state.dirty, &state.history);
                    state.comparison.clone_from(&comparison);
                    if comparison.is_none() {
                        state.load = FileViewLoad::Empty;
                    }
                    comparison
                };
                if comparison.is_some() {
                    self.compare();
                } else {
                    self.render();
                }
            }
            AfterHistory::Compare => self.render(),
            AfterHistory::Timeline => {
                {
                    let mut state = self.state.borrow_mut();
                    state.load = if state.history.is_empty() {
                        FileViewLoad::Empty
                    } else {
                        FileViewLoad::Ready
                    };
                }
                self.render();
            }
            AfterHistory::History(select) => {
                let row = {
                    let mut state = self.state.borrow_mut();
                    let row = select
                        .and_then(|id| history_row_of(&state.history, state.dirty, &id))
                        .or_else(|| (state.row_count() > 0).then_some(0));
                    state.load = if row.is_some() {
                        FileViewLoad::Ready
                    } else {
                        FileViewLoad::Empty
                    };
                    row
                };
                match row {
                    Some(row) => self.select_row(row),
                    None => self.render(),
                }
            }
        }
    }

    /// Compares the two sides of the comparison shown.
    fn compare(self: &Rc<Self>) {
        let (root, comparison, generation, context) = {
            let mut state = self.state.borrow_mut();
            let (Some(root), Some(comparison)) = (state.root.clone(), state.comparison.clone())
            else {
                return;
            };
            state.load = FileViewLoad::Loading;
            state.problem = FileViewProblem::None;
            (root, comparison, state.generation, state.diff_view.context)
        };
        self.render();
        let compare = self.services.compare.clone();
        let result = self
            .worker
            .run(move || compare.execute(&root, &comparison, context));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else { return };
            {
                let mut state = this.state.borrow_mut();
                if state.generation != generation || state.mode != FileViewMode::Compare {
                    return;
                }
                match result {
                    Ok(diff) => {
                        state.load = if diff.is_empty() {
                            FileViewLoad::Empty
                        } else {
                            FileViewLoad::Ready
                        };
                        state.diff = diff;
                        state.diff_version += 1;
                    }
                    Err(error) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "could not compare the file"
                        );
                        state.load = FileViewLoad::Failed;
                        state.problem = problem_of(&error);
                        state.diff.clear();
                        state.diff_version += 1;
                    }
                }
            }
            this.render();
        }));
    }

    /// Selects history row `row` and reads what the chosen view shows.
    pub(crate) fn select_row(self: &Rc<Self>, row: usize) {
        {
            let mut state = self.state.borrow_mut();
            if row >= state.row_count() {
                return;
            }
            state.clear_detail();
            state.selected = Some(row);
        }
        self.load_detail();
    }

    /// Reads the selected commit's diff, file, or blame.
    fn load_detail(self: &Rc<Self>) {
        let job = {
            let mut state = self.state.borrow_mut();
            let (Some(root), Some(row)) = (state.root.clone(), state.selected) else {
                return;
            };
            state.detail_generation += 1;
            state.detail_load = FileViewLoad::Loading;
            state.detail_problem = FileViewProblem::None;
            let job = if state.folder {
                row_target(&state, row).map(DetailJob::Folder)
            } else {
                match state.preference.view {
                    FileHistoryView::Diff => row_comparison(&state, row).map(DetailJob::Diff),
                    FileHistoryView::File => row_side(&state, row).map(DetailJob::File),
                    FileHistoryView::Blame => row_side(&state, row).map(DetailJob::Blame),
                }
            };
            job.map(|job| {
                let cancel = CancellationToken::new();
                state.detail_cancel = Some(cancel.clone());
                (
                    root,
                    job,
                    state.path.clone(),
                    state.diff_view.context,
                    state.detail_generation,
                    cancel,
                )
            })
        };
        self.render();
        let Some((root, job, path, context, generation, cancel)) = job else {
            return;
        };
        let services = self.services.clone();
        let result = self.worker.run(move || match job {
            DetailJob::Diff(comparison) => services
                .compare
                .execute(&root, &comparison, context)
                .map(Detail::Diff),
            DetailJob::File(side) => services.read.execute(&root, &side).map(Detail::File),
            DetailJob::Blame(side) => services
                .blame
                .execute(&root, &side, &cancel)
                .map(Detail::Blame),
            DetailJob::Folder(target) => {
                let details = services
                    .details
                    .execute(&root, &target)
                    .map_err(|_| FileHistoryError::Missing)?;
                let files: Vec<FileChange> =
                    inside_folder(&details.files, &path).cloned().collect();
                let diff = match files.first() {
                    Some(file) => services
                        .diff
                        .execute(&root, &target, &file.path, context)
                        .map_err(|_| FileHistoryError::Missing)?,
                    None => Vec::new(),
                };
                Ok(Detail::Folder(files, diff))
            }
        });
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else { return };
            this.detail_loaded(generation, result);
        }));
    }

    fn detail_loaded(&self, generation: u64, result: Result<Detail, FileHistoryError>) {
        {
            let mut state = self.state.borrow_mut();
            if state.detail_generation != generation {
                return;
            }
            state.detail_cancel = None;
            match result {
                Ok(Detail::Diff(diff)) => {
                    state.detail_load = if diff.is_empty() {
                        FileViewLoad::Empty
                    } else {
                        FileViewLoad::Ready
                    };
                    state.diff = diff;
                    state.diff_version += 1;
                }
                Ok(Detail::File(Some(text))) => {
                    state.detail_load = FileViewLoad::Ready;
                    state.file_text = Some(text);
                }
                Ok(Detail::File(None)) => {
                    state.detail_load = FileViewLoad::Failed;
                    state.detail_problem = FileViewProblem::Missing;
                }
                Ok(Detail::Blame(lines)) => {
                    state.detail_load = if lines.is_empty() {
                        FileViewLoad::Empty
                    } else {
                        FileViewLoad::Ready
                    };
                    state.blame = lines;
                }
                Ok(Detail::Folder(files, diff)) => {
                    state.detail_load = if files.is_empty() {
                        FileViewLoad::Empty
                    } else {
                        FileViewLoad::Ready
                    };
                    state.folder_selected = (!files.is_empty()).then_some(0);
                    state.folder_files = files;
                    state.diff = diff;
                    state.diff_version += 1;
                }
                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not read the commit's version of the file"
                    );
                    state.detail_load = FileViewLoad::Failed;
                    state.detail_problem = problem_of(&error);
                    state.diff_version += 1;
                }
            }
        }
        self.render();
    }

    /// Folder history: shows the diff of the selected commit's file `index`.
    pub(crate) fn select_folder_file(self: &Rc<Self>, index: usize) {
        let job = {
            let mut state = self.state.borrow_mut();
            let (Some(root), Some(row)) = (state.root.clone(), state.selected) else {
                return;
            };
            let Some(file) = state.folder_files.get(index).map(|file| file.path.clone()) else {
                return;
            };
            let Some(target) = row_target(&state, row) else {
                return;
            };
            state.detail_generation += 1;
            state.folder_selected = Some(index);
            state.detail_load = FileViewLoad::Loading;
            (
                root,
                target,
                file,
                state.diff_view.context,
                state.detail_generation,
            )
        };
        self.render();
        let (root, target, file, context, generation) = job;
        let diff = self.services.diff.clone();
        let result = self.worker.run(move || {
            diff.execute(&root, &target, &file, context)
                .map(Detail::Diff)
                .map_err(|_| FileHistoryError::Missing)
        });
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else { return };
            let files = this.state.borrow().folder_files.clone();
            match result {
                Ok(Detail::Diff(diff)) => {
                    this.detail_loaded(generation, Ok(Detail::Folder(files, diff)));
                    this.state.borrow_mut().folder_selected = Some(index);
                    this.render();
                }
                other => this.detail_loaded(generation, other),
            }
        }));
    }

    /// Shows the selected commit's Diff, File, or Blame and remembers it.
    pub(crate) fn set_history_view(self: &Rc<Self>, view: FileHistoryView) {
        let preference = {
            let mut state = self.state.borrow_mut();
            if state.preference.view == view {
                return;
            }
            state.preference.view = view;
            let selected = state.selected;
            state.clear_detail();
            state.selected = selected;
            state.preference
        };
        (self.preference_changed)(preference);
        self.load_detail();
    }

    /// Shows the timeline over `range` and remembers it.
    pub(crate) fn set_timeline_range(&self, range: TimelineRange) {
        let preference = {
            let mut state = self.state.borrow_mut();
            if state.preference.timeline_range == range {
                return;
            }
            state.preference.timeline_range = range;
            state.preference
        };
        (self.preference_changed)(preference);
        self.render();
    }

    /// Reads the next page of history.
    pub(crate) fn load_more(self: &Rc<Self>) {
        let (root, path, folder, page, generation) = {
            let mut state = self.state.borrow_mut();
            let Some(root) = state.root.clone() else {
                return;
            };
            if !state.has_more || state.loading_more {
                return;
            }
            state.loading_more = true;
            (
                root,
                state.path.clone(),
                state.folder,
                state.pages,
                state.generation,
            )
        };
        self.render();
        let history = self.services.history.clone();
        let result = self
            .worker
            .run(move || history.execute(&root, &path, folder, page, &CancellationToken::new()));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else { return };
            {
                let mut state = this.state.borrow_mut();
                if state.generation != generation {
                    return;
                }
                state.loading_more = false;
                match result {
                    Ok(entries) => {
                        state.has_more = entries.len() >= FILE_HISTORY_PAGE;
                        state.pages += 1;
                        state.history.extend(entries);
                    }
                    Err(error) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "could not read more of the file history"
                        );
                    }
                }
            }
            this.render();
        }));
    }

    /// A timeline dot (history row `row`) was activated: shows the commit
    /// in the history.
    pub(crate) fn show_point(self: &Rc<Self>, row: usize) {
        {
            let mut state = self.state.borrow_mut();
            state.mode = FileViewMode::History;
            state.load = FileViewLoad::Ready;
        }
        self.select_row(row);
    }

    /// Switches to the history of the file shown, selecting the commit
    /// compared (if any).
    pub(crate) fn show_history(self: &Rc<Self>) {
        let (select, loaded) = {
            let mut state = self.state.borrow_mut();
            if !state.open {
                return;
            }
            let select = state
                .comparison
                .as_ref()
                .and_then(|comparison| comparison.left.as_ref())
                .and_then(|side| match &side.revision {
                    cherry_git_domain::FileRevision::Commit(id) => Some(id.clone()),
                    cherry_git_domain::FileRevision::Working => None,
                });
            state.mode = FileViewMode::History;
            state.comparison = None;
            state.clear_detail();
            (select, state.pages > 0)
        };
        if loaded {
            self.after_history(AfterHistory::History(select));
        } else {
            self.load_history(AfterHistory::History(select));
        }
    }

    /// Switches to the timeline of the file shown.
    pub(crate) fn show_timeline(self: &Rc<Self>) {
        let loaded = {
            let mut state = self.state.borrow_mut();
            if !state.open || state.folder {
                return;
            }
            state.mode = FileViewMode::Timeline;
            state.comparison = None;
            state.clear_detail();
            state.selected = None;
            state.pages > 0
        };
        if loaded {
            self.after_history(AfterHistory::Timeline);
        } else {
            self.load_history(AfterHistory::Timeline);
        }
    }

    /// Swaps the comparison's sides.
    pub(crate) fn swap(self: &Rc<Self>) {
        {
            let mut state = self.state.borrow_mut();
            match &state.comparison {
                Some(comparison) if comparison.left.is_some() => {
                    state.comparison = Some(comparison.clone().swapped());
                }
                _ => return,
            }
        }
        self.compare();
    }

    /// Reads again what failed.
    pub(crate) fn retry(self: &Rc<Self>) {
        self.reload();
    }

    /// Reads again what the view shows, keeping the selected commit.
    fn reload(self: &Rc<Self>) {
        let (mode, comparison, selected) = {
            let state = self.state.borrow();
            if !state.open {
                return;
            }
            let selected = state
                .selected
                .and_then(|row| state.entry(row))
                .map(|entry| entry.id.clone());
            (state.mode, state.comparison.clone(), selected)
        };
        match mode {
            FileViewMode::Compare if comparison.is_some() => {
                self.load_history(AfterHistory::Compare);
                self.compare();
            }
            FileViewMode::Compare => self.load_history(AfterHistory::Previous),
            FileViewMode::History => {
                self.state.borrow_mut().clear_detail();
                self.load_history(AfterHistory::History(selected));
            }
            FileViewMode::Timeline => self.load_history(AfterHistory::Timeline),
        }
    }

    /// Closes the view (Back, Escape, or another screen picked).
    pub(crate) fn close(&self) {
        {
            let mut state = self.state.borrow_mut();
            if !state.open && state.picker.is_none() {
                return;
            }
            if let Some(cancel) = state.cancel.take() {
                cancel.cancel();
            }
            state.clear_detail();
            state.generation += 1;
            state.picker_generation += 1;
            state.open = false;
            state.picker = None;
        }
        self.render();
    }

    /// The repository was (re)loaded: another repository closes the view;
    /// the same one reads it again (commits, edits, checkouts).
    pub(crate) fn repository_opened(self: &Rc<Self>) {
        let root = self.repository.repository_root();
        let same = {
            let state = self.state.borrow();
            state.root == root
        };
        if same {
            self.reload();
        } else {
            self.close();
            self.state.borrow_mut().root = root;
        }
    }

    /// Diffs show the whole file or only changes, unified or side by side.
    pub(crate) fn set_diff_view(self: &Rc<Self>, diff_view: DiffViewPreference) {
        let context_changed = {
            let mut state = self.state.borrow_mut();
            let changed = state.diff_view.context != diff_view.context;
            state.diff_view = diff_view;
            changed && state.open
        };
        if !context_changed {
            self.render();
            return;
        }
        let (mode, folder, view) = {
            let state = self.state.borrow();
            (state.mode, state.folder, state.preference.view)
        };
        match mode {
            FileViewMode::Compare => self.compare(),
            FileViewMode::History if folder || view == FileHistoryView::Diff => {
                let index = self.state.borrow().folder_selected;
                match (folder, index) {
                    (true, Some(index)) => self.select_folder_file(index),
                    _ => self.load_detail(),
                }
            }
            _ => self.render(),
        }
    }

    /// Opens the picker of `kind` for `path`.
    fn open_picker(self: &Rc<Self>, kind: PickerKind, path: &str, folder: bool) {
        let generation = {
            let mut state = self.state.borrow_mut();
            state.picker_generation += 1;
            if state.root.is_none() || !state.open {
                state.root = self.repository.repository_root();
            }
            state.picker_generation
        };
        let (choices, targets) = match kind {
            PickerKind::Commits => (Vec::new(), Vec::new()),
            PickerKind::Refs | PickerKind::Remote => self.ref_choices(kind, path),
        };
        self.state.borrow_mut().picker = Some(Picker {
            kind,
            path: path.to_owned(),
            folder,
            loading: kind == PickerKind::Commits,
            choices,
            targets,
            filter: String::new(),
            history: Vec::new(),
        });
        self.render();
        if kind != PickerKind::Commits {
            return;
        }
        let Some(root) = self.state.borrow().root.clone() else {
            return;
        };
        let history = self.services.history.clone();
        let job_path = path.to_owned();
        let result = self
            .worker
            .run(move || history.execute(&root, &job_path, false, 0, &CancellationToken::new()));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else { return };
            {
                let mut state = this.state.borrow_mut();
                if state.picker_generation != generation {
                    return;
                }
                let Some(picker) = state.picker.as_mut() else {
                    return;
                };
                picker.loading = false;
                match result {
                    Ok(entries) => {
                        picker.choices = commit_choices(&entries);
                        picker.targets = entries
                            .iter()
                            .map(|entry| {
                                PickTarget::Compare(FileComparison::new(
                                    FileSide::commit(entry.id.as_str(), entry.path.as_str()),
                                    FileSide::working(picker.path.as_str()),
                                ))
                            })
                            .collect();
                        picker.history = entries;
                    }
                    Err(error) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "could not list the file's commits"
                        );
                    }
                }
            }
            this.render();
        }));
    }

    /// The branches and tags a picker of `kind` offers for `path`.
    fn ref_choices(&self, kind: PickerKind, path: &str) -> (Vec<PickerChoice>, Vec<PickTarget>) {
        self.repository.with_snapshot(|snapshot| {
            let mut choices = Vec::new();
            let mut targets = Vec::new();
            let Some(snapshot) = snapshot else {
                return (choices, targets);
            };
            let mut add = |section, label: &str, target| {
                choices.push(PickerChoice {
                    section: Some(section),
                    label: label.to_owned(),
                    detail: String::new(),
                });
                targets.push(target);
            };
            let compare = |revision: String| {
                PickTarget::Compare(FileComparison::new(
                    FileSide::commit(revision, path),
                    FileSide::working(path),
                ))
            };
            if kind == PickerKind::Refs {
                for branch in &snapshot.local_branches {
                    add(
                        PickerSection::Branches,
                        &branch.name,
                        compare(format!("refs/heads/{}", branch.name)),
                    );
                }
            }
            for branch in &snapshot.remote_branches {
                let target = match kind {
                    PickerKind::Remote => {
                        PickTarget::Remote(RemoteFileTarget::Branch(branch.name.clone()))
                    }
                    _ => compare(format!("refs/remotes/{}", branch.name)),
                };
                add(PickerSection::RemoteBranches, &branch.name, target);
            }
            for tag in &snapshot.tags {
                let target = match kind {
                    PickerKind::Remote => {
                        PickTarget::Remote(RemoteFileTarget::Tag(tag.name.clone()))
                    }
                    _ => compare(format!("refs/tags/{}", tag.name)),
                };
                add(PickerSection::Tags, &tag.name, target);
            }
            (choices, targets)
        })
    }

    /// The picker's filter changed.
    pub(crate) fn picker_filter(&self, text: &str) {
        if let Some(picker) = self.state.borrow_mut().picker.as_mut() {
            text.clone_into(&mut picker.filter);
        }
        self.render();
    }

    /// The picker's choice `item` was confirmed.
    pub(crate) fn picker_confirmed(self: &Rc<Self>, item: usize) {
        let Some(picker) = self.state.borrow_mut().picker.take() else {
            return;
        };
        self.state.borrow_mut().picker_generation += 1;
        match picker.targets.get(item).cloned() {
            Some(PickTarget::Compare(comparison)) => {
                self.begin(FileViewMode::Compare, &picker.path, false, false);
                {
                    let mut state = self.state.borrow_mut();
                    state.comparison = Some(comparison);
                    state.history = picker.history;
                }
                self.compare();
            }
            Some(PickTarget::Remote(target)) => {
                self.render();
                self.open_remote(&picker.path, picker.folder, target);
            }
            None => self.render(),
        }
    }

    /// The picker was cancelled.
    pub(crate) fn picker_cancelled(&self) {
        {
            let mut state = self.state.borrow_mut();
            state.picker = None;
            state.picker_generation += 1;
        }
        self.render();
    }

    /// Opens the web page of `path` at `target`; without an upstream, asks
    /// for a branch or tag.
    fn open_remote(self: &Rc<Self>, path: &str, folder: bool, target: RemoteFileTarget) {
        let Some(root) = self.repository.repository_root() else {
            return;
        };
        let locate = self.services.remote_file.clone();
        let open_link = self.services.open_link.clone();
        let job_path = path.to_owned();
        let result = self.worker.run(move || {
            let url = locate.locate(&root, &job_path, folder, &target)?;
            let opened = open_link.execute(&url);
            Ok::<_, RemoteFileUrlError>((url, opened))
        });
        let this = Rc::clone(self);
        let path = path.to_owned();
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else { return };
            let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
            match result {
                Ok((_, Ok(true))) => {}
                Ok((url, Ok(false) | Err(_))) => {
                    tracing::warn!("could not open the remote file in the browser");
                    this.show_failure(ToastMessage::LinkOpenFailed, &url);
                }
                Err(RemoteFileUrlError::NoUpstream) => {
                    this.open_picker(PickerKind::Remote, &path, folder);
                }
                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not make the remote file URL"
                    );
                    this.show_failure(ToastMessage::RemoteOpenFailed, &name);
                }
            }
        }));
    }

    fn show_failure(&self, message: ToastMessage, arg: &str) {
        self.toasts.show(
            ToastViewModel::new(message, arg, ToastIcon::Error).dismissable(),
            None,
        );
    }

    /// The view model of what is shown.
    fn view(&self) -> FileViewViewModel {
        let state = self.state.borrow();
        let diff: Vec<_> = state.diff.iter().map(present_diff_line).collect();
        let split_diff = if state.diff_view.layout == DiffLayout::SideBySide {
            side_by_side(&diff)
        } else {
            Vec::new()
        };
        let (left, right) = match &state.comparison {
            Some(comparison) => {
                let right_path = comparison.right.path.as_str();
                let left_path = comparison
                    .left
                    .as_ref()
                    .map_or(right_path, |side| side.path.as_str());
                (
                    side_label(comparison.left.as_ref(), right_path, &state.history),
                    side_label(Some(&comparison.right), left_path, &state.history),
                )
            }
            None => Default::default(),
        };
        let history_mode = state.mode == FileViewMode::History;
        let timeline_mode = state.mode == FileViewMode::Timeline;
        let (lanes, points, ticks) = if timeline_mode {
            let now = self
                .services
                .clock
                .now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| {
                    i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
                });
            timeline_view(
                &state.history,
                state.preference.timeline_range,
                now,
                state.dirty,
            )
        } else {
            Default::default()
        };
        let picker = state.picker.as_ref().map(|picker| {
            let items = picker_items(&picker.choices, &picker.filter);
            PickerView {
                kind: picker.kind,
                loading: picker.loading,
                selected: first_pickable(&items),
                items,
            }
        });
        FileViewViewModel {
            open: state.open,
            mode: state.mode,
            path: state.path.clone(),
            folder: state.folder,
            load: state.load,
            problem: state.problem,
            left,
            can_swap: state
                .comparison
                .as_ref()
                .is_some_and(|comparison| comparison.left.is_some()),
            right,
            diff,
            split_diff,
            history: if history_mode {
                history_rows(&state.history, state.dirty, state.selected)
            } else {
                Vec::new()
            },
            history_selected: state.selected,
            has_more: state.has_more,
            loading_more: state.loading_more,
            history_view: state.preference.view,
            detail_load: state.detail_load,
            detail_problem: state.detail_problem,
            folder_files: folder_files(&state.folder_files, "", state.folder_selected),
            file_lines: state
                .file_text
                .as_deref()
                .map(numbered_lines)
                .unwrap_or_default(),
            blame: blame_rows(&state.blame, &state.history, state.dirty),
            timeline_range: state.preference.timeline_range,
            lanes,
            points,
            ticks,
            timeline_dirty: state.dirty,
            picker,
        }
    }

    fn render(&self) {
        let view = self.view();
        if let Some(window) = self.window.upgrade() {
            apply_file_view(&window, &view);
        }
        self.show_code();
    }
}

/// What the selected commit's detail reads.
enum DetailJob {
    Diff(FileComparison),
    File(FileSide),
    Blame(FileSide),
    Folder(ChangeTarget),
}

/// The selected commit's detail, read.
enum Detail {
    Diff(Vec<DiffLine>),
    File(Option<String>),
    Blame(Vec<BlameLine>),
    Folder(Vec<FileChange>, Vec<DiffLine>),
}

/// Connects the file view's intents to `view`, and keeps it following the
/// repository `repository` opens.
pub(crate) fn wire_file_view(
    window: &MainWindow,
    view: &Rc<FileViewController>,
    repository: &Rc<RepositoryController>,
) {
    let bridge = window.global::<FileViewBridge>();
    let this = Rc::clone(view);
    bridge.on_close(move || this.close());
    let this = Rc::clone(view);
    bridge.on_swap(move || this.swap());
    let this = Rc::clone(view);
    bridge.on_retry(move || this.retry());
    let this = Rc::clone(view);
    bridge.on_show_history(move || this.show_history());
    let this = Rc::clone(view);
    bridge.on_show_timeline(move || this.show_timeline());
    let this = Rc::clone(view);
    bridge.on_history_row_selected(move |row| {
        if let Ok(row) = usize::try_from(row) {
            this.select_row(row);
        }
    });
    let this = Rc::clone(view);
    bridge.on_history_view_selected(move |choice| {
        this.set_history_view(history_view_from_slint(choice));
    });
    let this = Rc::clone(view);
    bridge.on_load_more(move || this.load_more());
    let this = Rc::clone(view);
    bridge.on_folder_file_selected(move |index| {
        if let Ok(index) = usize::try_from(index) {
            this.select_folder_file(index);
        }
    });
    let this = Rc::clone(view);
    bridge.on_blame_row_selected(move |row| {
        if let Ok(row) = usize::try_from(row) {
            this.select_row(row);
        }
    });
    let this = Rc::clone(view);
    bridge.on_timeline_range_selected(move |range| {
        this.set_timeline_range(timeline_range_from_slint(range));
    });
    let this = Rc::clone(view);
    bridge.on_timeline_point_activated(move |row| {
        if let Ok(row) = usize::try_from(row) {
            this.show_point(row);
        }
    });
    let this = Rc::clone(view);
    bridge.on_picker_filter(move |text| this.picker_filter(&text));
    let this = Rc::clone(view);
    bridge.on_picker_confirmed(move |item| {
        if let Ok(item) = usize::try_from(item) {
            this.picker_confirmed(item);
        }
    });
    let this = Rc::clone(view);
    bridge.on_picker_cancelled(move || this.picker_cancelled());
    let opened = Rc::downgrade(view);
    repository.add_opened_listener(Box::new(move || {
        if let Some(view) = opened.upgrade() {
            view.repository_opened();
        }
    }));
}
