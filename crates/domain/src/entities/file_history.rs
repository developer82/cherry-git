//! A file's past: the commits that changed it, two versions of it to
//! compare, and who last changed each of its lines.

use crate::entities::change_details::ChangeKind;
use crate::entities::insights::Identity;
use crate::services::insights::calendar::LocalTime;

/// A version of a file: as it is on disk, or as it is in a commit.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FileRevision {
    /// The file in the working tree, with uncommitted changes.
    Working,
    /// The file in a commit; holds anything git reads as a commit (a full
    /// or abbreviated id, a branch, or a tag name).
    Commit(String),
}

impl FileRevision {
    /// Whether the revision can be passed to git as an argument: not empty
    /// and not starting with `-` (which git would read as an option).
    #[must_use]
    pub fn is_safe(&self) -> bool {
        match self {
            Self::Working => true,
            Self::Commit(revision) => is_safe_revision(revision),
        }
    }
}

/// Whether `revision` can be passed to git as a revision argument: not
/// empty, not starting with `-` (an option), and without control
/// characters.
#[must_use]
pub fn is_safe_revision(revision: &str) -> bool {
    !revision.is_empty() && !revision.starts_with('-') && !revision.chars().any(char::is_control)
}

/// One side of a comparison: a file (repository path, `/` separators) in
/// a revision. The path can differ between the sides of a renamed file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileSide {
    /// Which version.
    pub revision: FileRevision,
    /// The file's path in that version.
    pub path: String,
}

impl FileSide {
    /// A side.
    #[must_use]
    pub fn new(revision: FileRevision, path: impl Into<String>) -> Self {
        Self {
            revision,
            path: path.into(),
        }
    }

    /// The file on disk.
    #[must_use]
    pub fn working(path: impl Into<String>) -> Self {
        Self::new(FileRevision::Working, path)
    }

    /// The file in commit (or other revision) `revision`.
    #[must_use]
    pub fn commit(revision: impl Into<String>, path: impl Into<String>) -> Self {
        Self::new(FileRevision::Commit(revision.into()), path)
    }
}

/// Two versions of a file to compare: the older one on the left, the newer
/// one on the right.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileComparison {
    /// The older version; `None` when the file did not exist before (it
    /// was added), so every line of the right side is added.
    pub left: Option<FileSide>,
    /// The newer version.
    pub right: FileSide,
}

impl FileComparison {
    /// Compares `left` with `right`.
    #[must_use]
    pub fn new(left: FileSide, right: FileSide) -> Self {
        Self {
            left: Some(left),
            right,
        }
    }

    /// The comparison the other way round. A comparison with an added file
    /// has nothing to swap with and is returned unchanged.
    #[must_use]
    pub fn swapped(self) -> Self {
        match self.left {
            Some(left) => Self {
                left: Some(self.right),
                right: left,
            },
            None => self,
        }
    }
}

/// A commit that changed a file (or something inside a folder).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileHistoryEntry {
    /// Full commit id.
    pub id: String,
    /// Abbreviated commit id.
    pub short_id: String,
    /// First line of the message.
    pub subject: String,
    /// Author.
    pub author: Identity,
    /// When the commit was authored, in the author's time zone.
    pub authored: LocalTime,
    /// The file's path in this commit (the folder's, for a folder).
    pub path: String,
    /// The file's path before this commit, when the commit renamed it.
    pub old_path: Option<String>,
    /// How the commit changed the file (always modified for a folder).
    pub change: ChangeKind,
    /// Lines added to the file (in the folder, summed).
    pub additions: u32,
    /// Lines deleted from the file (in the folder, summed).
    pub deletions: u32,
}

impl FileHistoryEntry {
    /// Lines the commit changed in the file: added plus deleted.
    #[must_use]
    pub fn changed_lines(&self) -> u32 {
        self.additions.saturating_add(self.deletions)
    }
}

/// Who last changed one line of a file, and the line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameLine {
    /// Line number in the file, from 1.
    pub line: u32,
    /// Full id of the commit that last changed the line; `None` when the
    /// change is not committed yet.
    pub commit_id: Option<String>,
    /// Author of that change.
    pub author: Identity,
    /// When the change was authored.
    pub authored: LocalTime,
    /// The commit's subject (empty when not committed).
    pub summary: String,
    /// The line's text, without its line ending.
    pub text: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisions_that_look_like_options_are_unsafe() {
        assert!(FileRevision::Working.is_safe());
        assert!(FileRevision::Commit("main".into()).is_safe());
        assert!(FileRevision::Commit("origin/feature/x".into()).is_safe());
        assert!(!FileRevision::Commit(String::new()).is_safe());
        assert!(!FileRevision::Commit("--output=/tmp/x".into()).is_safe());
        assert!(!FileRevision::Commit("a\nb".into()).is_safe());
    }

    #[test]
    fn swapping_exchanges_the_sides() {
        let comparison =
            FileComparison::new(FileSide::commit("a", "old.rs"), FileSide::working("new.rs"));
        let swapped = comparison.clone().swapped();
        assert_eq!(swapped.left, Some(FileSide::working("new.rs")));
        assert_eq!(swapped.right, FileSide::commit("a", "old.rs"));
        assert_eq!(swapped.swapped(), comparison);
    }

    #[test]
    fn an_added_file_has_nothing_to_swap() {
        let added = FileComparison {
            left: None,
            right: FileSide::commit("a", "x"),
        };
        assert_eq!(added.clone().swapped(), added);
    }

    #[test]
    fn changed_lines_add_up_and_saturate() {
        let mut entry = FileHistoryEntry {
            id: "a".into(),
            short_id: "a".into(),
            subject: String::new(),
            author: Identity::new("A", "a@x"),
            authored: LocalTime::new(0, 0),
            path: "x".into(),
            old_path: None,
            change: ChangeKind::Modified,
            additions: 3,
            deletions: 2,
        };
        assert_eq!(entry.changed_lines(), 5);
        entry.additions = u32::MAX;
        assert_eq!(entry.changed_lines(), u32::MAX);
    }
}
