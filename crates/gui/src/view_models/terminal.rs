//! View models for the bottom panel: the terminal and the Git output tab.

use cherry_git_domain::MouseButton;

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
    /// The shape drawn instead of `text`, for characters the terminal draws
    /// itself (block elements, Powerline separators).
    pub glyph: Option<CellGlyph>,
}

/// A character drawn as a shape filling its terminal cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellGlyph {
    /// SVG path commands in an 8 × 8 box stretched to the cell.
    pub path: &'static str,
    /// Drawn as a thin outline rather than filled.
    pub stroked: bool,
    /// Opacity in percent (below 100 for shade characters).
    pub opacity_percent: u8,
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
    /// Selected columns: start (included) and end (excluded).
    pub selected: Option<(u16, u16)>,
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
    /// How many rows the view is scrolled back (0: the live screen).
    pub scrollback_offset: usize,
    /// Rows of history above the live screen (0: no scrollbar).
    pub history_rows: usize,
    /// Some text is selected (it can be copied).
    pub has_selection: bool,
}

/// What the pointer did over the terminal grid, as reported by the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerAction {
    /// A button was pressed.
    Press(MouseButton),
    /// A button was released.
    Release(MouseButton),
    /// The pointer moved (with or without a button held).
    Move,
    /// The pointer interaction was interrupted (e.g. it left the window
    /// while a button was held).
    Cancel,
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

/// What an AI agent in a terminal tab is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentTabStateView {
    /// A shell tab.
    #[default]
    None,
    /// The agent is starting.
    Starting,
    /// Waiting for a request.
    Idle,
    /// Working on a request.
    Working,
    /// Waiting for the user's answer.
    Attention,
    /// Finished its turn.
    Done,
    /// The agent program ended.
    Exited,
}

/// One terminal session tab.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SessionTabView {
    /// Shown after the label from 2 on.
    pub number: u32,
    /// Agent product name; empty for a shell tab.
    pub agent: String,
    /// Worktree folder name the agent works in; empty: the repository.
    pub place: String,
    /// What the agent is doing.
    pub state: AgentTabStateView,
    /// A finished turn or question not yet seen.
    pub unread: bool,
}

/// An agent offered by the Agent button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentChoiceView {
    /// Which agent (for its logo).
    pub agent: cherry_git_domain::AiAgent,
    /// Product name.
    pub name: String,
    /// The agent chosen in the settings.
    pub is_default: bool,
    /// It can continue its most recent conversation.
    pub can_resume: bool,
}

/// Why the Agent button is disabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentUnavailableView {
    /// It is enabled.
    None,
    /// No repository is open.
    NoRepository,
    /// No agent is installed (or detection has not finished).
    #[default]
    NoAgents,
}

/// The Agent button and its menu.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentLauncherView {
    /// Installed agents, in display order.
    pub choices: Vec<AgentChoiceView>,
    /// Index in `choices` of the agent the button starts.
    pub default: Option<usize>,
    /// Why the button is disabled.
    pub unavailable: AgentUnavailableView,
}

/// Why the user is asked before agents are stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentStopKindView {
    /// Closing the agent's tab.
    #[default]
    CloseTab,
    /// Opening another repository while sessions are not kept.
    SwitchRepository,
    /// Quitting.
    Quit,
}

/// An agent listed before it is stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentStopRowView {
    /// Product name.
    pub name: String,
    /// Repository or worktree name.
    pub place: String,
    /// What it is doing.
    pub state: AgentTabStateView,
}

/// The stop confirmation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentStopView {
    /// Whether it is shown.
    pub open: bool,
    /// Why it asks.
    pub kind: AgentStopKindView,
    /// The agents that would stop.
    pub agents: Vec<AgentStopRowView>,
}

/// How to start an agent from the Agent menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentLaunchModeView {
    /// A new conversation.
    NewSession,
    /// The most recent conversation in the folder.
    Resume,
    /// A new conversation in a new worktree.
    Worktree,
}
