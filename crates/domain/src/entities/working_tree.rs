//! Uncommitted changes file by file, split into what is staged (index
//! against `HEAD`) and what is not (working tree against the index): the
//! [`WorkingTreeChanges`] entity, its entries, and the values used to stage,
//! unstage, discard, and commit them.

use crate::entities::change_details::DiffLine;
use crate::entities::repository::{LineCounts, WorkingTreeStatus};

/// Which half of a file's uncommitted changes something refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChangeSide {
    /// Changes in the working tree that are not staged (working tree
    /// against the index), including untracked files.
    Unstaged,
    /// Staged changes (index against `HEAD`).
    Staged,
}

/// How one side of a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryState {
    /// No change on this side.
    Unchanged,
    /// The file was added (to the index, or with intent-to-add).
    Added,
    /// The file's content changed.
    Modified,
    /// The file was deleted.
    Deleted,
    /// The file was renamed (staged side only).
    Renamed,
    /// The file changed type (e.g. a regular file became a symlink).
    TypeChanged,
    /// The file is not tracked (unstaged side only).
    Untracked,
}

impl EntryState {
    /// Whether this side has a change.
    #[must_use]
    pub fn is_changed(self) -> bool {
        self != Self::Unchanged
    }
}

/// A file with uncommitted changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkingTreeEntry {
    /// Path relative to the repository root, using `/` separators (the new
    /// path for renames).
    pub path: String,
    /// Previous path of a file renamed in the index.
    pub old_path: Option<String>,
    /// Change staged in the index, against `HEAD`.
    pub staged: EntryState,
    /// Change in the working tree, against the index.
    pub unstaged: EntryState,
    /// The file has unresolved merge conflicts. Conflicted files are not
    /// listed as staged or unstaged.
    pub conflicted: bool,
}

impl WorkingTreeEntry {
    /// An untracked file.
    #[must_use]
    pub fn untracked(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            old_path: None,
            staged: EntryState::Unchanged,
            unstaged: EntryState::Untracked,
            conflicted: false,
        }
    }

    /// A tracked file with the given staged and unstaged changes.
    #[must_use]
    pub fn tracked(path: impl Into<String>, staged: EntryState, unstaged: EntryState) -> Self {
        Self {
            path: path.into(),
            old_path: None,
            staged,
            unstaged,
            conflicted: false,
        }
    }

    /// A file with unresolved conflicts.
    #[must_use]
    pub fn conflict(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            old_path: None,
            staged: EntryState::Unchanged,
            unstaged: EntryState::Unchanged,
            conflicted: true,
        }
    }

    /// The change on `side`.
    #[must_use]
    pub fn state(&self, side: ChangeSide) -> EntryState {
        match side {
            ChangeSide::Unstaged => self.unstaged,
            ChangeSide::Staged => self.staged,
        }
    }

    /// Whether the file is listed on `side`.
    #[must_use]
    pub fn is_on(&self, side: ChangeSide) -> bool {
        !self.conflicted && self.state(side).is_changed()
    }

    /// Whether the file is untracked.
    #[must_use]
    pub fn is_untracked(&self) -> bool {
        self.unstaged == EntryState::Untracked
    }
}

/// All uncommitted changes of a repository, in the order git reports them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkingTreeChanges {
    /// Changed files.
    pub entries: Vec<WorkingTreeEntry>,
    /// Lines the changes add and delete (zero when not measured).
    pub lines: LineCounts,
}

impl WorkingTreeChanges {
    /// Wraps `entries`.
    #[must_use]
    pub fn new(entries: Vec<WorkingTreeEntry>) -> Self {
        Self {
            entries,
            lines: LineCounts::default(),
        }
    }

    /// These changes with `lines` as their line counts.
    #[must_use]
    pub fn with_lines(self, lines: LineCounts) -> Self {
        Self { lines, ..self }
    }

    /// Files listed on `side`. A partly staged file is on both sides.
    pub fn side(&self, side: ChangeSide) -> impl Iterator<Item = &WorkingTreeEntry> {
        self.entries.iter().filter(move |entry| entry.is_on(side))
    }

