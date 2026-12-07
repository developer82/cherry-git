//! Port for showing a folder (or a file in its folder) in the system file
//! manager.

use std::path::Path;

use thiserror::Error;

/// The file manager could not be started for the folder.
#[derive(Debug, Error)]
#[error("the folder could not be opened")]
pub struct FolderOpenError(#[source] pub std::io::Error);

/// Opens folders in the system file manager (Finder, Explorer, or the
/// desktop's default file manager).
pub trait FolderOpener: Send + Sync {
    /// Opens `folder` (an absolute path to a directory).
    ///
    /// # Errors
    ///
    /// [`FolderOpenError`] if the file manager could not be started.
    fn open(&self, folder: &Path) -> Result<(), FolderOpenError>;

    /// Shows `path` (an absolute path to a file or folder) selected in its
    /// folder where the file manager supports it; by default it opens the
    /// folder holding `path`.
    ///
    /// # Errors
    ///
    /// [`FolderOpenError`] if the file manager could not be started.
    fn reveal(&self, path: &Path) -> Result<(), FolderOpenError> {
        self.open(path.parent().unwrap_or(path))
    }
}
