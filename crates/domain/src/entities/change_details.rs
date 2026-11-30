//! Details of a set of changes (a commit, or the uncommitted changes): the
//! [`ChangeDetails`] entity, its changed files, and diff lines.

/// Which changes to describe.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ChangeTarget {
    /// Uncommitted changes in the working tree, compared with `HEAD`.
    WorkingTree,
    /// A commit, compared with its first parent; holds the full commit id.
    Commit(String),
    /// A stash entry, compared with the commit it was made on, including
    /// the untracked files it saved; holds the full id of the stash commit
    /// (stable while other stashes are added or dropped, unlike its index).
    Stash(String),
    /// The working tree (including untracked files) compared with a
    /// commit; holds the full commit id.
    Comparison(String),
}

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// The file was added (or is untracked).
    Added,
    /// The file's content changed.
    Modified,
    /// The file was deleted.
    Deleted,
    /// The file was renamed (possibly with changes).
    Renamed,
}

/// A changed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// Path relative to the repository root, using `/` separators (the new
    /// path for renames).
    pub path: String,
    /// Previous path of a renamed file.
    pub old_path: Option<String>,
    /// How the file changed.
    pub kind: ChangeKind,
    /// Added lines (0 for binary files).
    pub additions: u32,
    /// Deleted lines (0 for binary files).
    pub deletions: u32,
}

/// Summary and changed files of a commit or of the working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeDetails {
    /// What these details describe.
    pub target: ChangeTarget,
    /// Abbreviated commit id; empty for the working tree.
    pub short_id: String,
    /// Commit subject; empty for the working tree.
    pub subject: String,
    /// Commit message after the subject (without the blank line between
    /// them); empty for the working tree and one-line messages.
    pub body: String,
    /// Author name; empty for the working tree.
    pub author: String,
    /// Author email address; empty for the working tree.
    pub author_email: String,
    /// Author date as formatted by git; empty for the working tree.
    pub date: String,
    /// Number of parents (0 for the working tree and root commits).
    pub parent_count: usize,
    /// Changed files, in the order git reports them.
    pub files: Vec<FileChange>,
}

impl ChangeDetails {
    /// Whether these details describe a merge commit. A stash is stored as
    /// a merge commit but is never one.
    #[must_use]
    pub fn is_merge(&self) -> bool {
        self.parent_count > 1 && !matches!(self.target, ChangeTarget::Stash(_))
    }

    /// Sum of added lines over all files.
    #[must_use]
    pub fn additions(&self) -> u32 {
        self.files
            .iter()
            .fold(0, |sum, file| sum.saturating_add(file.additions))
    }

    /// Sum of deleted lines over all files.
    #[must_use]
    pub fn deletions(&self) -> u32 {
        self.files
            .iter()
            .fold(0, |sum, file| sum.saturating_add(file.deletions))
    }
}

/// Kind of a line in a unified diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    /// Hunk header (`@@ … @@`).
    Hunk,
    /// Unchanged context line.
    Context,
    /// Added line.
    Added,
    /// Deleted line.
    Deleted,
}

/// One line of a unified diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    /// Line kind.
    pub kind: DiffLineKind,
    /// Line number in the old file, if the line exists there.
    pub old_line: Option<u32>,
    /// Line number in the new file, if the line exists there.
    pub new_line: Option<u32>,
    /// Line text, without the `+`/`-`/space marker or line ending.
    pub text: String,
    /// The line ends with `\r\n` (the `\r` is not part of `text`).
    pub crlf: bool,
    /// git reported `\ No newline at end of file` after this line: it is
    /// the last line of its file and has no line ending.
    pub missing_newline: bool,
}

impl DiffLine {
    /// A line ending with `\n`.
    #[must_use]
    pub fn new(
        kind: DiffLineKind,
        old_line: Option<u32>,
        new_line: Option<u32>,
        text: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            old_line,
            new_line,
            text: text.into(),
            crlf: false,
            missing_newline: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(additions: u32, deletions: u32) -> FileChange {
        FileChange {
            path: "a".into(),
            old_path: None,
            kind: ChangeKind::Modified,
            additions,
            deletions,
        }
    }

    fn details(parent_count: usize, files: Vec<FileChange>) -> ChangeDetails {
        ChangeDetails {
            target: ChangeTarget::Commit("abc".into()),
            short_id: "abc".into(),
            subject: String::new(),
            body: String::new(),
            author: String::new(),
            author_email: String::new(),
            date: String::new(),
            parent_count,
            files,
        }
    }

    #[test]
    fn totals_sum_all_files() {
        let details = details(1, vec![file(3, 1), file(2, 0)]);
        assert_eq!(details.additions(), 5);
        assert_eq!(details.deletions(), 1);
    }

    #[test]
    fn totals_saturate() {
        let details = details(1, vec![file(u32::MAX, 0), file(1, 0)]);
        assert_eq!(details.additions(), u32::MAX);
    }

    #[test]
    fn merge_has_more_than_one_parent() {
        assert!(details(2, vec![]).is_merge());
        assert!(!details(1, vec![]).is_merge());
        assert!(!details(0, vec![]).is_merge());
    }

    #[test]
    fn stash_is_never_a_merge() {
        let mut stash = details(3, vec![]);
        stash.target = ChangeTarget::Stash("abc".into());
        assert!(!stash.is_merge());
    }
}
