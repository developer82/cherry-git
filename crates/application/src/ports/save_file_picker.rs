//! Port for asking the user where to save a file.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

/// Resolves to the chosen destination, or `None` when the user cancels.
pub type PickSaveFuture = Pin<Box<dyn Future<Output = Option<PathBuf>>>>;

/// A choice of file type in the save dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveFilter {
    /// Name shown for the filter (already localized), e.g. "Zip archive".
    pub name: String,
    /// Extensions without the dot, e.g. `["zip"]`.
    pub extensions: Vec<String>,
}

/// Shows the operating system's save dialog.
///
/// Like [`FolderPicker`](crate::FolderPicker), the returned future must be
/// polled on the UI thread, so neither the picker nor the future is `Send`.
pub trait SaveFilePicker {
    /// Opens the save dialog in `start_dir` (when given) proposing
    /// `file_name`, offering `filters` (all files when empty).
    fn pick_save(
        &self,
        start_dir: Option<&Path>,
        file_name: &str,
        filters: &[SaveFilter],
    ) -> PickSaveFuture;
}
