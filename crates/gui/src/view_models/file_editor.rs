//! View model for the quick editor dialog.

use cherry_git_domain::SyntaxStyle;

/// What the active tab shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditorLoad {
    /// Being read.
    #[default]
    Loading,
    /// Read; the text is editable.
    Ready,
    /// Not in the working tree.
    Missing,
    /// Larger than the editor accepts.
    TooLarge,
    /// A binary file.
    Binary,
    /// Not UTF-8 text.
    NotText,
    /// Reading failed.
    Failed,
}

/// A question shown above the editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditorPrompt {
    /// None.
    #[default]
    None,
    /// Closing the tab at this index loses unsaved changes.
    DiscardTab(usize),
    /// The active file changed on disk since it was opened.
    ChangedOnDisk,
    /// Discarding the active tab's unsaved changes.
    DiscardEdits,
}

/// One open file in the tab strip.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EditorTabView {
    /// Shown name.
    pub title: String,
    /// Repository path.
    pub path: String,
    /// Has unsaved changes.
    pub dirty: bool,
}

/// The dialog's chrome (everything but the text and its colors).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileEditorViewModel {
    /// Whether the dialog is open.
    pub open: bool,
    /// Open files.
    pub tabs: Vec<EditorTabView>,
    /// Index of the active tab.
    pub active: Option<usize>,
    /// What the active tab shows.
    pub load: EditorLoad,
    /// The active file's language, or empty.
    pub language: String,
    /// The active file's line ending, e.g. "LF".
    pub line_ending: String,
    /// A save is running.
    pub saving: bool,
    /// The last save of the active file failed.
    pub save_failed: bool,
    /// The question shown, if any.
    pub prompt: EditorPrompt,
    /// File named by the prompt.
    pub prompt_file: String,
}

/// Part of a line drawn in one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeRun {
    /// The style drawn.
    pub style: SyntaxStyle,
    /// The line up to the style's last character, other characters
    /// replaced by blanks of the same width.
    pub text: String,
}

/// How a line differs from the file in the last commit (the change marker
/// beside its number).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineChangeMark {
    /// Unchanged (or not known).
    #[default]
    None,
    /// A new line.
    Added,
    /// A line that replaces committed lines.
    Modified,
}

/// One line in view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeLine {
    /// The line (0-based).
    pub index: usize,
    /// One run per style the line uses.
    pub runs: Vec<CodeRun>,
    /// How the line differs from the last commit.
    pub mark: LineChangeMark,
    /// Whether committed lines were deleted just above the line.
    pub deleted_above: bool,
    /// Whether committed lines were deleted just below the line (only the
    /// last line: deletions elsewhere show above the next line).
    pub deleted_below: bool,
}

/// The colored text of the lines in view.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CodeView {
    /// First line covered (0-based).
    pub first_line: usize,
    /// The lines covered, in order.
    pub lines: Vec<CodeLine>,
    /// Lines in the file.
    pub line_count: usize,
}
