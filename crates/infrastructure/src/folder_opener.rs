//! [`FolderOpener`] through the operating system's file manager.
//!
//! Thread ownership: [`SystemFolderOpener::open`] starts the file manager
//! and returns; a short-lived thread waits for it to exit so it leaves no
//! zombie process.

use std::path::Path;

use cherry_git_application::{FolderOpenError, FolderOpener};

use crate::platform;
use crate::url_opener::spawn_handler;

/// Shows folders in Finder (macOS), Explorer (Windows), or the desktop's
/// default file manager (`xdg-open`, Linux).
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemFolderOpener;

impl SystemFolderOpener {
    /// Creates the adapter.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl FolderOpener for SystemFolderOpener {
    fn open(&self, folder: &Path) -> Result<(), FolderOpenError> {
        spawn_handler(platform::open_folder_command(folder)).map_err(FolderOpenError)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_command_passes_the_folder_as_one_argument() {
        let folder = std::env::temp_dir().join("orbit with spaces & symbols");
        let command = platform::open_folder_command(&folder);
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args.len(), 1);
        let program = command.get_program().to_string_lossy().into_owned();
        #[cfg(target_os = "macos")]
        assert_eq!(program, "open");
        #[cfg(target_os = "windows")]
        assert_eq!(program, "explorer");
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        assert_eq!(program, "xdg-open");
        #[cfg(not(target_os = "windows"))]
        assert_eq!(args[0], folder.as_os_str());
    }
}
