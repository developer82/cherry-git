//! Commands changing a repository's shared settings: enabling them,
//! applying the shared `.gitconfig` to this clone, and editing values.
//!
//! Every change to a shared file is staged so it goes out with the next
//! commit. Nothing is ever committed automatically.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{
    DEFAULT_EDITOR_CONFIG, DEFAULT_SHARED_GITCONFIG, EDITOR_CONFIG_FILE_NAME, EditorConfigFile,
    EditorProperty, SHARED_GITCONFIG_FILE_NAME, SharedGitSetting,
};

use crate::errors::ApplicationError;
use crate::ports::repository_config::RepositoryConfig;
use crate::ports::repository_files::RepositoryFiles;
use crate::queries::repository_settings::shared_files;

/// The ports every shared-settings command needs.
#[derive(Clone)]
pub struct SharedSettingsPorts {
    config: Arc<dyn RepositoryConfig>,
    files: Arc<dyn RepositoryFiles>,
}

impl SharedSettingsPorts {
    /// Bundles the injected ports.
    #[must_use]
    pub fn new(config: Arc<dyn RepositoryConfig>, files: Arc<dyn RepositoryFiles>) -> Self {
        Self { config, files }
    }

    /// Creates the shared `.gitconfig` with defaults when missing and stages
    /// it. Errors unless repository settings are enabled.
    pub(crate) fn ensure_gitconfig(&self, root: &Path) -> Result<(), ApplicationError> {
        let present = shared_files(self.files.as_ref(), root)?;
        if !present.enabled() {
            return Err(ApplicationError::SharedSettingsNotEnabled);
        }
        if !present.gitconfig {
            self.files
                .write_text(root, SHARED_GITCONFIG_FILE_NAME, DEFAULT_SHARED_GITCONFIG)?;
        }
        Ok(())
    }

    pub(crate) fn config(&self) -> &dyn RepositoryConfig {
        self.config.as_ref()
    }

    pub(crate) fn files(&self) -> &dyn RepositoryFiles {
        self.files.as_ref()
    }
}

/// Turns on repository settings: creates `.gitconfig` and `.editorconfig`
/// with defaults where missing, applies the shared `.gitconfig` to this
/// clone, and stages the new files.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct EnableSharedSettings {
    ports: SharedSettingsPorts,
}

impl EnableSharedSettings {
    /// Creates the command.
    #[must_use]
    pub fn new(ports: SharedSettingsPorts) -> Self {
        Self { ports }
    }

    /// Enables repository settings at `root`. Existing files are kept as
    /// they are.
    ///
    /// # Errors
    ///
    /// git or the file system fails.
    pub fn execute(&self, root: &Path) -> Result<(), ApplicationError> {
        let present = shared_files(self.ports.files(), root)?;
        let mut created = Vec::new();
        if !present.gitconfig {
            self.ports.files().write_text(
                root,
                SHARED_GITCONFIG_FILE_NAME,
                DEFAULT_SHARED_GITCONFIG,
            )?;
            created.push(SHARED_GITCONFIG_FILE_NAME);
        }
        if !present.editorconfig {
            self.ports
                .files()
                .write_text(root, EDITOR_CONFIG_FILE_NAME, DEFAULT_EDITOR_CONFIG)?;
            created.push(EDITOR_CONFIG_FILE_NAME);
        }
        self.ports.config().include_shared(root)?;
        if !created.is_empty() {
            self.ports.config().stage(root, &created)?;
        }
        tracing::info!(created = created.len(), "enabled repository settings");
        Ok(())
    }
}

/// Starts or stops applying the shared `.gitconfig` in this clone (its
/// `include.path`). Only this clone's `.git/config` changes.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct SetSharedSettingsApplied {
    ports: SharedSettingsPorts,
}

impl SetSharedSettingsApplied {
    /// Creates the command.
    #[must_use]
    pub fn new(ports: SharedSettingsPorts) -> Self {
        Self { ports }
    }

    /// Applies (`true`) or stops applying (`false`) the shared file.
    ///
    /// # Errors
    ///
    /// The repository has no shared `.gitconfig` (when applying), or git
    /// fails.
    pub fn execute(&self, root: &Path, applied: bool) -> Result<(), ApplicationError> {
        if applied {
            if !shared_files(self.ports.files(), root)?.gitconfig {
                return Err(ApplicationError::SharedSettingsNotEnabled);
            }
            self.ports.config().include_shared(root)?;
        } else {
            self.ports.config().remove_shared_include(root)?;
        }
        tracing::info!(applied, "changed whether shared settings apply");
        Ok(())
    }
}

