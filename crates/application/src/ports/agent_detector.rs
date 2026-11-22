//! Port for finding which AI agents are installed.

use std::collections::BTreeSet;

use cherry_git_domain::AiAgent;

/// Finds the AI agent command-line tools installed on this computer.
///
/// Implementations may block (they search the filesystem and may start a
/// shell); callers must run them off the UI thread.
pub trait AgentDetector: Send + Sync {
    /// The agents that are installed. An agent whose presence cannot be
    /// determined counts as not installed.
    fn installed_agents(&self) -> BTreeSet<AiAgent>;
}
