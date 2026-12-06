//! Query reading a working-tree file into the quick editor.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{TextDocument, TextDocumentError};
use thiserror::Error;

use crate::ports::repository_files::{RepositoryFileError, RepositoryFiles};

/// Why a file could not be opened or saved in the quick editor.
#[derive(Debug, Error)]
pub enum FileEditError {
    /// The file does not exist in the working tree.
    #[error("the file does not exist")]
    Missing,
    /// The file is not editable text.
    #[error(transparent)]
    NotText(#[from] TextDocumentError),
    /// The file changed on disk since it was opened (saving would lose
    /// those changes).
    #[error("the file changed on disk")]
    ChangedOnDisk,
    /// The file could not be read or written.
    #[error(transparent)]
    File(#[from] RepositoryFileError),
}

/// Reads a working-tree file as editable text.
///
/// Blocks on the file system; run it off the UI thread.
#[derive(Clone)]
pub struct OpenFile {
    files: Arc<dyn RepositoryFiles>,
}

impl OpenFile {
    /// Creates the query with the injected port.
    #[must_use]
    pub fn new(files: Arc<dyn RepositoryFiles>) -> Self {
        Self { files }
    }

    /// The file at `path` (relative to `root`).
    ///
    /// # Errors
    ///
    /// The file is missing, not editable text, or cannot be read.
    pub fn execute(&self, root: &Path, path: &str) -> Result<TextDocument, FileEditError> {
        let bytes = self
            .files
            .read_bytes(root, path)?
            .ok_or(FileEditError::Missing)?;
        Ok(TextDocument::decode(&bytes)?)
    }
}
