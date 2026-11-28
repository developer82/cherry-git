//! Port for operations that change branches, history, or the stash.

use std::path::Path;

use cherry_git_domain::{BranchName, InProgressOperation, MergeMode, RemoteName, RemoteUrl};

use crate::ports::git_repository::GitError;

/// How an operation that combines histories ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegrationResult {
    /// Nothing to do: already up to date.
    UpToDate,
    /// Finished.
    Completed,
    /// Stopped with conflicts the user must resolve.
    Conflicts,
}

/// Creates branches and remotes, merges, rebases, stashes, and continues or aborts
/// unfinished operations.
///
/// Implementations block (they run git); never call them on the UI thread.
pub trait RepositoryOperations: Send + Sync {
    /// Creates branch `name` at `base` (a branch name or commit id) and
    /// checks it out when `switch` is set.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses (e.g. the branch exists) or fails.
    fn create_branch(
        &self,
        root: &Path,
        name: &BranchName,
        base: &str,
        switch: bool,
    ) -> Result<(), GitError>;

    /// Adds remote `name` pointing at `url` (does not fetch).
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses (e.g. the remote exists) or fails.
    fn add_remote(&self, root: &Path, name: &RemoteName, url: &RemoteUrl) -> Result<(), GitError>;

    /// Merges `branch` into the checked-out branch.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses (e.g. a fast-forward-only merge is not
    /// possible) or fails.
    fn merge(
        &self,
        root: &Path,
        branch: &str,
        mode: MergeMode,
        autostash: bool,
    ) -> Result<IntegrationResult, GitError>;

    /// Rebases the checked-out branch onto `onto`.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses or fails.
    fn rebase(
        &self,
        root: &Path,
        onto: &str,
        autostash: bool,
    ) -> Result<IntegrationResult, GitError>;

    /// Stashes uncommitted changes (with untracked files when
    /// `include_untracked` is set) under `message`, or git's default
    /// message.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git fails.
    fn stash_push(
        &self,
        root: &Path,
        message: Option<&str>,
        include_untracked: bool,
    ) -> Result<(), GitError>;

    /// Applies and drops the latest stash. On conflicts the stash is kept.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses (e.g. local changes would be
    /// overwritten) or fails.
    fn stash_pop(&self, root: &Path) -> Result<IntegrationResult, GitError>;

    /// Applies the stash whose commit id is `id`, and drops it when `pop`
    /// is set. The stash is kept on conflicts (and always without `pop`).
    ///
    /// # Errors
    ///
    /// A [`GitError`] if the stash no longer exists, or git refuses (e.g.
    /// local changes would be overwritten) or fails.
    fn stash_apply(&self, root: &Path, id: &str, pop: bool) -> Result<IntegrationResult, GitError>;

    /// Drops the stash whose commit id is `id`.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if the stash no longer exists or git fails.
    fn stash_drop(&self, root: &Path, id: &str) -> Result<(), GitError>;

    /// Unstages everything, keeping the working-tree changes.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git fails.
    fn unstage_all(&self, root: &Path) -> Result<(), GitError>;

    /// The unfinished operation, if any.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git fails.
    fn in_progress(&self, root: &Path) -> Result<Option<InProgressOperation>, GitError>;

    /// Continues `operation` after its conflicts were resolved (commits the
    /// merge, applies the next rebase commit, …) without opening an editor.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses (e.g. conflicts remain) or fails.
    fn continue_operation(
        &self,
        root: &Path,
        operation: &InProgressOperation,
    ) -> Result<IntegrationResult, GitError>;

    /// Abandons `operation`, restoring the state before it started.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git fails.
    fn abort_operation(&self, root: &Path, operation: &InProgressOperation)
    -> Result<(), GitError>;
}
