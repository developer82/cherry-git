//! Commands that set or remove a repository's icon.
//!
//! The icon is a file at the repository root
//! ([`REPOSITORY_ICON_FILE_NAME`]); changes are staged so committing them
//! shares the icon with everyone who clones the repository.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{CropRect, REPOSITORY_ICON_FILE_NAME};

use crate::errors::ApplicationError;
use crate::ports::icon_images::IconImages;
use crate::ports::repository_config::RepositoryConfig;
use crate::ports::repository_files::RepositoryFiles;

/// Saves a framed image as the repository icon and stages it.
///
/// Blocks on decoding, the file system, and git; run it off the UI thread.
#[derive(Clone)]
pub struct SetRepositoryIcon {
    files: Arc<dyn RepositoryFiles>,
    images: Arc<dyn IconImages>,
    config: Arc<dyn RepositoryConfig>,
}

impl SetRepositoryIcon {
    /// Creates the command with injected ports.
    #[must_use]
    pub fn new(
        files: Arc<dyn RepositoryFiles>,
        images: Arc<dyn IconImages>,
        config: Arc<dyn RepositoryConfig>,
    ) -> Self {
        Self {
            files,
            images,
            config,
        }
    }

    /// Renders `crop` of the image at `source` as the icon of the
    /// repository at `root`, writes it, and stages it.
    ///
    /// # Errors
    ///
    /// The image cannot be read, or writing or staging fails.
    pub fn execute(
        &self,
        root: &Path,
        source: &Path,
        crop: CropRect,
    ) -> Result<(), ApplicationError> {
        let png = self.images.render_icon(source, crop)?;
        self.files
            .write_bytes(root, REPOSITORY_ICON_FILE_NAME, &png)?;
        self.config.stage(root, &[REPOSITORY_ICON_FILE_NAME])?;
        Ok(())
    }
}

/// Deletes the repository icon and stages the deletion.
///
/// Blocks on the file system and git; run it off the UI thread.
#[derive(Clone)]
pub struct RemoveRepositoryIcon {
    files: Arc<dyn RepositoryFiles>,
    config: Arc<dyn RepositoryConfig>,
}

impl RemoveRepositoryIcon {
    /// Creates the command with injected ports.
    #[must_use]
    pub fn new(files: Arc<dyn RepositoryFiles>, config: Arc<dyn RepositoryConfig>) -> Self {
        Self { files, config }
    }

    /// Removes the icon of the repository at `root`.
    ///
    /// # Errors
    ///
    /// Deleting or staging fails.
    pub fn execute(&self, root: &Path) -> Result<(), ApplicationError> {
        self.files.remove(root, REPOSITORY_ICON_FILE_NAME)?;
        self.config
            .stage_removal(root, &[REPOSITORY_ICON_FILE_NAME])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queries::repository_icon::fakes::FakeImages;
    use crate::queries::repository_settings::fakes::{FakeConfig, FakeFiles};

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    const CROP: CropRect = CropRect {
        x: 10,
        y: 0,
        side: 200,
    };

    #[test]
    fn setting_an_icon_renders_writes_and_stages_it() {
        let files = Arc::new(FakeFiles::default());
        let images = Arc::new(FakeImages::default());
        let config = Arc::new(FakeConfig::default());
        SetRepositoryIcon::new(files.clone(), images.clone(), config.clone())
            .execute(root(), Path::new("/pics/cat.png"), CROP)
            .expect("set");
        assert_eq!(*images.rendered.lock().expect("lock"), vec![CROP]);
        assert_eq!(
            files
                .binary
                .lock()
                .expect("lock")
                .get(REPOSITORY_ICON_FILE_NAME)
                .cloned(),
            Some(format!("{CROP:?}").into_bytes())
        );
        assert_eq!(
            *config.staged.lock().expect("lock"),
            vec![REPOSITORY_ICON_FILE_NAME.to_owned()]
        );
    }

    #[test]
    fn unreadable_images_write_nothing() {
        let files = Arc::new(FakeFiles::default());
        let config = Arc::new(FakeConfig::default());
        let result = SetRepositoryIcon::new(
            files.clone(),
            Arc::new(FakeImages::default()),
            config.clone(),
        )
        .execute(root(), Path::new("/pics/bad"), CROP);
        assert!(matches!(result, Err(ApplicationError::IconImage(_))));
        assert!(files.binary.lock().expect("lock").is_empty());
        assert!(config.staged.lock().expect("lock").is_empty());
    }

    #[test]
    fn write_and_stage_failures_are_reported() {
        let failing_files = Arc::new(FakeFiles {
            fail: true,
            ..FakeFiles::default()
        });
        let images = Arc::new(FakeImages::default());
        assert!(
            SetRepositoryIcon::new(
                failing_files,
                images.clone(),
                Arc::new(FakeConfig::default())
            )
            .execute(root(), Path::new("/pics/cat.png"), CROP)
            .is_err()
        );
        let failing_config = Arc::new(FakeConfig {
            fail: true,
            ..FakeConfig::default()
        });
        assert!(
            SetRepositoryIcon::new(Arc::new(FakeFiles::default()), images, failing_config)
                .execute(root(), Path::new("/pics/cat.png"), CROP)
                .is_err()
        );
    }

    #[test]
    fn removing_the_icon_deletes_and_stages_the_deletion() {
        let files = Arc::new(FakeFiles::default());
        files
            .binary
            .lock()
            .expect("lock")
            .insert(REPOSITORY_ICON_FILE_NAME.to_owned(), b"png".to_vec());
        let config = Arc::new(FakeConfig::default());
        RemoveRepositoryIcon::new(files.clone(), config.clone())
            .execute(root())
            .expect("remove");
        assert!(files.binary.lock().expect("lock").is_empty());
        assert_eq!(
            *config.staged_removals.lock().expect("lock"),
            vec![REPOSITORY_ICON_FILE_NAME.to_owned()]
        );
    }

    #[test]
    fn remove_failures_are_reported() {
        let failing_files = Arc::new(FakeFiles {
            fail: true,
            ..FakeFiles::default()
        });
        assert!(
            RemoveRepositoryIcon::new(failing_files, Arc::new(FakeConfig::default()))
                .execute(root())
                .is_err()
        );
        let failing_config = Arc::new(FakeConfig {
            fail: true,
            ..FakeConfig::default()
        });
        assert!(
            RemoveRepositoryIcon::new(Arc::new(FakeFiles::default()), failing_config)
                .execute(root())
                .is_err()
        );
    }
}
