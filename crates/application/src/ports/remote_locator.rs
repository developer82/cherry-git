//! Port answering where a working tree's branches live on their remotes
//! (for web links to files).

use std::path::Path;

use crate::ports::git_repository::GitError;

/// Reads remote names, remote URLs, and the checked-out branch's upstream.
///
/// Implementations block (they run git); never call them on the UI thread.
pub trait RemoteLocator: Send + Sync {
    /// Names of the configured remotes.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn remotes(&self, root: &Path) -> Result<Vec<String>, GitError>;

    /// The fetch URL of remote `remote`, or `None` when it has none.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails (for example, no such remote).
    fn remote_url(&self, root: &Path, remote: &str) -> Result<Option<String>, GitError>;

    /// The remote-tracking branch the checked-out branch follows (e.g.
    /// `origin/main`), or `None` when it has none or `HEAD` is detached.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git cannot be run.
    fn head_upstream(&self, root: &Path) -> Result<Option<String>, GitError>;
}
