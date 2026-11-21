//! View model for the terminal in the bottom panel.

/// Kind of a terminal line (selects its color).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalLineKind {
    /// A command typed at the prompt.
    Command,
    /// Ordinary output.
    Output,
    /// Output reporting success.
    Success,
    /// Output reporting an error.
    Error,
}

/// One line of terminal scrollback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalLine {
    /// Line kind.
    pub kind: TerminalLineKind,
    /// Line text.
    pub text: String,
}

/// What the terminal should display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalViewModel {
    /// Shell name shown on the session tab, e.g. `zsh`.
    pub shell: String,
    /// Repository name shown on the session tab and in the prompt.
    pub repo_name: String,
    /// Branch shown in the prompt.
    pub branch: String,
    /// Scrollback, oldest first.
    pub lines: Vec<TerminalLine>,
}
