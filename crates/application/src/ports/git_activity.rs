//! Port through which git adapters report the commands they run.

use std::time::Duration;

/// A git command the application ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommandRecord {
    /// Arguments after `git` that describe the command (internal options
    /// added by the adapter are left out).
    pub arguments: Vec<String>,
    /// Exit code; `None` if git could not be started or was killed.
    pub exit_code: Option<i32>,
    /// How long the command ran.
    pub duration: Duration,
    /// What git wrote to its error output (trimmed, possibly shortened).
    pub error_output: String,
}

impl GitCommandRecord {
    /// Whether the command succeeded.
    #[must_use]
    pub fn succeeded(&self) -> bool {
        self.exit_code == Some(0)
    }
}

/// Receives a record of every git command run. Called on the thread that
/// ran the command; implementations must return quickly.
pub trait GitActivityObserver: Send + Sync {
    /// Records one finished command.
    fn record(&self, record: GitCommandRecord);
}
