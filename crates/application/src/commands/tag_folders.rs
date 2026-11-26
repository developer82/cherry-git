//! Command changing the repository's tag folders (stored in the shared
//! `.gitconfig`, which is staged after every change).

use std::collections::HashSet;
use std::path::Path;

use cherry_git_domain::{FolderPath, SHARED_GITCONFIG_FILE_NAME, TagFolderTree};

use crate::commands::repository_settings::SharedSettingsPorts;
use crate::errors::ApplicationError;
use crate::queries::repository_settings::load_tree;

/// One change to the tag folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagFolderChange {
    /// Create folder `name` inside `parent` (`None`: top level).
    Create {
        /// The containing folder.
        parent: Option<FolderPath>,
        /// The new folder's name.
        name: String,
    },
    /// Rename a folder.
    Rename {
        /// The folder.
        path: FolderPath,
        /// Its new name.
        name: String,
    },
    /// Delete a folder, moving its contents up.
    Delete(FolderPath),
    /// Move a folder into another (`None`: top level).
    MoveFolder {
        /// The folder.
        path: FolderPath,
        /// Where it goes.
        parent: Option<FolderPath>,
    },
    /// File a tag into a folder (`None`: unfile it).
    FileTag {
        /// The tag name.
        tag: String,
        /// Where it goes.
        folder: Option<FolderPath>,
    },
    /// Set or clear a folder's pattern.
    SetPattern {
        /// The folder.
        path: FolderPath,
        /// The glob, or `None` to clear it.
        pattern: Option<String>,
    },
    /// Forget filed tags this clone does not have, inside `scope` (`None`:
    /// everywhere).
    PruneMissing {
        /// The tags that exist.
        existing: Vec<String>,
        /// Where to prune.
        scope: Option<FolderPath>,
    },
}

/// Applies a [`TagFolderChange`] to the shared `.gitconfig` and stages it.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct ChangeTagFolders {
    ports: SharedSettingsPorts,
}

impl ChangeTagFolders {
    /// Creates the command.
    #[must_use]
    pub fn new(ports: SharedSettingsPorts) -> Self {
        Self { ports }
    }

    /// Applies `change` and returns the new folders.
    ///
    /// # Errors
    ///
    /// Settings are not enabled, the change is invalid, or git or the file
    /// system fails. Nothing is written when the change is rejected.
    pub fn execute(
        &self,
        root: &Path,
        change: &TagFolderChange,
    ) -> Result<TagFolderTree, ApplicationError> {
        self.ports.ensure_gitconfig(root)?;
        let mut tree = load_tree(self.ports.config(), root)?;
        apply(&mut tree, change)?;
        let text = self
            .ports
            .files()
            .read_text(root, SHARED_GITCONFIG_FILE_NAME)?
            .unwrap_or_default();
        self.ports
            .files()
            .write_text(root, SHARED_GITCONFIG_FILE_NAME, &tree.write_into(&text))?;
        self.ports
            .config()
            .stage(root, &[SHARED_GITCONFIG_FILE_NAME])?;
        tracing::info!(folders = tree.folders().len(), "changed tag folders");
        Ok(tree)
    }
}

