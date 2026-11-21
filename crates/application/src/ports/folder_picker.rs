//! Port for asking the user to choose a folder.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

/// Resolves to the chosen folder, or `None` when the user cancels.
pub type PickFolderFuture = Pin<Box<dyn Future<Output = Option<PathBuf>>>>;

/// Shows the operating system's folder chooser.
///
/// The returned future must be polled on the UI thread (native dialogs
/// have thread-affinity requirements on some systems), so neither the
/// picker nor the future is `Send`.
pub trait FolderPicker {
    /// Opens the folder chooser, starting in `start_dir` when given.
    fn pick_folder(&self, start_dir: Option<&Path>) -> PickFolderFuture;
}
