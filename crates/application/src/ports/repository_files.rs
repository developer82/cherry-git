//! Port for small files inside a repository's working tree
//! (`.gitconfig`, `.editorconfig`, the repository icon).

use std::path::Path;

use thiserror::Error;

/// A repository file could not be read or written.
#[derive(Debug, Error)]
pub enum RepositoryFileError {
    /// The path would leave the repository.
    #[error("path {0} is outside the repository")]
    OutsideRepository(String),
    /// The file system failed.
    #[error("repository file {path} could not be accessed")]
    Io {
        /// The path, relative to the repository.
        path: String,
        /// The cause.
        #[source]
        source: std::io::Error,
    },
}

/// Reads, atomically writes, and removes small files in a working tree.
///
/// Implementations block on the file system; call them off the UI thread.
pub trait RepositoryFiles: Send + Sync {
    /// The text of `relative` (a `/`-separated path inside `root`), or
    /// `None` when it does not exist.
    ///
    /// # Errors
    ///
    /// The path leaves the repository, or reading fails.
    fn read_text(&self, root: &Path, relative: &str)
    -> Result<Option<String>, RepositoryFileError>;

    /// Replaces (or creates) `relative` with `text`.
    ///
    /// # Errors
    ///
    /// The path leaves the repository, or writing fails.
    fn write_text(
        &self,
        root: &Path,
        relative: &str,
        text: &str,
    ) -> Result<(), RepositoryFileError>;

    /// The bytes of `relative`, or `None` when it does not exist.
    ///
    /// # Errors
    ///
    /// The path leaves the repository, or reading fails.
    fn read_bytes(
        &self,
        root: &Path,
        relative: &str,
    ) -> Result<Option<Vec<u8>>, RepositoryFileError>;

    /// Replaces (or creates) `relative` with `bytes`.
    ///
    /// # Errors
    ///
    /// The path leaves the repository, or writing fails.
    fn write_bytes(
        &self,
        root: &Path,
        relative: &str,
        bytes: &[u8],
    ) -> Result<(), RepositoryFileError>;

    /// Deletes `relative`; a missing file is not an error.
    ///
    /// # Errors
    ///
    /// The path leaves the repository, or deleting fails.
    fn remove(&self, root: &Path, relative: &str) -> Result<(), RepositoryFileError>;
}
