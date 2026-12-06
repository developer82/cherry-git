//! Port for operations that change branches, history, or the stash.

use std::path::Path;

use cherry_git_domain::{
    ArchiveFormat, BranchName, InProgressOperation, MergeMode, RemoteName, RemoteUrl, ResetMode,
    TagName,
};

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

/// How deleting a local branch ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchDeletion {
    /// The branch was deleted.
    Deleted,
    /// Git kept the branch: it has commits that are neither on its upstream
    /// nor on `HEAD`. Deleting it anyway needs `force`.
    NotFullyMerged,
}

/// Creates and deletes branches, creates tags and remotes, merges, rebases, resets, reverts,
/// cherry-picks, stashes, exports commits, and continues or aborts unfinished
/// operations.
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

    /// Deletes local branch `name`. Without `force`, git keeps a branch
    /// whose commits are not merged ([`BranchDeletion::NotFullyMerged`]);
    /// with `force` it deletes it anyway. The checked-out branch is never
    /// deleted.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses for another reason (e.g. the branch is
    /// checked out) or fails.
    fn delete_branch(
        &self,
        root: &Path,
        name: &BranchName,
        force: bool,
    ) -> Result<BranchDeletion, GitError>;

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

    /// Tags `commit` as `name`: an annotated tag when `message` is given,
    /// otherwise a lightweight one.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses (e.g. the tag exists) or fails.
    fn create_tag(
        &self,
        root: &Path,
        name: &TagName,
        commit: &str,
        message: Option<&str>,
    ) -> Result<(), GitError>;

    /// Moves the checked-out branch to `commit` with `mode`.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses or fails.
    fn reset(&self, root: &Path, commit: &str, mode: ResetMode) -> Result<(), GitError>;

    /// Creates a commit undoing `commit` (against its first parent when it
    /// is a merge). With `no_commit`, the undo is only staged.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses (e.g. local changes would be
    /// overwritten) or fails.
    fn revert(
        &self,
        root: &Path,
        commit: &str,
        no_commit: bool,
    ) -> Result<IntegrationResult, GitError>;

    /// Applies `commit` on top of the checked-out branch (against its first
    /// parent when it is a merge).
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses (e.g. local changes would be
    /// overwritten) or fails.
    fn cherry_pick(&self, root: &Path, commit: &str) -> Result<IntegrationResult, GitError>;

    /// Writes the files of `commit` to `destination` as `format`.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git fails or the file cannot be written.
    fn archive(
        &self,
        root: &Path,
        commit: &str,
        destination: &Path,
        format: ArchiveFormat,
    ) -> Result<(), GitError>;

    /// Writes `commit` as an email-style patch (`git format-patch`) to
    /// `destination`.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git fails or the file cannot be written.
    fn create_patch(&self, root: &Path, commit: &str, destination: &Path) -> Result<(), GitError>;

    /// Adds a linked worktree at `destination` with `commit` checked out
    /// (detached, so no branch is created or moved).
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses (e.g. `destination` exists and is not
    /// empty) or fails.
    fn add_worktree(&self, root: &Path, commit: &str, destination: &Path) -> Result<(), GitError>;

    /// Adds a linked worktree at `destination` on a new branch `branch`
    /// started at the checked-out commit.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses (e.g. the branch exists or
    /// `destination` is not empty) or fails.
    fn add_worktree_on_new_branch(
        &self,
        root: &Path,
        branch: &str,
        destination: &Path,
    ) -> Result<(), GitError>;

    /// Deletes the linked worktree at `path` (its folder and git's record
    /// of it). Git refuses when the worktree has modified or untracked
    /// files, or is locked, so no uncommitted work is lost.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git refuses or fails.
    fn remove_worktree(&self, root: &Path, path: &Path) -> Result<(), GitError>;
}
