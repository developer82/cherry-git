//! A point-in-time view of a git repository: the [`RepositorySnapshot`]
//! entity and the objects it contains.

use std::path::PathBuf;
use std::time::SystemTime;

use crate::value_objects::operations::InProgressOperation;

/// What `HEAD` points at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Head {
    /// A local branch is checked out.
    Branch(String),
    /// A commit is checked out directly (detached `HEAD`); holds its id.
    Detached(String),
    /// A branch with no commits yet is checked out (new repository).
    Unborn(String),
}

impl Head {
    /// The checked-out branch name, if a branch is checked out.
    #[must_use]
    pub fn branch_name(&self) -> Option<&str> {
        match self {
            Self::Branch(name) | Self::Unborn(name) => Some(name),
            Self::Detached(_) => None,
        }
    }
}

/// Commits ahead of and behind an upstream branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AheadBehind {
    /// Local commits not on the upstream.
    pub ahead: u32,
    /// Upstream commits not on the local branch.
    pub behind: u32,
}

impl AheadBehind {
    /// Whether the branch and its upstream differ (either count is not
    /// zero).
    #[must_use]
    pub fn is_diverging(&self) -> bool {
        self.ahead > 0 || self.behind > 0
    }
}

/// Relationship of a local branch to its upstream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpstreamState {
    /// The branch has no upstream.
    None,
    /// The upstream exists; counts of diverging commits.
    Tracking(AheadBehind),
    /// The upstream is configured but no longer exists.
    Gone,
}

/// A local branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalBranch {
    /// Short name, e.g. `feature/x`.
    pub name: String,
    /// Id of the commit the branch points at.
    pub tip: String,
    /// Upstream relationship.
    pub upstream: UpstreamState,
}

/// A remote-tracking branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranch {
    /// Short name including the remote, e.g. `origin/main`.
    pub name: String,
    /// Id of the commit the branch points at.
    pub tip: String,
}

/// A tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    /// Tag name.
    pub name: String,
    /// Id of the tagged commit (annotated tags are peeled).
    pub target: String,
    /// Creation date as formatted by git (`YYYY-MM-DD`); may be empty.
    pub date: String,
}

/// A stash entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
    /// Position in the stash list (0 is the newest).
    pub index: u32,
    /// Full id of the stash commit.
    pub id: String,
    /// When the stash was made, if git reported it.
    pub created: Option<SystemTime>,
    /// Stash message.
    pub message: String,
}

/// A submodule registered in the repository's index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submodule {
    /// Path of the submodule within the repository.
    pub path: String,
    /// Id of the commit the repository records for the submodule.
    pub commit: String,
}

/// A linked worktree (the main worktree is not listed).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    /// Location of the worktree.
    pub path: PathBuf,
    /// Branch checked out there, if any (`None` when detached).
    pub branch: Option<String>,
}

/// A commit in the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commit {
    /// Full commit id.
    pub id: String,
    /// Abbreviated commit id.
    pub short_id: String,
    /// Full parent ids, first parent first.
    pub parents: Vec<String>,
    /// Author name.
    pub author: String,
    /// Author email address, as recorded in the commit (may be empty).
    pub author_email: String,
    /// Author date as formatted by git in local time (`YYYY-MM-DD HH:MM`).
    pub date: String,
    /// First line of the commit message.
    pub subject: String,
}

/// Lines added and deleted by a set of changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LineCounts {
    /// Lines added.
    pub added: u32,
    /// Lines deleted.
    pub deleted: u32,
}

/// Summary of uncommitted changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorkingTreeStatus {
    /// Files with any change, staged or not, including untracked files.
    pub changed: u32,
    /// Files with staged changes.
    pub staged: u32,
    /// Untracked files (included in `changed`).
    pub untracked: u32,
    /// Files with unresolved conflicts (included in `changed`).
    pub conflicted: u32,
    /// Lines changed against `HEAD`, staged and unstaged together; every
    /// line of an untracked file counts as added, binary files count none.
    pub lines: LineCounts,
}

impl WorkingTreeStatus {
    /// Whether there are no uncommitted changes.
    #[must_use]
    pub fn is_clean(&self) -> bool {
        self.changed == 0
    }
}

/// Everything shown about an open repository, read at one point in time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositorySnapshot {
    /// Top-level directory of the working tree.
    pub root: PathBuf,
    /// What is checked out.
    pub head: Head,
    /// Id of the checked-out commit; `None` for an unborn branch.
    pub head_commit: Option<String>,
    /// Ahead/behind counts of the checked-out branch against its upstream.
    pub upstream: Option<AheadBehind>,
    /// Commits on the checked-out branch that no remote-tracking branch
    /// contains, i.e. what a first push would publish. Set only when the
    /// branch has no upstream and the repository has a remote; `None`
    /// otherwise (with an upstream, `upstream.ahead` is the count to push).
    pub unpublished_commits: Option<u32>,
    /// Full ids of the commits on the checked-out branch that Push would
    /// send, newest first: those ahead of the upstream or, without an
    /// upstream, those no remote-tracking branch contains. Empty when there
    /// is nothing to push, no remote, or `HEAD` is detached; capped at the
    /// history limit.
    pub unpushed_commit_ids: Vec<String>,
    /// Local branches.
    pub local_branches: Vec<LocalBranch>,
    /// Remote-tracking branches.
    pub remote_branches: Vec<RemoteBranch>,
    /// Tags.
    pub tags: Vec<Tag>,
    /// Stash entries, newest first.
    pub stashes: Vec<Stash>,
    /// Submodules.
    pub submodules: Vec<Submodule>,
    /// Linked worktrees.
    pub worktrees: Vec<Worktree>,
    /// History, newest first (each commit before its parents), possibly
    /// truncated to a maximum number of commits.
    pub commits: Vec<Commit>,
    /// Uncommitted changes.
    pub working_tree: WorkingTreeStatus,
    /// When the repository last fetched from a remote, if ever.
    pub last_fetch: Option<SystemTime>,
    /// URL of the main remote (`origin`, or the first remote), if any.
    pub remote_url: Option<String>,
    /// Names of the configured remotes.
    pub remotes: Vec<String>,
    /// A merge, rebase, or stash apply left unfinished, if any.
    pub operation: Option<InProgressOperation>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diverging_when_either_count_is_not_zero() {
        assert!(!AheadBehind::default().is_diverging());
        assert!(
            AheadBehind {
                ahead: 1,
                behind: 0
            }
            .is_diverging()
        );
        assert!(
            AheadBehind {
                ahead: 0,
                behind: 3
            }
            .is_diverging()
        );
        assert!(
            AheadBehind {
                ahead: 2,
                behind: 3
            }
            .is_diverging()
        );
    }

    #[test]
    fn branch_name_is_absent_only_when_detached() {
        assert_eq!(Head::Branch("main".into()).branch_name(), Some("main"));
        assert_eq!(Head::Unborn("trunk".into()).branch_name(), Some("trunk"));
        assert_eq!(Head::Detached("abc".into()).branch_name(), None);
    }

    #[test]
    fn working_tree_is_clean_without_changes() {
        assert!(WorkingTreeStatus::default().is_clean());
        assert!(
            !WorkingTreeStatus {
                changed: 1,
                ..WorkingTreeStatus::default()
            }
            .is_clean()
        );
    }
}
