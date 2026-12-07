//! View model for the inspector's commit details: summary, changed files,
//! and the diff of the selected file.

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    /// Modified.
    Modified,
    /// Added.
    Added,
    /// Deleted.
    Deleted,
}

/// A changed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// How the file changed.
    pub status: FileStatus,
    /// Directory part of the path, with trailing separator (may be empty).
    pub dir: String,
    /// File name.
    pub name: String,
    /// Added lines.
    pub additions: u32,
    /// Deleted lines.
    pub deletions: u32,
    /// Whether the file's diff is the one shown.
    pub selected: bool,
}

/// Kind of a diff line.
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
    /// Line text, without the `+`/`-` marker.
    pub text: String,
    /// An added line ending in spaces or tabs where `.editorconfig` asks to
    /// trim trailing whitespace.
    pub trailing_whitespace: bool,
}

/// What the repository's `.editorconfig` says about the shown diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffEditorNotes {
    /// Column of the `max_line_length` guide, if any.
    pub guide_column: Option<u16>,
    /// Added lines use other line endings than `end_of_line`.
    pub line_ending_mismatch: bool,
    /// The file's last line has no newline but `insert_final_newline` asks
    /// for one.
    pub missing_final_newline: bool,
    /// A byte-order mark does not match `charset`.
    pub charset_mismatch: bool,
}

/// What the commit details pane should display.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommitDetailViewModel {
    /// Whether these are the uncommitted changes rather than a commit.
    pub working_tree: bool,
    /// Commit subject.
    pub title: String,
    /// Commit subject as inline Markdown, with description links.
    pub title_markdown: String,
    /// Commit message after the subject, as written (screen readers).
    pub body: String,
    /// Lines of the body as inline Markdown, with description links; blank
    /// lines are empty.
    pub body_lines: Vec<String>,
    /// Author name.
    pub author: String,
    /// Author email address, normalized for photo lookups; empty when
    /// unusable (and for the working tree).
    pub author_email: String,
    /// Author initials for the avatar.
    pub initials: String,
    /// Avatar color index.
    pub avatar: usize,
    /// Relative or short date.
    pub date: String,
    /// Abbreviated commit id.
    pub sha: String,
    /// Whether the commit is a merge.
    pub is_merge: bool,
    /// Whether these are a stash entry's changes (offering Apply, Pop, and
    /// Delete instead of the commit actions).
    pub stash: bool,
    /// Whether these are the working directory's differences from the
    /// commit (no commit actions apply).
    pub comparison: bool,
    /// Changed files.
    pub files: Vec<FileChange>,
    /// Sum of added lines over all files.
    pub additions: u32,
    /// Sum of deleted lines over all files.
    pub deletions: u32,
    /// Path of the file whose diff is shown.
    pub diff_path: String,
    /// Diff of that file.
    pub diff: Vec<DiffLine>,
    /// What `.editorconfig` says about that diff.
    pub editor: DiffEditorNotes,
    /// That diff side by side; empty unless diffs are shown side by side.
    pub split_diff: Vec<SplitDiffRow>,
}

/// One side of a [`SplitDiffRow`]: a line of the old or new file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitDiffCell {
    /// [`DiffLineKind::Context`], [`DiffLineKind::Deleted`] (old side), or
    /// [`DiffLineKind::Added`] (new side).
    pub kind: DiffLineKind,
    /// Line number in its file.
    pub line: Option<u32>,
    /// Line text.
    pub text: String,
    /// See [`DiffLine::trailing_whitespace`].
    pub trailing_whitespace: bool,
}

/// One row of a side-by-side diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitDiffRow {
    /// A hunk header across both sides: its text and which hunk header of
    /// the diff it is (counted from 0).
    Hunk { text: String, ordinal: usize },
    /// A line of the old file (left) and of the new file (right); a side is
    /// `None` where the other side has a line with no counterpart.
    Lines {
        old: Option<SplitDiffCell>,
        new: Option<SplitDiffCell>,
    },
}
