//! Port for exchanging commits with remotes (fetch, pull, push).

use std::path::Path;

use cherry_git_domain::{PullStrategy, TagName};

use crate::ports::cancellation::CancellationToken;
use crate::ports::git_repository::GitError;
use crate::ports::repository_operations::IntegrationResult;

/// The user's pull configuration (`pull.rebase`, `pull.ff`), unset values
/// as `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PullConfig {
    /// `pull.rebase`.
    pub rebase: Option<String>,
    /// `pull.ff`.
    pub fast_forward: Option<String>,
}

/// Configuration deciding where a branch is pushed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PushConfig {
    /// Configured remotes.
    pub remotes: Vec<String>,
    /// `branch.<name>.pushRemote`.
    pub branch_push_remote: Option<String>,
    /// `remote.pushDefault`.
    pub push_default: Option<String>,
    /// `branch.<name>.remote` (the upstream's remote).
    pub branch_remote: Option<String>,
    /// `branch.<name>.merge` (the upstream branch, e.g. `refs/heads/main`).
    pub branch_merge: Option<String>,
}

/// Where a push goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushDestination {
    /// Remote name.
    pub remote: String,
    /// Branch name on the remote (without `refs/heads/`).
    pub branch: String,
    /// Whether to make it the local branch's upstream (`--set-upstream`).
    pub set_upstream: bool,
}

/// Fetches, pulls, and pushes.
///
/// Implementations block while git talks to the network; never call them
/// on the UI thread. They stop git when the token is cancelled and return
/// [`GitError::Cancelled`].
pub trait RemoteSync: Send + Sync {
    /// Fetches every remote, pruning deleted branches and fetching tags.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git fails, cannot authenticate, or is cancelled.
    fn fetch_all(&self, root: &Path, cancel: &CancellationToken) -> Result<(), GitError>;

    /// Fetches every remote like [`Self::fetch_all`], but never asks the
    /// user for anything: credentials that are not already stored (e.g. in
    /// a credential helper or an ssh agent) make it fail instead. Used for
    /// fetches the user did not start.
    ///
    /// # Errors
    ///
    /// [`GitError::AuthenticationFailed`] if credentials would be needed,
    /// or another [`GitError`] if git fails or is cancelled.
    fn fetch_all_unattended(&self, root: &Path, cancel: &CancellationToken)
    -> Result<(), GitError>;

    /// The user's pull configuration.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git fails.
    fn pull_config(&self, root: &Path) -> Result<PullConfig, GitError>;

    /// Pulls the checked-out branch's upstream with `strategy`, stashing
    /// uncommitted changes around it when `autostash` is set.
    ///
    /// # Errors
    ///
    /// [`GitError::Diverged`] if a fast-forward is impossible, or another
    /// [`GitError`].
    fn pull(
        &self,
        root: &Path,
        strategy: PullStrategy,
        autostash: bool,
        cancel: &CancellationToken,
    ) -> Result<IntegrationResult, GitError>;

    /// What decides where `branch` is pushed.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git fails.
    fn push_config(&self, root: &Path, branch: &str) -> Result<PushConfig, GitError>;

    /// Pushes local branch `branch` (whether or not it is checked out) to
    /// `destination`. With `force`, overwrites the remote branch only if it
    /// is where it was last fetched (`--force-with-lease`).
    ///
    /// # Errors
    ///
    /// [`GitError::Rejected`] if the remote has commits the local branch
    /// lacks, or another [`GitError`].
    fn push(
        &self,
        root: &Path,
        branch: &str,
        destination: &PushDestination,
        force: bool,
        cancel: &CancellationToken,
    ) -> Result<(), GitError>;

    /// Pushes tag `tag` to `remote`.
    ///
    /// # Errors
    ///
    /// [`GitError::Rejected`] if the remote already has a different tag of
    /// that name, [`GitError::Cancelled`] if cancelled, or another
    /// [`GitError`] if git fails.
    fn push_tag(
        &self,
        root: &Path,
        remote: &str,
        tag: &TagName,
        cancel: &CancellationToken,
    ) -> Result<(), GitError>;

    /// Deletes branch `branch` (without `refs/heads/`) on `remote`.
    ///
    /// # Errors
    ///
    /// [`GitError::Rejected`] if the remote refuses (e.g. a protected
    /// branch), [`GitError::Cancelled`] if cancelled, or another
    /// [`GitError`] if git fails.
    fn delete_remote_branch(
        &self,
        root: &Path,
        remote: &str,
        branch: &str,
        cancel: &CancellationToken,
    ) -> Result<(), GitError>;
}
