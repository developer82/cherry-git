//! Port for interactive terminal sessions (a shell in a pseudo-terminal).

use std::path::PathBuf;
use std::sync::Arc;

use cherry_git_domain::{AiAgent, GridPoint, ShellKind, TerminalScreen, TerminalSize};
use thiserror::Error;

/// Failures starting or talking to a terminal session.
#[derive(Debug, Error)]
pub enum TerminalError {
    /// The directory to start in does not exist.
    #[error("directory {} does not exist", .0.display())]
    MissingDirectory(PathBuf),
    /// The pseudo-terminal or the shell could not be started.
    #[error("could not start the shell: {0}")]
    Spawn(String),
    /// The program to run was not found (e.g. the agent was uninstalled).
    #[error("{0} is not installed")]
    ProgramNotFound(String),
    /// Reading from or writing to the session failed.
    #[error("terminal input/output failed")]
    Io(#[source] std::io::Error),
}

/// What to start a terminal session with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalLaunch {
    /// Directory the program starts in.
    pub working_directory: PathBuf,
    /// Initial grid size.
    pub size: TerminalSize,
    /// What runs in the session.
    pub program: TerminalProgram,
}

/// The program a terminal session runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TerminalProgram {
    /// The user's shell.
    #[default]
    Shell,
    /// An AI agent, interactively.
    Agent(AgentLaunch),
}

/// How to start an AI agent in a terminal session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentLaunch {
    /// The agent to run.
    pub agent: AiAgent,
    /// Continue the agent's most recent conversation in the folder (when
    /// the agent can; see [`AiAgent::resume_arguments`]).
    pub resume: bool,
    /// Identifies the session in the agent's progress reports (see
    /// [`AgentHookFeed`](crate::AgentHookFeed)).
    pub report_id: u64,
}

/// What happened in a session since the last
/// [`TerminalSession::take_activity`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TerminalActivity {
    /// The program printed something.
    pub output: bool,
    /// The program rang the bell or sent a terminal notification.
    pub alert: bool,
    /// The program's exit code, once it ended (reported every time).
    pub exit_code: Option<u32>,
}

/// Called (from any thread) when a session's screen changed or its shell
/// exited. Calls may be coalesced: one call can stand for many changes.
pub type TerminalChangeListener = Arc<dyn Fn() + Send + Sync>;

/// Starts terminal sessions running the user's shell.
pub trait TerminalLauncher: Send + Sync {
    /// Short name of the shell sessions run, e.g. `zsh`, for display.
    fn shell_name(&self) -> String;

    /// Family of the shell sessions run (decides command syntax and whether
    /// shell integration is available).
    fn shell_kind(&self) -> ShellKind {
        ShellKind::from_name(&self.shell_name())
    }

    /// Starts the shell in a new pseudo-terminal. `on_change` is called
    /// whenever the session's screen changes or its shell exits.
    ///
    /// # Errors
    ///
    /// [`TerminalError::Spawn`] if the pseudo-terminal or shell cannot be
    /// started.
    fn launch(
        &self,
        launch: &TerminalLaunch,
        on_change: TerminalChangeListener,
    ) -> Result<Box<dyn TerminalSession>, TerminalError>;
}

/// A running (or exited) shell in a pseudo-terminal.
///
/// Methods do not block on the shell: input is queued for a writer thread
/// and output is read on a reader thread. Dropping the session terminates
/// the shell.
pub trait TerminalSession: Send {
    /// Sends `bytes` to the shell as if typed.
    ///
    /// # Errors
    ///
    /// [`TerminalError::Io`] if the session can no longer take input.
    fn write(&mut self, bytes: &[u8]) -> Result<(), TerminalError>;

    /// Changes the grid size (the shell is told, so programs redraw).
    ///
    /// # Errors
    ///
    /// [`TerminalError::Io`] if the pseudo-terminal cannot be resized.
    fn resize(&mut self, size: TerminalSize) -> Result<(), TerminalError>;

    /// Scrolls the view `rows` rows back into history (negative: towards
    /// the live screen). The view stops at both ends.
    fn scroll(&mut self, rows: i32);

    /// Returns the view to the live screen.
    fn scroll_to_bottom(&mut self);

    /// Erases the screen and the scrollback, then asks the shell to redraw
    /// its prompt.
    fn clear(&mut self);

    /// What the terminal currently shows.
    fn screen(&self) -> TerminalScreen;

    /// The text of the cells from `start` to `end` (both included, absolute
    /// rows, see `TerminalScreen::first_row`), on the screen or in the
    /// history, with line breaks between rows that did not wrap.
    fn text_between(&mut self, start: GridPoint, end: GridPoint) -> String {
        let _ = (start, end);
        String::new()
    }

    /// What happened since the last call (cheaper than a [`Self::screen`]
    /// snapshot, for sessions not shown).
    fn take_activity(&mut self) -> TerminalActivity {
        TerminalActivity::default()
    }

    /// Ends the shell. Later calls do nothing.
    fn terminate(&mut self);
}
