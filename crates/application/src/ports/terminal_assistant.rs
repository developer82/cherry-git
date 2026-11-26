//! Port for asking an AI agent command-line tool a one-shot question.

use std::path::Path;
use std::time::Duration;

use cherry_git_domain::AiAgent;
use thiserror::Error;

use crate::ports::cancellation::CancellationToken;

/// What the agent may do on its own while answering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolAccess {
    /// No access to the repository: the agent runs in an empty folder with
    /// its tools restricted as far as it allows.
    None,
    /// Read (never write) files of the working directory; no commands.
    ReadOnly,
    /// As [`Self::ReadOnly`], plus read-only git commands (`git log`,
    /// `git show`, `git diff`, …) where the agent can be limited to them.
    ReadOnlyGit,
}

impl ToolAccess {
    /// Whether the agent may look at the repository at all.
    #[must_use]
    pub fn reads_repository(self) -> bool {
        self != Self::None
    }
}

/// What a working agent is doing, reported while it answers (only by
/// agents whose output can be followed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentActivity {
    /// Reading a file; its path.
    Reading(String),
    /// Searching files; the pattern.
    Searching(String),
    /// Running a (read-only) command; the command.
    Running(String),
    /// Thinking or writing its answer.
    Thinking,
}

/// How far an agent's own tools can be restricted when it runs headless.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSandbox {
    /// Tools can be limited to reading files.
    ReadOnly,
    /// Tools cannot be limited reliably: the agent only ever runs in an
    /// empty folder, and is not shown terminal output.
    Unrestricted,
}

/// One question for an agent.
#[derive(Debug, Clone, Copy)]
pub struct AgentQuestion<'a> {
    /// The agent to ask.
    pub agent: AiAgent,
    /// The full prompt.
    pub prompt: &'a str,
    /// What the agent may do.
    pub access: ToolAccess,
    /// The repository folder (used only when [`ToolAccess::reads_repository`]).
    pub working_directory: &'a Path,
    /// Longest time to wait for the answer.
    pub timeout: Duration,
}

/// Why an agent gave no answer.
#[derive(Debug, Error)]
pub enum AgentError {
    /// The agent's program was not found.
    #[error("the AI agent is not installed")]
    NotInstalled,
    /// The agent did not answer within the time limit.
    #[error("the AI agent did not answer in time")]
    TimedOut,
    /// The request was cancelled.
    #[error("the request was cancelled")]
    Cancelled,
    /// The agent exited with an error; holds a short summary of its error
    /// output.
    #[error("the AI agent failed: {0}")]
    Failed(String),
    /// The agent could not be started or talked to.
    #[error("could not run the AI agent")]
    Io(#[source] std::io::Error),
}

/// Runs AI agent command-line tools non-interactively.
///
/// Calls block until the agent answers; run them off the UI thread.
pub trait TerminalAssistant: Send + Sync {
    /// How far `agent`'s tools can be restricted.
    fn sandbox(&self, agent: AiAgent) -> AgentSandbox;

    /// Asks `question` and returns the agent's raw answer text.
    ///
    /// # Errors
    ///
    /// [`AgentError`] when the agent is missing, fails, times out, or
    /// `cancel` is triggered.
    fn ask(
        &self,
        question: &AgentQuestion<'_>,
        cancel: &CancellationToken,
    ) -> Result<String, AgentError>;

    /// As [`Self::ask`], calling `progress` with what the agent is doing
    /// (from the calling thread) when the agent reports it. The default
    /// reports nothing.
    ///
    /// # Errors
    ///
    /// As [`Self::ask`].
    fn ask_with_progress(
        &self,
        question: &AgentQuestion<'_>,
        cancel: &CancellationToken,
        progress: &dyn Fn(AgentActivity),
    ) -> Result<String, AgentError> {
        let _ = progress;
        self.ask(question, cancel)
    }
}
