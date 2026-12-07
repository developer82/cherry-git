//! View model for the repository sidebar.

/// Workspace entry at the top of the sidebar, and the screen it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkspaceKind {
    /// Repository insights.
    Dashboard,
    /// The repository's README.
    Readme,
    /// Uncommitted changes in the working tree.
    Changes,
    /// Commit history.
    #[default]
    History,
    /// The Welcome screen, opened from the View menu (not a sidebar entry).
    Welcome,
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
    /// Commits the user bookmarked.
    Bookmarks,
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
    /// A folder (tag folders, or branch name folders).
    Folder,
    /// A bookmarked commit.
    Bookmark,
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
    /// Nesting level inside tag or branch folders (0 at the top).
    pub depth: usize,
    /// For a folder, whether it shows its contents; `None` for other items.
    pub expanded: Option<bool>,
    /// Inside a collapsed folder: kept (so collapsing animates) but not
    /// shown.
    pub hidden: bool,
    /// How long ago the object was made (stashes), shown at the right in
    /// place of `meta`; [`SyncAge::Never`] for none.
    pub age: SyncAge,
    /// Commits a local branch is ahead of and behind its upstream: `↑ 2`
    /// and `↓ 3` pills at the end of the row, each only when non-zero. Zero for
    /// every other item and for branches level with (or without) an
    /// upstream.
    pub upstream: cherry_git_domain::AheadBehind,
    /// Uncommitted changes of the working tree, shown on the checked-out
    /// branch only (`5 files +128 −34`); `None` for every other item and
    /// when the working tree is clean.
    pub working_changes: Option<WorkingChanges>,
}

/// Size of the uncommitted changes, as shown on the checked-out branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkingChanges {
    /// Changed files, including untracked ones.
    pub files: u32,
    /// Lines added.
    pub added: u32,
    /// Lines deleted.
    pub deleted: u32,
}

impl WorkingChanges {
    /// The changes `status` summarizes; `None` for a clean working tree.
    #[must_use]
    pub fn from_status(status: &cherry_git_domain::WorkingTreeStatus) -> Option<Self> {
        (!status.is_clean()).then_some(Self {
            files: status.changed,
            added: status.lines.added,
            deleted: status.lines.deleted,
        })
    }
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
    /// Remotes section of a repository without remotes: shows a message
    /// and a way to add one instead of items.
    pub no_remotes: bool,
}

impl SidebarSection {
    /// Number of objects listed: every item except folder rows.
    #[must_use]
    pub fn object_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.kind != SidebarItemKind::Folder)
            .count()
    }
}

/// A repository in the repository menu's recent list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentRepositoryItem {
    /// Repository name (its folder name).
    pub name: String,
    /// Location, as shown to the user.
    pub path: String,
    /// Checked-out branch; empty when unknown or detached.
    pub branch: String,
    /// Whether this is the open repository.
    pub current: bool,
    /// Whether the user pinned it to the top of the list.
    pub pinned: bool,
    /// What its AI agent tabs are doing, when it needs mentioning (see
    /// `TerminalController::repository_agent_states`).
    pub agent: super::AgentTabStateView,
}

/// Why a repository could not be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepositoryErrorKind {
    /// git is not installed or not on the `PATH`.
    GitNotFound,
    /// The folder does not exist.
    MissingDirectory,
    /// The folder is not inside a git working tree.
    NotARepository,
    /// Any other failure.
    Failed,
}

/// An error note shown under the repository card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryErrorView {
    /// What went wrong.
    pub kind: RepositoryErrorKind,
    /// The folder that could not be opened, as shown to the user.
    pub path: String,
}

/// Time since the repository last fetched from a remote, rounded down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SyncAge {
    /// Never fetched (or unknown).
    #[default]
    Never,
    /// Less than an hour: whole minutes.
    Minutes(u32),
    /// Less than a day: whole hours.
    Hours(u32),
    /// A day or more: whole days.
    Days(u32),
}

/// What the sidebar should display.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SidebarViewModel {
    /// Whether a repository is open.
    pub has_repository: bool,
    /// Whether the Files entry (the file tree) is offered.
    pub files: bool,
    /// Whether a repository is being opened.
    pub loading: bool,
    /// Name of the open repository (or the one being opened); empty if none.
    pub repo_name: String,
    /// Location of the repository, as shown to the user.
    pub repo_path: String,
    /// One or two letters shown in the repository tile.
    pub repo_initials: String,
    /// Recent repositories for the repository menu, most recent first.
    pub recent: Vec<RecentRepositoryItem>,
    /// Why the last repository could not be opened, if it failed.
    pub error: Option<RepositoryErrorView>,
    /// Workspace entries (Changes, History).
    pub workspace: Vec<WorkspaceItem>,
    /// Repository object sections.
    pub sections: Vec<SidebarSection>,
    /// Time since the last fetch.
    pub sync: SyncAge,
    /// Every tag folder as "Parent / Child", in tree order (the "Move to"
    /// menu).
    pub folder_targets: Vec<String>,
    /// The checked-out branch (Merge in a branch's context menu); empty
    /// without a repository or with a detached `HEAD`.
    pub current_branch: String,
    /// Row of the Worktrees section that is the open repository (it cannot
    /// be deleted from itself), if one is.
    pub open_worktree: Option<usize>,
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::{LineCounts, WorkingTreeStatus};

    use super::WorkingChanges;

    #[test]
    fn working_changes_summarize_a_dirty_tree() {
        let status = WorkingTreeStatus {
            changed: 5,
            staged: 2,
            lines: LineCounts {
                added: 128,
                deleted: 34,
            },
            ..WorkingTreeStatus::default()
        };
        assert_eq!(
            WorkingChanges::from_status(&status),
            Some(WorkingChanges {
                files: 5,
                added: 128,
                deleted: 34,
            })
        );
    }

    #[test]
    fn a_clean_tree_has_no_working_changes() {
        assert_eq!(
            WorkingChanges::from_status(&WorkingTreeStatus::default()),
            None
        );
    }
}
