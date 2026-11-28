//! Port for reading the history and refs a repository dashboard summarizes.

use std::path::Path;

use cherry_git_domain::{
    BlameRecord, BlobRecord, BranchRecord, CommitRecord, LatestTag, ObjectStats, SignatureState,
    TagRecord, TrackedFile,
};

use crate::ports::cancellation::CancellationToken;
use crate::ports::git_repository::GitError;

/// Reads raw facts about a repository for its dashboard.
///
/// Implementations block, possibly for seconds on large repositories (they
/// run git); never call them on the UI thread. Methods taking a
/// [`CancellationToken`] stop soon after it is set and return
/// [`GitError::Cancelled`]. A repository without commits yields empty
/// results, not errors.
pub trait RepositoryInsightsSource: Send + Sync {
    /// The newest `limit` commits reachable from `HEAD`, newest first, with
    /// their changed files.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails or is cancelled.
    fn history(
        &self,
        root: &Path,
        limit: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<CommitRecord>, GitError>;

    /// Number of commits reachable from `HEAD`.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn commit_count(&self, root: &Path) -> Result<u64, GitError>;

    /// Signature states of the newest `sample` commits, newest first.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails or is cancelled.
    fn signatures(
        &self,
        root: &Path,
        sample: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<SignatureState>, GitError>;

    /// Files in the `HEAD` tree with their sizes and Git LFS state.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails or is cancelled.
    fn tracked_files(
        &self,
        root: &Path,
        cancel: &CancellationToken,
    ) -> Result<Vec<TrackedFile>, GitError>;

    /// The `limit` largest file versions stored anywhere in the history,
    /// largest first.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails or is cancelled.
    fn largest_blobs(
        &self,
        root: &Path,
        limit: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<BlobRecord>, GitError>;

    /// The branch others are compared with: the remote's default branch,
    /// else `main` or `master`, else the checked-out branch.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn default_branch(&self, root: &Path) -> Result<Option<String>, GitError>;

    /// Local and remote-tracking branches, with local branches compared to
    /// `default_branch`.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails or is cancelled.
    fn branches(
        &self,
        root: &Path,
        default_branch: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<Vec<BranchRecord>, GitError>;

    /// Tags with their dates.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn tags(&self, root: &Path) -> Result<Vec<TagRecord>, GitError>;

    /// The newest tag reachable from `HEAD`, if any.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn latest_tag(&self, root: &Path) -> Result<Option<LatestTag>, GitError>;

    /// Object database totals.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn object_stats(&self, root: &Path) -> Result<ObjectStats, GitError>;

    /// Who last changed each line of `path` in `HEAD`.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails or is cancelled.
    fn blame(
        &self,
        root: &Path,
        path: &str,
        cancel: &CancellationToken,
    ) -> Result<BlameRecord, GitError>;
}
