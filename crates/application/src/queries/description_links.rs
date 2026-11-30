//! Query reading the repository's description links (rules that turn
//! text in commit messages into web links) from the shared `.gitconfig`.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::DescriptionLinks;

use crate::errors::ApplicationError;
use crate::ports::repository_config::RepositoryConfig;
use crate::ports::repository_files::RepositoryFiles;
use crate::queries::repository_settings::shared_files;

/// The description links and whether they can be changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DescriptionLinksSnapshot {
    /// Repository settings are enabled, so links can be added.
    pub enabled: bool,
    /// The rules (empty when none, or when there is no `.gitconfig`).
    pub links: DescriptionLinks,
}

/// Loads a repository's description links.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct LoadDescriptionLinks {
    config: Arc<dyn RepositoryConfig>,
    files: Arc<dyn RepositoryFiles>,
}

impl LoadDescriptionLinks {
    /// Creates the query with injected ports.
    #[must_use]
    pub fn new(config: Arc<dyn RepositoryConfig>, files: Arc<dyn RepositoryFiles>) -> Self {
        Self { config, files }
    }

    /// The description links of the repository at `root`.
    ///
    /// # Errors
    ///
    /// git or the file system fails.
    pub fn execute(&self, root: &Path) -> Result<DescriptionLinksSnapshot, ApplicationError> {
        let files = shared_files(self.files.as_ref(), root)?;
        let links = if files.gitconfig {
            load_links(self.config.as_ref(), root)?
        } else {
            DescriptionLinks::default()
        };
        Ok(DescriptionLinksSnapshot {
            enabled: files.enabled(),
            links,
        })
    }
}

/// Reads the description links from the shared `.gitconfig`.
pub(crate) fn load_links(
    config: &dyn RepositoryConfig,
    root: &Path,
) -> Result<DescriptionLinks, ApplicationError> {
    let entries = config.shared_entries(root)?;
    Ok(DescriptionLinks::from_config_entries(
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
            ConfigEntry::new("cherrygit-link.JIRA.pattern", "[A-Z]+-\\d+"),
            ConfigEntry::new("cherrygit-link.JIRA.url", "https://j.example.com/{value}"),
        ];
        config
    }

    #[test]
    fn links_load_from_the_shared_gitconfig() {
        let snapshot =
            LoadDescriptionLinks::new(config(), Arc::new(FakeFiles::with(&[(".gitconfig", "")])))
                .execute(root())
                .expect("load");
        assert!(snapshot.enabled);
        assert_eq!(snapshot.links.links().len(), 1);
        assert_eq!(snapshot.links.links()[0].name(), "JIRA");
    }

    #[test]
    fn without_a_gitconfig_there_are_no_links() {
        let none = LoadDescriptionLinks::new(config(), Arc::new(FakeFiles::default()))
            .execute(root())
            .expect("load");
        assert_eq!(none, DescriptionLinksSnapshot::default());
        let only_editor = LoadDescriptionLinks::new(
            config(),
            Arc::new(FakeFiles::with(&[(".editorconfig", "")])),
        )
        .execute(root())
        .expect("load");
        assert!(only_editor.enabled);
        assert!(only_editor.links.is_empty());
    }

    #[test]
    fn git_failures_are_reported() {
        let failing = Arc::new(FakeConfig {
            fail: true,
            ..FakeConfig::default()
        });
        let result =
            LoadDescriptionLinks::new(failing, Arc::new(FakeFiles::with(&[(".gitconfig", "")])))
                .execute(root());
        assert!(matches!(result, Err(ApplicationError::Repository(_))));
    }
}
