//! View model for the repository sidebar.

/// Workspace entry at the top of the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceKind {
    /// Uncommitted changes in the working tree.
    Changes,
    /// Commit history.
    History,
}

/// Collapsible group of repository objects in the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarSectionKind {
    /// Local branches.
    Branches,
    /// Remote-tracking branches.
    Remotes,
    /// Open pull requests.
    PullRequests,
    /// Tags.
    Tags,
    /// Stash entries.
    Stashes,
    /// Submodules.
    Submodules,
    /// Linked worktrees.
    Worktrees,
}

/// Kind of object a sidebar item represents (selects its icon).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarItemKind {
    /// The checked-out branch.
    Head,
    /// Another local branch.
    Branch,
    /// A remote-tracking branch.
    Remote,
    /// A pull request.
    PullRequest,
    /// A tag.
    Tag,
    /// A stash entry.
    Stash,
    /// A submodule.
    Submodule,
    /// A linked worktree.
    Worktree,
}

/// Color of a sidebar item's icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTint {
    /// Commit-graph lane color with this index.
    Lane(usize),
    /// Secondary foreground.
    Muted,
    /// Positive status color.
    Green,
    /// Tag color.
    Amber,
}

/// One entry of the workspace list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceItem {
    /// Which workspace view the entry opens.
    pub kind: WorkspaceKind,
    /// Number shown at the right (e.g. changed files); `None` hides it.
    pub count: Option<u32>,
    /// Whether this is the active workspace view.
    pub selected: bool,
}

/// One object listed in a sidebar section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarItem {
    /// What the item represents.
    pub kind: SidebarItemKind,
    /// Icon color.
    pub tint: SidebarTint,
    /// Display name (branch, tag, pull request title, ...).
    pub label: String,
    /// Short secondary text at the right (e.g. `↑1`, `#231`); may be empty.
    pub meta: String,
    /// Whether the item is highlighted as active.
    pub selected: bool,
}

/// A collapsible sidebar section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarSection {
    /// Which group this is (selects its title).
    pub kind: SidebarSectionKind,
    /// Whether the items are shown.
    pub expanded: bool,
    /// Objects in the section.
    pub items: Vec<SidebarItem>,
}

/// What the sidebar should display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarViewModel {
    /// Name of the open repository.
    pub repo_name: String,
    /// Location of the repository, as shown to the user.
    pub repo_path: String,
    /// One or two letters shown in the repository tile.
    pub repo_initials: String,
    /// Workspace entries (Changes, History).
    pub workspace: Vec<WorkspaceItem>,
    /// Repository object sections.
    pub sections: Vec<SidebarSection>,
    /// Minutes since the last sync with the remote.
    pub synced_minutes_ago: u32,
}
