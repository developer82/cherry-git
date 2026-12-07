//! Showing a repository folder in the system file manager (for example
//! "Reveal in Finder" on the checked-out branch), or a file selected in
//! its folder (the file tree).

use std::path::Path;
use std::sync::Arc;

use crate::ports::folder_opener::{FolderOpenError, FolderOpener};

/// Opens a folder in the system file manager; relative paths are refused.
///
/// May start a process; run it off the UI thread.
#[derive(Clone)]
pub struct OpenFolder {
    opener: Arc<dyn FolderOpener>,
}

impl OpenFolder {
    /// Creates the command with the injected port.
    #[must_use]
    pub fn new(opener: Arc<dyn FolderOpener>) -> Self {
        Self { opener }
    }

    /// Opens `folder` when it is an absolute path; returns whether it was
    /// opened (`false`: a relative path, nothing was done).
    ///
    /// # Errors
    ///
    /// The file manager could not be started.
    pub fn execute(&self, folder: &Path) -> Result<bool, FolderOpenError> {
        if !folder.is_absolute() {
            return Ok(false);
        }
        self.opener.open(folder)?;
        Ok(true)
    }

    /// Shows `path` (a file or folder) selected in its folder when it is
    /// an absolute path; returns whether it was shown (`false`: a relative
    /// path, nothing was done).
    ///
    /// # Errors
    ///
    /// The file manager could not be started.
    pub fn reveal(&self, path: &Path) -> Result<bool, FolderOpenError> {
        if !path.is_absolute() {
            return Ok(false);
        }
        self.opener.reveal(path)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Opener {
        opened: Mutex<Vec<PathBuf>>,
        fail: bool,
    }

    impl FolderOpener for Opener {
        fn open(&self, folder: &Path) -> Result<(), FolderOpenError> {
            if self.fail {
                return Err(FolderOpenError(std::io::Error::other("no file manager")));
            }
            self.opened.lock().unwrap().push(folder.to_owned());
            Ok(())
        }
    }

    fn absolute() -> PathBuf {
        std::env::temp_dir().join("orbit")
    }

    #[test]
    fn opens_absolute_folders() {
        let opener = Arc::new(Opener::default());
        let open = OpenFolder::new(opener.clone());
        assert!(open.execute(&absolute()).unwrap());
        assert_eq!(*opener.opened.lock().unwrap(), [absolute()]);
    }

    #[test]
    fn refuses_relative_folders_without_opening() {
        let opener = Arc::new(Opener::default());
        let open = OpenFolder::new(opener.clone());
        for folder in ["orbit", "../orbit", ""] {
            assert!(!open.execute(Path::new(folder)).unwrap(), "{folder}");
        }
        assert!(opener.opened.lock().unwrap().is_empty());
    }

    #[test]
    fn reveal_opens_the_parent_folder_by_default() {
        let opener = Arc::new(Opener::default());
        let open = OpenFolder::new(opener.clone());
        let file = absolute().join("notes.txt");
        assert!(open.reveal(&file).unwrap());
        assert!(!open.reveal(Path::new("notes.txt")).unwrap());
        assert_eq!(*opener.opened.lock().unwrap(), [absolute()]);
    }

    #[test]
    fn file_manager_failures_are_errors() {
        let open = OpenFolder::new(Arc::new(Opener {
            fail: true,
            ..Opener::default()
        }));
        assert!(open.execute(&absolute()).is_err());
    }
}
