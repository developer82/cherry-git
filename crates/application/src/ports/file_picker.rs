//! Port for asking the user to choose an image file.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

/// Resolves to the chosen file, or `None` when the user cancels.
pub type PickFileFuture = Pin<Box<dyn Future<Output = Option<PathBuf>>>>;

/// Shows the operating system's file chooser, limited to images.
///
/// Like [`FolderPicker`](crate::FolderPicker), the returned future must be
/// polled on the UI thread, so neither the picker nor the future is `Send`.
pub trait ImageFilePicker {
    /// Opens the image chooser, starting in `start_dir` when given.
    fn pick_image(&self, start_dir: Option<&Path>) -> PickFileFuture;
}
