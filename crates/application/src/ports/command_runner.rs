//! Port for running a command line the user approved, in the background.

use std::path::Path;

use thiserror::Error;

use crate::ports::cancellation::CancellationToken;

/// How a background command ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandExit {
    /// Exit code; `None` when it was stopped or killed by a signal.
    pub exit_code: Option<i32>,
    /// The end of its combined output (standard output and error), without
    /// terminal escape sequences.
    pub output: String,
    /// Whether it was stopped by cancellation.
    pub stopped: bool,
}

/// Why a command could not be run.
#[derive(Debug, Error)]
pub enum CommandRunError {
    /// The shell could not be started.
    #[error("could not start the command")]
    Io(#[source] std::io::Error),
}

/// Runs command lines through the user's shell, without a terminal: no
/// input, editors and prompts turned off, credentials asked in the app.
///
/// Calls block until the command ends; run them off the UI thread.
pub trait CommandRunner: Send + Sync {
    /// Runs `command` in `directory`, calling `output` with each piece of
    /// output as it arrives (from the calling thread).
    ///
    /// # Errors
    ///
    /// [`CommandRunError`] when the shell cannot be started.
    fn run(
        &self,
        command: &str,
        directory: &Path,
        cancel: &CancellationToken,
        output: &dyn Fn(&str),
    ) -> Result<CommandExit, CommandRunError>;
}