    /// Files with unresolved conflicts.
    pub fn conflicted(&self) -> impl Iterator<Item = &WorkingTreeEntry> {
        self.entries.iter().filter(|entry| entry.conflicted)
    }

    /// Number of files on `side`.
    #[must_use]
    pub fn count(&self, side: ChangeSide) -> usize {
        self.side(side).count()
    }

    /// Whether any file has unresolved conflicts.
    #[must_use]
    pub fn has_conflicts(&self) -> bool {
        self.conflicted().next().is_some()
    }

    /// Whether there are no uncommitted changes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The counts summarizing these changes (as in a repository snapshot).
    #[must_use]
    pub fn status(&self) -> WorkingTreeStatus {
        let count = |keep: &dyn Fn(&WorkingTreeEntry) -> bool| {
            u32::try_from(self.entries.iter().filter(|entry| keep(entry)).count())
                .unwrap_or(u32::MAX)
        };
        WorkingTreeStatus {
            changed: count(&|_| true),
            staged: count(&|entry| !entry.conflicted && entry.staged.is_changed()),
            untracked: count(&WorkingTreeEntry::is_untracked),
            conflicted: count(&|entry| entry.conflicted),
            lines: self.lines,
        }
    }

    /// The entry for `path`, if it has changes.
    #[must_use]
    pub fn entry(&self, path: &str) -> Option<&WorkingTreeEntry> {
        self.entries.iter().find(|entry| entry.path == path)
    }
}

/// Why a commit message was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitMessageError {
    /// The message is empty or only whitespace.
    Empty,
}

/// Summary lines longer than this are flagged (a hint, not an error).
pub const COMMIT_SUMMARY_SOFT_LIMIT: usize = 72;

/// Most past commit messages offered when browsing the message history in
/// the commit box.
pub const COMMIT_HISTORY_LIMIT: usize = 100;

/// A commit message: not blank, with surrounding whitespace removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitMessage(String);

impl CommitMessage {
    /// Validates `text`.
    ///
    /// # Errors
    ///
    /// [`CommitMessageError::Empty`] if `text` has no visible characters.
    pub fn new(text: &str) -> Result<Self, CommitMessageError> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err(CommitMessageError::Empty);
        }
        // Normalize line endings so the message is the same on every OS.
        Ok(Self(trimmed.replace("\r\n", "\n")))
    }

    /// The whole message.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The first line.
    #[must_use]
    pub fn summary(&self) -> &str {
        self.0.lines().next().unwrap_or_default()
    }

    /// Whether the summary line is longer than [`COMMIT_SUMMARY_SOFT_LIMIT`]
    /// characters.
    #[must_use]
    pub fn summary_too_long(&self) -> bool {
        summary_length(&self.0) > COMMIT_SUMMARY_SOFT_LIMIT
    }
}

/// Characters in the first line of `text` (after leading whitespace), for
/// showing a length hint while a message is typed.
#[must_use]
pub fn summary_length(text: &str) -> usize {
    text.trim_start()
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .count()
}

/// Identifies one hunk of a file's diff by its exact text, so a hunk is
/// only applied if the file still has it (a stale hunk is never applied to
/// content that changed since it was shown).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HunkId {
    /// The hunk header (`@@ -a,b +c,d @@ …`).
    pub header: String,
    /// The hunk's lines exactly as git printed them, with their markers and
    /// line endings.
    pub body: String,
}

/// What to do with one hunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HunkAction {
    /// Stage an unstaged hunk.
    Stage,
    /// Unstage a staged hunk.
    Unstage,
    /// Throw away an unstaged hunk from the working tree.
    Discard,
}

impl HunkAction {
    /// The side whose diff the hunk comes from.
    #[must_use]
    pub fn side(self) -> ChangeSide {
        match self {
            Self::Stage | Self::Discard => ChangeSide::Unstaged,
            Self::Unstage => ChangeSide::Staged,
        }
    }
}