/// Sets or clears an allow-listed git setting in the shared `.gitconfig`.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct SetSharedGitSetting {
    ports: SharedSettingsPorts,
}

impl SetSharedGitSetting {
    /// Creates the command.
    #[must_use]
    pub fn new(ports: SharedSettingsPorts) -> Self {
        Self { ports }
    }

    /// Stores `value` (canonicalized) for `setting`, or removes it for
    /// `None`, then stages the file.
    ///
    /// # Errors
    ///
    /// Settings are not enabled, the value is invalid, or git fails.
    pub fn execute(
        &self,
        root: &Path,
        setting: SharedGitSetting,
        value: Option<&str>,
    ) -> Result<(), ApplicationError> {
        let value = value.map(|value| setting.normalize(value)).transpose()?;
        self.ports.ensure_gitconfig(root)?;
        self.ports
            .config()
            .set_shared_value(root, setting.key(), value.as_deref())?;
        self.ports
            .config()
            .stage(root, &[SHARED_GITCONFIG_FILE_NAME])?;
        tracing::info!(
            key = setting.key(),
            set = value.is_some(),
            "changed shared git setting"
        );
        Ok(())
    }
}

/// Sets or clears a property in the `[*]` section of `.editorconfig`.
///
/// Blocks on the file system and git; run it off the UI thread.
#[derive(Clone)]
pub struct SetEditorProperty {
    ports: SharedSettingsPorts,
}

impl SetEditorProperty {
    /// Creates the command.
    #[must_use]
    pub fn new(ports: SharedSettingsPorts) -> Self {
        Self { ports }
    }

