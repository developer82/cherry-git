//! Native OS dialogs.

use std::path::Path;

use cherry_git_application::{FolderPicker, PickFolderFuture};

/// Shows the operating system's folder chooser through `rfd`: an
/// `NSOpenPanel` on macOS, the common item dialog on Windows, and the XDG
/// desktop portal on Linux.
///
/// The future must be polled on the UI thread (e.g. with
/// `slint::spawn_local`); macOS requires panels to run on the main thread.
#[derive(Debug, Clone, Copy, Default)]
pub struct RfdFolderPicker;

impl FolderPicker for RfdFolderPicker {
    fn pick_folder(&self, start_dir: Option<&Path>) -> PickFolderFuture {
        let mut dialog = rfd::AsyncFileDialog::new();
        if let Some(dir) = start_dir {
            dialog = dialog.set_directory(dir);
        }
        let picked = dialog.pick_folder();
        Box::pin(async move { picked.await.map(|folder| folder.path().to_owned()) })
    }
}