/// The diff of one side of a file, with the hunks that can be staged,
/// unstaged, or discarded one by one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkingDiff {
    /// Lines to show.
    pub lines: Vec<DiffLine>,
    /// One id per hunk header in `lines`, in order. Shorter than the number
    /// of hunk headers when the diff was cut off (the incomplete hunk and
    /// any after it cannot be applied) and empty when hunks cannot be
    /// applied one by one (untracked or binary files).
    pub hunks: Vec<HunkId>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes() -> WorkingTreeChanges {
        WorkingTreeChanges::new(vec![
            WorkingTreeEntry::tracked("both", EntryState::Modified, EntryState::Modified),
            WorkingTreeEntry::tracked("staged", EntryState::Added, EntryState::Unchanged),
            WorkingTreeEntry::tracked("unstaged", EntryState::Unchanged, EntryState::Deleted),
            WorkingTreeEntry::untracked("new"),
            WorkingTreeEntry::conflict("clash"),
        ])
    }

    fn paths<'a>(entries: impl Iterator<Item = &'a WorkingTreeEntry>) -> Vec<&'a str> {
        entries.map(|entry| entry.path.as_str()).collect()
    }

    #[test]
    fn partly_staged_files_are_on_both_sides() {
        let changes = changes();
        assert_eq!(
            paths(changes.side(ChangeSide::Unstaged)),
            ["both", "unstaged", "new"]
        );
        assert_eq!(paths(changes.side(ChangeSide::Staged)), ["both", "staged"]);
        assert_eq!(changes.count(ChangeSide::Staged), 2);
    }

    #[test]
    fn conflicted_files_are_on_neither_side() {
        let changes = changes();
        assert_eq!(paths(changes.conflicted()), ["clash"]);
        assert!(changes.has_conflicts());
        let clash = changes.entry("clash").expect("listed");
        assert!(!clash.is_on(ChangeSide::Staged) && !clash.is_on(ChangeSide::Unstaged));
    }

    #[test]
    fn status_counts_match_a_snapshot() {
        assert_eq!(
            changes().status(),
            WorkingTreeStatus {
                changed: 5,
                staged: 2,
                untracked: 1,
                conflicted: 1,
                lines: LineCounts::default(),
            }
        );
    }

    #[test]
    fn status_carries_the_line_counts() {
        let lines = LineCounts {
            added: 12,
            deleted: 3,
        };
        let changes = changes().with_lines(lines);
        assert_eq!(changes.status().lines, lines);
        assert_eq!(changes.status().changed, 5);
    }

    #[test]
    fn empty_changes() {
        let changes = WorkingTreeChanges::default();
        assert!(changes.is_empty());
        assert!(!changes.has_conflicts());
        assert!(changes.entry("x").is_none());
    }

    #[test]
    fn untracked_files_are_unstaged_only() {
        let entry = WorkingTreeEntry::untracked("x");
        assert!(entry.is_untracked());
        assert_eq!(entry.state(ChangeSide::Unstaged), EntryState::Untracked);
        assert_eq!(entry.state(ChangeSide::Staged), EntryState::Unchanged);
    }

    #[test]
    fn commit_message_is_trimmed_and_not_blank() {
        assert_eq!(CommitMessage::new(" \n\t"), Err(CommitMessageError::Empty));
        let message = CommitMessage::new("\n  Fix it\r\n\r\nBody\n").expect("valid");
        assert_eq!(message.as_str(), "Fix it\n\nBody");
        assert_eq!(message.summary(), "Fix it");
        assert!(!message.summary_too_long());
    }

    #[test]
    fn long_summaries_are_flagged() {
        let at_limit = "a".repeat(COMMIT_SUMMARY_SOFT_LIMIT);
        assert!(
            !CommitMessage::new(&at_limit)
                .expect("valid")
                .summary_too_long()
        );
        let over = format!("{at_limit}é\nshort body");
        assert!(CommitMessage::new(&over).expect("valid").summary_too_long());
        assert_eq!(summary_length(&over), COMMIT_SUMMARY_SOFT_LIMIT + 1);
        assert_eq!(summary_length(""), 0);
    }

    #[test]
    fn hunk_actions_take_hunks_from_their_side() {
        assert_eq!(HunkAction::Stage.side(), ChangeSide::Unstaged);
        assert_eq!(HunkAction::Discard.side(), ChangeSide::Unstaged);
        assert_eq!(HunkAction::Unstage.side(), ChangeSide::Staged);
    }
}
