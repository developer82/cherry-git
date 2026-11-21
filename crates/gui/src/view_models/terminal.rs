//! View models for the bottom panel: the terminal and the Git output tab.

/// Kind of a Git output line (selects its color).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalLineKind {
    /// A command that was run.
    Command,
    /// Ordinary output.
    Output,
    /// Output reporting success.
    Success,
    /// Output reporting an error.
    Error,
}

/// One line of the Git output tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalLine {
    /// Line kind.
    pub kind: TerminalLineKind,
    /// Line text.
    pub text: String,
}

/// A color in the terminal grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalColorView {
    /// The theme's terminal text color.
    DefaultForeground,
    /// The theme's terminal background color.
    DefaultBackground,
    /// Themed ANSI color 0–15.
    Ansi(u8),
    /// Exact color.
    Rgb(u8, u8, u8),
}

/// Cells of one row drawn with one style.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)] // Independent text attributes.
pub struct TerminalRunView {
    /// First column.
    pub column: u16,
    /// Number of cells.
    pub width: u16,
    /// Text.
    pub text: String,
    /// Text color (after applying inverse video).
    pub foreground: TerminalColorView,
    /// Background color (after applying inverse video).
    pub background: TerminalColorView,
    /// Bold.
    pub bold: bool,
    /// Italic.
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// Dim.
    pub dim: bool,
}

impl TerminalRunView {
    /// Whether the background differs from the terminal's (must be painted).
    #[must_use]
    pub fn has_background(&self) -> bool {
        self.background != TerminalColorView::DefaultBackground
    }
}

/// One row of the terminal grid.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TerminalRowView {
    /// Styled runs, left to right.
    pub runs: Vec<TerminalRunView>,
}

/// The cursor and the character under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalCursorView {
    /// Row.
    pub row: u16,
    /// Column.
    pub column: u16,
    /// Character under the cursor (empty for a blank cell).
    pub text: String,
}

/// What the terminal grid shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TerminalScreenViewModel {
    /// Rows, top to bottom.
    pub rows: Vec<TerminalRowView>,
    /// The cursor, when shown.
    pub cursor: Option<TerminalCursorView>,
    /// The view is scrolled back into history.
    pub scrolled_back: bool,
}

/// State of the terminal session.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum TerminalStatusView {
    /// No session (no repository open).
    #[default]
    Idle,
    /// The shell is starting.
    Starting,
    /// The shell is running.
    Running,
    /// The shell exited with this code.
    Exited(u32),
    /// The shell could not start, for this reason.
    Failed(String),
}

/// Tabs of the bottom panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TerminalTabView {
    /// The interactive terminal.
    #[default]
    Shell,
    /// Commands the application ran with git.
    GitOutput,
}
