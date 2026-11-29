//! Native OS dialogs.

use std::path::Path;

use cherry_git_application::{
    FolderPicker, ImageFilePicker, PickFileFuture, PickFolderFuture, PickSaveFuture,
    SaveFilePicker, SaveFilter,
};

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

/// Image file extensions offered by [`RfdImagePicker`] (the formats the
/// icon decoder reads).
pub const IMAGE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico"];

/// Shows the operating system's file chooser limited to images, through
/// `rfd` (see [`RfdFolderPicker`] for the per-OS dialogs and the
/// main-thread requirement).
#[derive(Debug, Clone, Copy, Default)]
pub struct RfdImagePicker;

impl ImageFilePicker for RfdImagePicker {
    fn pick_image(&self, start_dir: Option<&Path>) -> PickFileFuture {
        let mut dialog = rfd::AsyncFileDialog::new().add_filter("Images", &IMAGE_EXTENSIONS);
        if let Some(dir) = start_dir {
            dialog = dialog.set_directory(dir);
        }
        let picked = dialog.pick_file();
        Box::pin(async move { picked.await.map(|file| file.path().to_owned()) })
    }
}

/// Shows the operating system's save dialog through `rfd` (see
/// [`RfdFolderPicker`] for the per-OS dialogs and the main-thread
/// requirement).
#[derive(Debug, Clone, Copy, Default)]
pub struct RfdSaveFilePicker;

impl SaveFilePicker for RfdSaveFilePicker {
    fn pick_save(
        &self,
        start_dir: Option<&Path>,
        file_name: &str,
        filters: &[SaveFilter],
    ) -> PickSaveFuture {
        let mut dialog = rfd::AsyncFileDialog::new().set_file_name(file_name);
        for filter in filters {
            dialog = dialog.add_filter(&filter.name, &filter.extensions);
        }
        if let Some(dir) = start_dir {
            dialog = dialog.set_directory(dir);
        }
        let picked = dialog.save_file();
        Box::pin(async move { picked.await.map(|file| file.path().to_owned()) })
    }
}
