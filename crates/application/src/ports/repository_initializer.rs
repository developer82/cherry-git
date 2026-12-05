//! Port for turning a folder into a new, empty git repository.

use std::path::Path;

use crate::ports::git_repository::GitError;

/// Creates repositories.
///
/// Implementations block on git and file I/O; never call them on the UI
/// thread.
pub trait RepositoryInitializer: Send + Sync {
    /// Creates an empty repository in the existing folder `folder` (git's
    /// `init`). Running it on a folder that already holds a repository
    /// leaves that repository's history untouched.
    ///
    /// # Errors
    ///
    /// [`GitError::MissingDirectory`] if `folder` does not exist, or
    /// another [`GitError`] if git fails (for example because the folder is
    /// not writable).
    fn initialize_repository(&self, folder: &Path) -> Result<(), GitError>;
}
