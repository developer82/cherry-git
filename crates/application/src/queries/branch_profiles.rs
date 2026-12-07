//! Query reading the repository's branch profiles from the shared
//! `.gitconfig`.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::BranchProfiles;

use crate::errors::ApplicationError;
use crate::ports::repository_config::RepositoryConfig;
use crate::ports::repository_files::RepositoryFiles;
use crate::queries::repository_settings::shared_files;

/// The branch profiles and whether they can be changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchProfilesSnapshot {
    /// Repository settings are enabled, so profiles can be added.
    pub enabled: bool,
    /// The profiles (empty when none, or when there is no `.gitconfig`).
    pub profiles: BranchProfiles,
}

/// Loads a repository's branch profiles.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct LoadBranchProfiles {
    config: Arc<dyn RepositoryConfig>,
    files: Arc<dyn RepositoryFiles>,
}

impl LoadBranchProfiles {
    /// Creates the query with injected ports.
    #[must_use]
    pub fn new(config: Arc<dyn RepositoryConfig>, files: Arc<dyn RepositoryFiles>) -> Self {
        Self { config, files }
    }

    /// The branch profiles of the repository at `root`.
    ///
    /// # Errors
    ///
    /// git or the file system fails.
    pub fn execute(&self, root: &Path) -> Result<BranchProfilesSnapshot, ApplicationError> {
        let files = shared_files(self.files.as_ref(), root)?;
        let profiles = if files.gitconfig {
            load_profiles(self.config.as_ref(), root)?
        } else {
            BranchProfiles::default()
        };
        Ok(BranchProfilesSnapshot {
            enabled: files.enabled(),
            profiles,
        })
    }
}

/// Reads the branch profiles from the shared `.gitconfig`.
pub(crate) fn load_profiles(
    config: &dyn RepositoryConfig,
    root: &Path,
) -> Result<BranchProfiles, ApplicationError> {
    let entries = config.shared_entries(root)?;
    Ok(BranchProfiles::from_config_entries(
        entries
            .iter()
            .map(|entry| (entry.key.as_str(), entry.value.as_str())),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::repository_config::ConfigEntry;
    use crate::queries::repository_settings::fakes::{FakeConfig, FakeFiles};

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    fn config() -> Arc<FakeConfig> {
        let config = Arc::new(FakeConfig::default());
        *config.shared.lock().expect("lock") = vec![
            ConfigEntry::new("cherrygit-profile.main.name", "Production"),
            ConfigEntry::new("cherrygit-profile.main.color", "#d32f2f"),
            ConfigEntry::new("cherrygit-profile.main.confirm-push", "true"),
        ];
        config
    }

    #[test]
    fn profiles_load_from_the_shared_gitconfig() {
        let snapshot =
            LoadBranchProfiles::new(config(), Arc::new(FakeFiles::with(&[(".gitconfig", "")])))
                .execute(root())
                .expect("load");
        assert!(snapshot.enabled);
        let profile = snapshot.profiles.for_branch("main").expect("profile");
        assert_eq!(profile.name(), "Production");
        assert!(profile.confirm_push());
    }

    #[test]
    fn without_a_gitconfig_there_are_no_profiles() {
        let none = LoadBranchProfiles::new(config(), Arc::new(FakeFiles::default()))
            .execute(root())
            .expect("load");
        assert_eq!(none, BranchProfilesSnapshot::default());
        let only_editor = LoadBranchProfiles::new(
            config(),
            Arc::new(FakeFiles::with(&[(".editorconfig", "")])),
        )
        .execute(root())
        .expect("load");
        assert!(only_editor.enabled);
        assert!(only_editor.profiles.is_empty());
    }

    #[test]
    fn git_failures_are_reported() {
        let failing = Arc::new(FakeConfig {
            fail: true,
            ..FakeConfig::default()
        });
        let result =
            LoadBranchProfiles::new(failing, Arc::new(FakeFiles::with(&[(".gitconfig", "")])))
                .execute(root());
        assert!(matches!(result, Err(ApplicationError::Repository(_))));
    }
}
