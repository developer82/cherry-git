//! Port for copying, renaming, moving, and trashing files and folders of a
//! working tree (the file tree's context menu).

use std::path::Path;

use crate::ports::repository_files::RepositoryFileError;

/// Changes files and folders inside a repository's working tree. Paths are
/// `/`-separated and relative to `root`; paths that would leave the
/// repository are refused with [`RepositoryFileError::OutsideRepository`].
///
/// Implementations block on the file system; call them off the UI thread.
pub trait FileEntries: Send + Sync {
    /// Whether a file or folder exists at `relative`.
    ///
    /// # Errors
    ///
    /// The path leaves the repository.
    fn exists(&self, root: &Path, relative: &str) -> Result<bool, RepositoryFileError>;

    /// Copies the file or folder `from` (folders with everything inside)
    /// to `to`, which must not exist yet.
    ///
    /// # Errors
    ///
    /// A path leaves the repository, or copying fails.
    fn copy(&self, root: &Path, from: &str, to: &str) -> Result<(), RepositoryFileError>;

    /// Renames or moves `from` to `to`, which must not exist yet (except as
    /// `from` spelled in another letter case).
    ///
    /// # Errors
    ///
    /// A path leaves the repository, or renaming fails.
    fn rename(&self, root: &Path, from: &str, to: &str) -> Result<(), RepositoryFileError>;

    /// Moves `paths` to the system Trash (Recycle Bin), so they can be
    /// restored.
    ///
    /// # Errors
    ///
    /// A path leaves the repository, or the Trash refused them.
    fn trash(&self, root: &Path, paths: &[String]) -> Result<(), RepositoryFileError>;
}
