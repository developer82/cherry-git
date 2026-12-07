//! View model for the Changes screen: unstaged, staged, and conflicted
//! files, the diff of the selected file, and the commit box.

use super::commit_detail::{DiffLine, SplitDiffRow};

/// A list on the Changes screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangeList {
    /// Changes not staged yet (including untracked files).
    Unstaged,
    /// Staged changes.
    Staged,
    /// Files with unresolved conflicts.
    Conflicts,
}

/// What the Commit button (or its menu) runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitKind {
    /// Commit the staged changes.
    Commit,
    /// Replace the last commit (rewording it and adding staged changes).
    Amend,
    /// Commit, then push the checked-out branch.
    Push,
    /// Commit, then pull and push the checked-out branch.
    Sync,
}

/// How a listed file changed (on that list's side).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
    TypeChanged,
    Untracked,
    Conflicted,
}

/// A file in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeRow {
    pub status: ChangeStatus,
    /// Directory with trailing `/`; may be empty.
    pub dir: String,
    pub name: String,
    /// Previous path of a staged rename; empty otherwise.
    pub old_path: String,
    pub selected: bool,
}

/// Whether the file lists have been read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChangesLoad {
    /// Being read (the previous lists, if any, are still shown).
    #[default]
    Loading,
    Ready,
    /// Reading failed.
    Failed,
}

/// Why the Commit button is disabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CommitBlock {
    /// Enabled.
    #[default]
    None,
    EmptyMessage,
    NothingStaged,
    Conflicts,
    /// Another change or commit is running.
    Busy,
}

/// Why the AI commit message button is disabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DraftBlock {
    /// Enabled.
    #[default]
    None,
    /// No AI agent is chosen in the settings.
    NoAgent,
    /// There are no changes to describe.
    NoChanges,
    /// A change or commit is running.
    Busy,
}

/// The diff pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffPane {
    /// The list the file was selected in.
    pub list: ChangeList,
    pub path: String,
    pub lines: Vec<DiffLine>,
    /// Hunk headers with an index below this have hunk buttons.
    pub hunk_count: usize,
    /// The file is staged or unstaged only as a whole (untracked or binary).
    pub whole_file: bool,
    /// The diff is being read (the lines are the previous file's or empty).
    pub loading: bool,
    /// The lines side by side; empty unless diffs are shown side by side.
    pub split: Vec<SplitDiffRow>,
}

/// Everything the Changes screen shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChangesViewModel {
    pub load: ChangesLoad,
    /// Checked-out branch; empty when `HEAD` is detached.
    pub branch: String,
    pub unstaged: Vec<ChangeRow>,
    pub staged: Vec<ChangeRow>,
    pub conflicts: Vec<ChangeRow>,
    /// Diff of the selected file, if one is selected.
    pub diff: Option<DiffPane>,
    pub commit_block: CommitBlock,
    /// The last commit can be amended now.
    pub can_amend: bool,
    /// A branch is checked out, so a commit can be pushed or synced.
    pub can_push: bool,
    /// Characters in the message's summary line, and the soft limit.
    pub summary_length: usize,
    pub summary_limit: usize,
    pub busy: bool,
    /// Why the AI commit message button is disabled.
    pub draft_block: DraftBlock,
    /// The AI agent is writing a commit message.
    pub drafting: bool,
}
