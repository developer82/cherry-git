//! View model for the conflict resolver.

use super::operations::OperationKind;

/// How a file conflicts, as shown in the resolver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictFileKind {
    /// Both sides changed the content.
    Content,
    /// Deleted on the current side, changed on the incoming side.
    DeletedByUs,
    /// Deleted on the incoming side, changed on the current side.
    DeletedByThem,
    /// Not shown as text; choose a whole side.
    Binary,
}

/// One row of the resolver's file list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictFileRow {
    /// Path relative to the repository root.
    pub path: String,
    /// How it conflicts.
    pub kind: ConflictFileKind,
    /// Whether it was resolved in this session.
    pub resolved: bool,
    /// Whether it is the file shown.
    pub selected: bool,
}

/// The choice made for a hunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HunkChoiceView {
    /// Not decided.
    Unresolved,
    /// Current side.
    Ours,
    /// Incoming side.
    Theirs,
    /// Both, current first.
    OursThenTheirs,
    /// Both, incoming first.
    TheirsThenOurs,
}

/// One conflict hunk card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictHunkView {
    /// Current side's text.
    pub ours: String,
    /// Incoming side's text.
    pub theirs: String,
    /// The choice made.
    pub choice: HunkChoiceView,
}

/// What the resolver shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictResolverViewModel {
    /// The operation that caused the conflicts.
    pub operation: Option<OperationKind>,
    /// Name of the current side (e.g. the checked-out branch).
    pub ours_label: String,
    /// Name of the incoming side (e.g. the merged branch or commit).
    pub theirs_label: String,
    /// Conflicted files, including those resolved in this session.
    pub files: Vec<ConflictFileRow>,
    /// Kind of the selected file, if one is shown.
    pub file_kind: Option<ConflictFileKind>,
    /// Whether the selected file is being read or resolved.
    pub busy: bool,
    /// Hunks of the selected file (content conflicts with markers).
    pub hunks: Vec<ConflictHunkView>,
    /// The result text shown in the editor.
    pub result: String,
    /// Whether the user edited the result by hand (hunk buttons are off).
    pub edited: bool,
    /// Whether the result still contains conflict markers.
    pub markers_left: bool,
    /// Whether Mark resolved can be used.
    pub can_mark_resolved: bool,
    /// Files resolved so far.
    pub resolved_count: usize,
    /// Whether every file is resolved (Continue can be used).
    pub all_resolved: bool,
}