    /// Stores `value` (canonicalized) for `property`, or removes it for
    /// `None`, keeping the rest of the file, then stages it.
    ///
    /// # Errors
    ///
    /// Settings are not enabled, the value is invalid, or writing fails.
    pub fn execute(
        &self,
        root: &Path,
        property: EditorProperty,
        value: Option<&str>,
    ) -> Result<(), ApplicationError> {
        let value = value.map(|value| property.normalize(value)).transpose()?;
        if !shared_files(self.ports.files(), root)?.enabled() {
            return Err(ApplicationError::SharedSettingsNotEnabled);
        }
        let text = self
            .ports
            .files()
            .read_text(root, EDITOR_CONFIG_FILE_NAME)?
            .unwrap_or_else(|| "root = true\n".to_owned());
        let mut file = EditorConfigFile::parse(&text);
        file.set_global(property, value.as_deref());
        self.ports
            .files()
            .write_text(root, EDITOR_CONFIG_FILE_NAME, &file.to_text())?;
        self.ports
            .config()
            .stage(root, &[EDITOR_CONFIG_FILE_NAME])?;
        tracing::info!(
            key = property.key(),
            set = value.is_some(),
            "changed editor setting"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queries::repository_settings::fakes::{FakeConfig, FakeFiles};

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    fn ports(config: &Arc<FakeConfig>, files: &Arc<FakeFiles>) -> SharedSettingsPorts {
        SharedSettingsPorts::new(config.clone(), files.clone())
    }

    #[test]
    fn enable_creates_missing_files_includes_and_stages() {
        let config = Arc::new(FakeConfig::default());
        let files = Arc::new(FakeFiles::default());
        EnableSharedSettings::new(ports(&config, &files))
            .execute(root())
            .expect("enable");
        assert_eq!(
            files.text(".gitconfig").as_deref(),
            Some(DEFAULT_SHARED_GITCONFIG)
        );
        assert_eq!(
            files.text(".editorconfig").as_deref(),
            Some(DEFAULT_EDITOR_CONFIG)
        );
        assert!(*config.included.lock().expect("lock"));
        assert_eq!(
            *config.staged.lock().expect("lock"),
            [".gitconfig", ".editorconfig"]
        );
    }

    #[test]
    fn enable_keeps_existing_files() {
        let config = Arc::new(FakeConfig::default());
        let files = Arc::new(FakeFiles::with(&[
            (".gitconfig", "mine"),
            (".editorconfig", "mine too"),
        ]));
        EnableSharedSettings::new(ports(&config, &files))
            .execute(root())
            .expect("enable");
        assert_eq!(files.text(".gitconfig").as_deref(), Some("mine"));
        assert!(config.staged.lock().expect("lock").is_empty());
        assert!(*config.included.lock().expect("lock"));
    }

    #[test]
    fn enable_reports_failures() {
        let config = Arc::new(FakeConfig {
            fail: true,
            ..FakeConfig::default()
        });
        let files = Arc::new(FakeFiles::default());
        assert!(
            EnableSharedSettings::new(ports(&config, &files))
                .execute(root())
                .is_err()
        );
    }

    #[test]
    fn apply_needs_a_shared_gitconfig_and_stop_removes_the_include() {
        let config = Arc::new(FakeConfig::default());
        let files = Arc::new(FakeFiles::with(&[(".editorconfig", "")]));
        let command = SetSharedSettingsApplied::new(ports(&config, &files));
        assert!(matches!(
            command.execute(root(), true),
            Err(ApplicationError::SharedSettingsNotEnabled)
        ));
        files.write_text(root(), ".gitconfig", "").expect("write");
        command.execute(root(), true).expect("apply");
        assert!(*config.included.lock().expect("lock"));
        command.execute(root(), false).expect("stop");
        assert!(!*config.included.lock().expect("lock"));
    }

    #[test]
    fn git_setting_is_normalized_written_and_staged() {
        let config = Arc::new(FakeConfig::default());
        let files = Arc::new(FakeFiles::with(&[(".gitconfig", "")]));
        let command = SetSharedGitSetting::new(ports(&config, &files));
        command
            .execute(root(), SharedGitSetting::FetchPrune, Some("yes"))
            .expect("set");
        assert_eq!(
            config.shared.lock().expect("lock")[0].value,
            "true".to_owned()
        );
        assert_eq!(*config.staged.lock().expect("lock"), [".gitconfig"]);
        command
            .execute(root(), SharedGitSetting::FetchPrune, None)
            .expect("unset");
        assert!(config.shared.lock().expect("lock").is_empty());
    }

    #[test]
    fn git_setting_rejects_bad_values_and_disabled_repositories() {
        let config = Arc::new(FakeConfig::default());
        let files = Arc::new(FakeFiles::default());
        let command = SetSharedGitSetting::new(ports(&config, &files));
        assert!(matches!(
            command.execute(root(), SharedGitSetting::FetchPrune, Some("maybe")),
            Err(ApplicationError::InvalidSharedValue(_))
        ));
        assert!(matches!(
            command.execute(root(), SharedGitSetting::FetchPrune, Some("true")),
            Err(ApplicationError::SharedSettingsNotEnabled)
        ));
    }

    #[test]
    fn git_setting_creates_gitconfig_when_only_editorconfig_exists() {
        let config = Arc::new(FakeConfig::default());
        let files = Arc::new(FakeFiles::with(&[(".editorconfig", "")]));
        SetSharedGitSetting::new(ports(&config, &files))
            .execute(root(), SharedGitSetting::PullRebase, Some("true"))
            .expect("set");
        assert_eq!(
            files.text(".gitconfig").as_deref(),
            Some(DEFAULT_SHARED_GITCONFIG)
        );
    }

    #[test]
    fn editor_property_is_written_and_staged() {
        let config = Arc::new(FakeConfig::default());
        let files = Arc::new(FakeFiles::with(&[(".editorconfig", DEFAULT_EDITOR_CONFIG)]));
        let command = SetEditorProperty::new(ports(&config, &files));
        command
            .execute(root(), EditorProperty::IndentStyle, Some("Space"))
            .expect("set");
        let text = files.text(".editorconfig").expect("file");
        assert!(text.contains("indent_style = space"));
        assert!(text.contains("[*.md]"));
        assert_eq!(*config.staged.lock().expect("lock"), [".editorconfig"]);
        command
            .execute(root(), EditorProperty::IndentStyle, None)
            .expect("unset");
        assert_eq!(
            files.text(".editorconfig").as_deref(),
            Some(DEFAULT_EDITOR_CONFIG)
        );
    }

    #[test]
    fn editor_property_creates_the_file_when_only_gitconfig_exists() {
        let config = Arc::new(FakeConfig::default());
        let files = Arc::new(FakeFiles::with(&[(".gitconfig", "")]));
        SetEditorProperty::new(ports(&config, &files))
            .execute(root(), EditorProperty::TabWidth, Some("4"))
            .expect("set");
        assert_eq!(
            files.text(".editorconfig").as_deref(),
            Some("root = true\n\n[*]\ntab_width = 4\n")
        );
    }

    #[test]
    fn editor_property_rejects_bad_values_and_disabled_repositories() {
        let config = Arc::new(FakeConfig::default());
        let files = Arc::new(FakeFiles::default());
        let command = SetEditorProperty::new(ports(&config, &files));
        assert!(matches!(
            command.execute(root(), EditorProperty::TabWidth, Some("wide")),
            Err(ApplicationError::InvalidEditorValue(_))
        ));
        assert!(matches!(
            command.execute(root(), EditorProperty::TabWidth, Some("2")),
            Err(ApplicationError::SharedSettingsNotEnabled)
        ));
    }
}
