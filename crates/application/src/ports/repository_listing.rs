//! Port listing the files of a working tree.

use std::path::Path;

use crate::ports::git_repository::GitError;

/// Lists the files of a working tree: tracked files and untracked files
/// that are not ignored.
///
/// Implementations block (they run git); never call them on the UI thread.
pub trait RepositoryListing: Send + Sync {
    /// Paths relative to `root`, with `/` separators, in any order.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn list_files(&self, root: &Path) -> Result<Vec<String>, GitError>;
}
