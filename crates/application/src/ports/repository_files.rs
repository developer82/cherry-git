//! Port for small text files inside a repository's working tree
//! (`.gitconfig`, `.editorconfig`).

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

/// Reads and atomically writes text files in a working tree.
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
}
