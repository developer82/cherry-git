//! Port reading a file's past from git: the commits that changed it, its
//! content in a commit, and who last changed each line.

use std::path::Path;

use cherry_git_domain::{BlameLine, FileHistoryEntry};

use crate::ports::cancellation::CancellationToken;
use crate::ports::git_repository::GitError;

/// Reads the history of single files and folders.
///
/// Implementations block (they run git); never call them on the UI thread.
/// Revisions passed in are checked by the caller to be safe git arguments
/// ([`cherry_git_domain::is_safe_revision`]).
pub trait FileHistorySource: Send + Sync {
    /// Commits reachable from `HEAD` that changed `path` (a file, or with
    /// `folder` anything inside the folder), newest first, skipping the
    /// first `skip` and returning at most `limit`. A file's history follows
    /// it across renames. Empty when the path was never committed or the
    /// repository has no commits.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails or is cancelled.
    fn file_history(
        &self,
        root: &Path,
        path: &str,
        folder: bool,
        skip: usize,
        limit: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<FileHistoryEntry>, GitError>;

    /// The content of `path` (repository-relative) in `revision` (a commit
    /// id, branch, or tag), or `None` when the revision has no such file.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails (for example, an unknown
    /// revision).
    fn file_at(&self, root: &Path, revision: &str, path: &str)
    -> Result<Option<Vec<u8>>, GitError>;

    /// Who last changed each line of `path` in `revision`, or in the
    /// working tree when `revision` is `None` (uncommitted lines have no
    /// commit). git's `blame.ignoreRevsFile` setting applies.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails or is cancelled.
    fn blame(
        &self,
        root: &Path,
        revision: Option<&str>,
        path: &str,
        cancel: &CancellationToken,
    ) -> Result<Vec<BlameLine>, GitError>;
}