fn apply(tree: &mut TagFolderTree, change: &TagFolderChange) -> Result<(), ApplicationError> {
    match change {
        TagFolderChange::Create { parent, name } => {
            tree.create(parent.as_ref(), name)?;
        }
        TagFolderChange::Rename { path, name } => {
            tree.rename(path, name)?;
        }
        TagFolderChange::Delete(path) => tree.delete(path)?,
        TagFolderChange::MoveFolder { path, parent } => {
            tree.move_folder(path, parent.as_ref())?;
        }
        TagFolderChange::FileTag { tag, folder } => tree.file_tag(tag, folder.as_ref())?,
        TagFolderChange::SetPattern { path, pattern } => {
            tree.set_pattern(path, pattern.as_deref())?;
        }
        TagFolderChange::PruneMissing { existing, scope } => {
            let existing: HashSet<&str> = existing.iter().map(String::as_str).collect();
            tree.prune_missing(&existing, scope.as_ref());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::ports::repository_config::ConfigEntry;
    use crate::queries::repository_settings::fakes::{FakeConfig, FakeFiles};
    use cherry_git_domain::{DEFAULT_SHARED_GITCONFIG, TagFolderError};

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    fn path(text: &str) -> FolderPath {
        FolderPath::parse(text).expect("path")
    }

    fn setup(entries: &[(&str, &str)]) -> (Arc<FakeConfig>, Arc<FakeFiles>, ChangeTagFolders) {
        let config = Arc::new(FakeConfig::default());
        *config.shared.lock().expect("lock") = entries
            .iter()
            .map(|(key, value)| ConfigEntry::new(key, value))
            .collect();
        let files = Arc::new(FakeFiles::with(&[(
            ".gitconfig",
            "[pull]\n\trebase = true\n[cherrygit-tags]\n\tfolder = \"Old\"\n",
        )]));
        let command =
            ChangeTagFolders::new(SharedSettingsPorts::new(config.clone(), files.clone()));
        (config, files, command)
    }

    #[test]
    fn create_writes_the_folder_and_stages() {
        let (config, files, command) = setup(&[("cherrygit-tags.folder", "Old")]);
        let tree = command
            .execute(
                root(),
                &TagFolderChange::Create {
                    parent: Some(path("Old")),
                    name: "New".to_owned(),
                },
            )
            .expect("create");
        assert!(tree.folder(&path("Old/New")).is_some());
        assert_eq!(
            files.text(".gitconfig").as_deref(),
            Some(
                "[pull]\n\trebase = true\n[cherrygit-tags]\n\tfolder = \"Old\"\n\tfolder = \"Old/New\"\n"
            )
        );
        assert_eq!(*config.staged.lock().expect("lock"), [".gitconfig"]);
    }

    #[test]
    fn every_change_kind_applies() {
        let entries = [
            ("cherrygit-tags.folder", "A"),
            ("cherrygit-tags.folder", "B"),
            ("cherrygit-tag-folder.A.tag", "v1"),
            ("cherrygit-tag-folder.A.tag", "gone"),
        ];
        let cases = [
            TagFolderChange::Rename {
                path: path("A"),
                name: "C".to_owned(),
            },
            TagFolderChange::Delete(path("A")),
            TagFolderChange::MoveFolder {
                path: path("A"),
                parent: Some(path("B")),
            },
            TagFolderChange::FileTag {
                tag: "v1".to_owned(),
                folder: Some(path("B")),
            },
            TagFolderChange::SetPattern {
                path: path("B"),
                pattern: Some("v*".to_owned()),
            },
            TagFolderChange::PruneMissing {
                existing: vec!["v1".to_owned()],
                scope: None,
            },
        ];
        let checks: [fn(&TagFolderTree) -> bool; 6] = [
            |tree| tree.folder(&path("C")).is_some(),
            |tree| tree.folder(&path("A")).is_none(),
            |tree| tree.folder(&path("B/A")).is_some(),
            |tree| tree.folder(&path("B")).is_some_and(|f| f.tags == ["v1"]),
            |tree| {
                tree.folder(&path("B"))
                    .is_some_and(|f| f.pattern.as_deref() == Some("v*"))
            },
            |tree| tree.folder(&path("A")).is_some_and(|f| f.tags == ["v1"]),
        ];
        for (change, check) in cases.iter().zip(checks) {
            let (_, _, command) = setup(&entries);
            let tree = command.execute(root(), change).expect("change");
            assert!(check(&tree), "{change:?}");
        }
    }

    #[test]
    fn rejected_changes_write_nothing() {
        let (config, files, command) = setup(&[("cherrygit-tags.folder", "Old")]);
        let before = files.text(".gitconfig");
        let result = command.execute(
            root(),
            &TagFolderChange::Create {
                parent: None,
                name: "Old".to_owned(),
            },
        );
        assert!(matches!(
            result,
            Err(ApplicationError::TagFolder(TagFolderError::AlreadyExists))
        ));
        assert_eq!(files.text(".gitconfig"), before);
        assert!(config.staged.lock().expect("lock").is_empty());
    }

    #[test]
    fn disabled_repositories_are_refused() {
        let config = Arc::new(FakeConfig::default());
        let files = Arc::new(FakeFiles::default());
        let command = ChangeTagFolders::new(SharedSettingsPorts::new(config, files.clone()));
        let result = command.execute(
            root(),
            &TagFolderChange::Create {
                parent: None,
                name: "A".to_owned(),
            },
        );
        assert!(matches!(
            result,
            Err(ApplicationError::SharedSettingsNotEnabled)
        ));
        assert!(files.text(".gitconfig").is_none());
    }

    #[test]
    fn missing_gitconfig_is_created_from_defaults() {
        let config = Arc::new(FakeConfig::default());
        let files = Arc::new(FakeFiles::with(&[(".editorconfig", "")]));
        let command = ChangeTagFolders::new(SharedSettingsPorts::new(config, files.clone()));
        command
            .execute(
                root(),
                &TagFolderChange::Create {
                    parent: None,
                    name: "A".to_owned(),
                },
            )
            .expect("create");
        assert_eq!(
            files.text(".gitconfig"),
            Some(format!(
                "{DEFAULT_SHARED_GITCONFIG}[cherrygit-tags]\n\tfolder = \"A\"\n"
            ))
        );
    }
}
