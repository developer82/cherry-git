//! Port for copying a remote repository to this computer.

use std::path::Path;

use cherry_git_domain::RemoteUrl;

use crate::ports::cancellation::CancellationToken;
use crate::ports::git_repository::GitError;

/// Clones repositories.
///
/// Implementations block while git talks to the network; never call them
/// on the UI thread. They may ask the user for credentials, and stop git
/// when the token is cancelled, returning [`GitError::Cancelled`].
pub trait RepositoryCloner: Send + Sync {
    /// Clones the repository at `url` into the new folder `destination`
    /// (whose parent folder must exist), checking out its default branch.
    ///
    /// # Errors
    ///
    /// [`GitError::AuthenticationFailed`] if the remote refuses the
    /// credentials, [`GitError::Cancelled`] if cancelled, or another
    /// [`GitError`] if git fails (for example because `destination` exists
    /// and is not empty, or the URL cannot be reached).
    fn clone_repository(
        &self,
        url: &RemoteUrl,
        destination: &Path,
        cancel: &CancellationToken,
    ) -> Result<(), GitError>;
}
