//! Queries for the repository icon: the saved icon, and a picked image to
//! frame.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{AvatarPhoto, REPOSITORY_ICON_FILE_NAME};

use crate::errors::ApplicationError;
use crate::ports::icon_images::{IconImages, SourceImage};
use crate::ports::repository_files::RepositoryFiles;

/// Reads a repository's icon.
///
/// Blocks on the file system; run it off the UI thread.
#[derive(Clone)]
pub struct LoadRepositoryIcon {
    files: Arc<dyn RepositoryFiles>,
    images: Arc<dyn IconImages>,
}

impl LoadRepositoryIcon {
    /// Creates the query with injected ports.
    #[must_use]
    pub fn new(files: Arc<dyn RepositoryFiles>, images: Arc<dyn IconImages>) -> Self {
        Self { files, images }
    }

    /// The icon of the repository at `root`, or `None` when it has none or
    /// the file is not a readable image (the default icon shows instead).
    ///
    /// # Errors
    ///
    /// The icon file exists but cannot be read.
    pub fn execute(&self, root: &Path) -> Result<Option<AvatarPhoto>, ApplicationError> {
        let Some(bytes) = self.files.read_bytes(root, REPOSITORY_ICON_FILE_NAME)? else {
            return Ok(None);
        };
        match self.images.decode_icon(&bytes) {
            Ok(icon) => Ok(Some(icon)),
            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "repository icon is not a readable image"
                );
                Ok(None)
            }
        }
    }
}

/// Decodes an image the user picked, to frame it as the repository icon.
///
/// Blocks on decoding; run it off the UI thread.
#[derive(Clone)]
pub struct PrepareIconSource {
    images: Arc<dyn IconImages>,
}

impl PrepareIconSource {
    /// Creates the query with the injected port.
    #[must_use]
    pub fn new(images: Arc<dyn IconImages>) -> Self {
        Self { images }
    }

    /// The image at `path`, with a preview for framing.
    ///
    /// # Errors
    ///
    /// The file cannot be read or is not a usable image.
    pub fn execute(&self, path: &Path) -> Result<SourceImage, ApplicationError> {
        Ok(self.images.load_source(path)?)
    }
}

#[cfg(test)]
pub(crate) mod fakes {
    //! A fake image codec for icon tests.

    use std::path::Path;
    use std::sync::Mutex;

    use cherry_git_domain::{AvatarPhoto, CropRect};

    use crate::ports::icon_images::{IconImageError, IconImages, SourceImage};

    /// Images are "decodable" unless their bytes or path are `bad`.
    /// Rendered icons are the crop's debug text.
    #[derive(Default)]
    pub(crate) struct FakeImages {
        pub rendered: Mutex<Vec<CropRect>>,
    }

    pub(crate) fn pixel() -> AvatarPhoto {
        AvatarPhoto::new(1, 1, vec![1, 2, 3, 4]).expect("photo")
    }

    impl IconImages for FakeImages {
        fn load_source(&self, path: &Path) -> Result<SourceImage, IconImageError> {
            if path.ends_with("bad") {
                return Err(IconImageError::Unreadable);
            }
            Ok(SourceImage {
                width: 400,
                height: 200,
                preview: pixel(),
            })
        }

        fn render_icon(&self, path: &Path, crop: CropRect) -> Result<Vec<u8>, IconImageError> {
            if path.ends_with("bad") {
                return Err(IconImageError::Unreadable);
            }
            self.rendered.lock().expect("lock").push(crop);
            Ok(format!("{crop:?}").into_bytes())
        }

        fn decode_icon(&self, bytes: &[u8]) -> Result<AvatarPhoto, IconImageError> {
            if bytes == b"bad" {
                Err(IconImageError::Unreadable)
            } else {
                Ok(pixel())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::fakes::{FakeImages, pixel};
    use super::*;
    use crate::queries::repository_settings::fakes::FakeFiles;

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    fn files_with_icon(bytes: &[u8]) -> Arc<FakeFiles> {
        let files = FakeFiles::default();
        files
            .binary
            .lock()
            .expect("lock")
            .insert(REPOSITORY_ICON_FILE_NAME.to_owned(), bytes.to_vec());
        Arc::new(files)
    }

    #[test]
    fn a_saved_icon_is_decoded() {
        let query =
            LoadRepositoryIcon::new(files_with_icon(b"png"), Arc::new(FakeImages::default()));
        assert_eq!(query.execute(root()).expect("load"), Some(pixel()));
    }

    #[test]
    fn missing_or_unreadable_icons_fall_back_to_none() {
        let images = Arc::new(FakeImages::default());
        let missing = LoadRepositoryIcon::new(Arc::new(FakeFiles::default()), images.clone());
        assert_eq!(missing.execute(root()).expect("load"), None);
        let broken = LoadRepositoryIcon::new(files_with_icon(b"bad"), images);
        assert_eq!(broken.execute(root()).expect("load"), None);
    }

    #[test]
    fn read_failures_are_reported() {
        let files = Arc::new(FakeFiles {
            fail: true,
            ..FakeFiles::default()
        });
        let query = LoadRepositoryIcon::new(files, Arc::new(FakeImages::default()));
        assert!(matches!(
            query.execute(root()),
            Err(ApplicationError::RepositoryFile(_))
        ));
    }

    #[test]
    fn picked_images_are_decoded_or_rejected() {
        let query = PrepareIconSource::new(Arc::new(FakeImages::default()));
        let source = query.execute(Path::new("/pics/cat.png")).expect("source");
        assert_eq!((source.width, source.height), (400, 200));
        assert!(matches!(
            query.execute(Path::new("/pics/bad")),
            Err(ApplicationError::IconImage(_))
        ));
    }
}
