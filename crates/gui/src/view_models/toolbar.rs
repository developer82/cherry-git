//! View model for the main toolbar.

/// Repository action requested from the toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarAction {
    /// Open the branch switcher.
    SwitchBranch,
    /// Fetch from all remotes.
    Fetch,
    /// Pull the current branch.
    Pull,
    /// Push the current branch.
    Push,
    /// Create a new branch.
    CreateBranch,
    /// Merge another branch into the current one.
    Merge,
    /// Rebase the current branch.
    Rebase,
    /// Stash uncommitted changes.
    Stash,
    /// Pop the latest stash.
    Pop,
}

/// What the toolbar should display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolbarViewModel {
    /// Whether a repository is open (repository actions are enabled).
    pub repository_open: bool,
    /// Checked-out branch name.
    pub branch_name: String,
    /// Local commits not yet pushed (shown as a badge on Push when non-zero).
    pub unpushed_commits: u32,
    /// Whether the Terminal panel is shown.
    pub terminal_open: bool,
    /// Whether the Agent panel is shown.
    pub agent_open: bool,
    /// Whether a branch switch is running (the branch chip is disabled).
    pub switching_branch: bool,
}
