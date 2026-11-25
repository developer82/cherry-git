//! View models for the bottom status bar.

use super::storage::DisplaySize;

/// What the status bar should display.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StatusBarViewModel {
    /// Whether a repository is open (its state is hidden otherwise).
    pub repository_open: bool,
    /// Checked-out branch name.
    pub branch_name: String,
    /// Local commits not on the upstream branch.
    pub ahead: u32,
    /// Upstream commits not on the local branch.
    pub behind: u32,
    /// Files with uncommitted changes (staged or not).
    pub changed_files: u32,
    /// Changed files that are staged for the next commit.
    pub staged_files: u32,
    /// Whether the agent can take requests.
    pub agent_ready: bool,
}

/// One size shown in the status bar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum SizeMetric {
    /// Turned off in the settings: not shown and not measured.
    #[default]
    Hidden,
    /// Being measured for the first time.
    Calculating,
    /// Measured.
    Known(DisplaySize),
    /// Could not be measured.
    Unavailable,
}

/// The repository and directory sizes shown in the status bar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RepositorySizeViewModel {
    /// Size of the git directory (what git downloaded and stores).
    pub repository: SizeMetric,
    /// Size of the whole working directory.
    pub directory: SizeMetric,
}
