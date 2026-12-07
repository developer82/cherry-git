//! View model of the file view: comparing two versions of a file, a file's
//! (or folder's) history, and its timeline; and of its picker dialog.

use cherry_git_domain::{ChangeKind, FileHistoryView, TimelineRange};

use super::commit_detail::{DiffLine, FileChange, SplitDiffRow};

/// What the file view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileViewMode {
    /// Two versions of a file, compared.
    #[default]
    Compare,
    /// The commits that changed a file or folder.
    History,
    /// A file's commits on a timeline chart.
    Timeline,
}

/// Where the file view is in reading what it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileViewLoad {
    /// Nothing asked yet.
    #[default]
    Idle,
    /// Reading.
    Loading,
    /// Shown.
    Ready,
    /// Nothing to show (equal versions, no commits).
    Empty,
    /// Reading failed; see the problem.
    Failed,
}

/// Why a version cannot be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileViewProblem {
    /// None.
    #[default]
    None,
    /// Binary, too large, or not UTF-8.
    NotText,
    /// Neither version exists.
    Missing,
    /// git or the file system failed.
    Failed,
}

/// What one side of a comparison is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SideKind {
    /// Nothing: the file is new.
    #[default]
    None,
    /// The file on disk.
    Working,
    /// A commit (titled with its short id and subject).
    Commit,
    /// A branch or tag (titled with its name).
    Reference,
}

/// One side of a comparison as shown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SideLabel {
    /// What it is.
    pub kind: SideKind,
    /// Its title (for commits and references).
    pub title: String,
    /// Its path, when it differs from the other side's (a rename).
    pub detail: String,
}

/// One row of the history list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRowView {
    /// The uncommitted changes on top (the other fields are empty).
    pub uncommitted: bool,
    /// Abbreviated commit id.
    pub short_id: String,
    /// Commit subject.
    pub subject: String,
    /// Author's name.
    pub author: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    /// How the commit changed the file.
    pub change: ChangeKind,
    /// Lines added and deleted.
    pub additions: u32,
    pub deletions: u32,
    /// The earlier path, when the commit renamed the file.
    pub renamed_from: String,
    /// Whether this is the selected row.
    pub selected: bool,
}

/// One line of a blame as shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameRowView {
    /// Line number.
    pub number: u32,
    /// The line's text.
    pub text: String,
    /// First line of a run from one commit (shows the commit).
    pub first: bool,
    /// Abbreviated commit id (empty when not committed).
    pub short_id: String,
    /// Author's name.
    pub author: String,
    /// `YYYY-MM-DD`.
    pub date: String,
    /// The commit's subject.
    pub summary: String,
    /// Age shade, 0 (oldest) to 4 (newest).
    pub age: u8,
    /// Not committed yet.
    pub uncommitted: bool,
    /// The commit's row in the history list, if loaded.
    pub row: Option<usize>,
}

/// An author's lane on the timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineLaneView {
    /// The author's name (empty for "Others").
    pub author: String,
    /// Commits in the lane.
    pub commits: usize,
    /// The shared lane of the least active authors.
    pub others: bool,
}

/// A commit on the timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelinePointView {
    /// Position along the time axis, 0 to 1.
    pub x: f32,
    /// Lane index.
    pub lane: usize,
    /// Dot size, 0 to 1.
    pub size: f32,
    /// Bar heights, 0 to 1.
    pub added: f32,
    pub deleted: f32,
    /// Commit facts for the tooltip and screen readers.
    pub short_id: String,
    pub subject: String,
    pub author: String,
    pub date: String,
    pub additions: u32,
    pub deletions: u32,
    /// The commit's row in the history list.
    pub row: usize,
}

/// A tick on the time axis.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineTickView {
    /// Position, 0 to 1.
    pub x: f32,
    /// Label.
    pub label: String,
}

/// What a picker lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKind {
    /// The file's commits (compared with the disk).
    Commits,
    /// Branches and tags (compared with the disk).
    Refs,
    /// Remote branches and tags (the file's web page).
    Remote,
}

/// A picker section heading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerSection {
    /// Local branches.
    Branches,
    /// Remote-tracking branches.
    RemoteBranches,
    /// Tags.
    Tags,
}

/// One entry of a picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerItemView {
    /// A section heading (not pickable).
    pub heading: Option<PickerSection>,
    /// Name or short id.
    pub label: String,
    /// Subject, author, and date (commits).
    pub detail: String,
    /// Index of the choice it stands for (0 for headings).
    pub item: usize,
}

/// The picker dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerView {
    /// What it lists.
    pub kind: PickerKind,
    /// The choices are being read.
    pub loading: bool,
    /// The entries matching the filter.
    pub items: Vec<PickerItemView>,
    /// The picked entry (an index into `items`).
    pub selected: Option<usize>,
}

/// Everything the file view shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FileViewViewModel {
    /// Whether it is shown.
    pub open: bool,
    pub mode: FileViewMode,
    /// The file or folder.
    pub path: String,
    pub folder: bool,
    pub load: FileViewLoad,
    pub problem: FileViewProblem,
    /// Compare: the sides.
    pub left: SideLabel,
    pub right: SideLabel,
    pub can_swap: bool,
    /// The diff (compare, and the history's Diff view).
    pub diff: Vec<DiffLine>,
    pub split_diff: Vec<SplitDiffRow>,
    /// History.
    pub history: Vec<HistoryRowView>,
    pub history_selected: Option<usize>,
    pub has_more: bool,
    pub loading_more: bool,
    pub history_view: FileHistoryView,
    pub detail_load: FileViewLoad,
    pub detail_problem: FileViewProblem,
    pub folder_files: Vec<FileChange>,
    /// The File view: line numbers and texts.
    pub file_lines: Vec<(u32, String)>,
    pub blame: Vec<BlameRowView>,
    /// Timeline.
    pub timeline_range: TimelineRange,
    pub lanes: Vec<TimelineLaneView>,
    pub points: Vec<TimelinePointView>,
    pub ticks: Vec<TimelineTickView>,
    pub timeline_dirty: bool,
    /// The picker, when open.
    pub picker: Option<PickerView>,
}
