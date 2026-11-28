//! Queries for a repository's shared settings: the settings page snapshot,
//! the tag folders, and the EditorConfig rules for files.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{
    EDITOR_CONFIG_FILE_NAME, EditorConfigFile, EditorProperty, EditorRules, KeyClass,
    LocatedEditorConfig, SHARED_GITCONFIG_FILE_NAME, SharedGitSetting, TagFolderTree, classify_key,
    resolve_rules,
};

use crate::errors::ApplicationError;
use crate::ports::repository_config::{ConfigScope, RepositoryConfig};
use crate::ports::repository_files::RepositoryFiles;

/// Which shared settings files exist at the repository root.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SharedFiles {
    /// `.gitconfig` exists.
    pub gitconfig: bool,
    /// `.editorconfig` exists.
    pub editorconfig: bool,
}

impl SharedFiles {
    /// Repository settings are enabled once either file exists.
    #[must_use]
    pub fn enabled(self) -> bool {
        self.gitconfig || self.editorconfig
    }
}

/// Which shared settings files exist at `root`.
pub(crate) fn shared_files(
    files: &dyn RepositoryFiles,
    root: &Path,
) -> Result<SharedFiles, ApplicationError> {
    Ok(SharedFiles {
        gitconfig: files.read_text(root, SHARED_GITCONFIG_FILE_NAME)?.is_some(),
        editorconfig: files.read_text(root, EDITOR_CONFIG_FILE_NAME)?.is_some(),
    })
}

/// A key in the shared `.gitconfig` that Cherry Git does not manage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreviewedKey {
    /// The key as git prints it.
    pub key: String,
    /// The key can make git run a program or read more configuration.
    pub runs_commands: bool,
}

/// One allow-listed git setting as the settings page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitSettingState {
    /// The setting.
    pub setting: SharedGitSetting,
    /// The value in the shared `.gitconfig`, if set there.
    pub shared: Option<String>,
    /// The value git uses in this clone, if any.
    pub effective: Option<String>,
    /// Where the effective value is set.
    pub effective_scope: Option<ConfigScope>,
    /// The shared value is applied but another file sets a different value
    /// that wins (for example this clone's `.git/config`).
    pub overridden: bool,
}

/// One EditorConfig property of the `[*]` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorPropertyState {
    /// The property.
    pub property: EditorProperty,
    /// Its value in `[*]`, if set there.
    pub value: Option<String>,
}

/// Everything the repository settings page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositorySettingsSnapshot {
    /// Which shared files exist.
    pub files: SharedFiles,
    /// This clone includes the shared `.gitconfig`.
    pub applied: bool,
    /// Keys in the shared file that Cherry Git does not manage.
    pub unreviewed_keys: Vec<UnreviewedKey>,
    /// Every allow-listed git setting, in display order.
    pub git_settings: Vec<GitSettingState>,
    /// Every editable EditorConfig property, in display order.
    pub editor: Vec<EditorPropertyState>,
    /// Sections of `.editorconfig` other than `[*]` (edited by hand).
    pub editor_other_sections: usize,
}

impl RepositorySettingsSnapshot {
    /// Whether any unreviewed key can run commands.
    #[must_use]
    pub fn has_command_keys(&self) -> bool {
        self.unreviewed_keys.iter().any(|key| key.runs_commands)
    }
}

/// Loads the repository settings page.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct LoadRepositorySettings {
    config: Arc<dyn RepositoryConfig>,
    files: Arc<dyn RepositoryFiles>,
}

impl LoadRepositorySettings {
    /// Creates the query with injected ports.
    #[must_use]
    pub fn new(config: Arc<dyn RepositoryConfig>, files: Arc<dyn RepositoryFiles>) -> Self {
        Self { config, files }
    }

    /// The settings of the repository at `root`.
    ///
    /// # Errors
    ///
    /// git or the file system fails.
    pub fn execute(&self, root: &Path) -> Result<RepositorySettingsSnapshot, ApplicationError> {
        let files = shared_files(self.files.as_ref(), root)?;
        let shared = if files.gitconfig {
            self.config.shared_entries(root)?
        } else {
            Vec::new()
        };
        let applied = files.gitconfig && self.config.is_shared_included(root)?;
        let effective = self.config.effective_entries(root)?;

        let mut unreviewed: Vec<UnreviewedKey> = Vec::new();
        let mut shared_values: HashMap<SharedGitSetting, String> = HashMap::new();
        for entry in &shared {
            match classify_key(&entry.key) {
                KeyClass::Shareable(setting) => {
                    shared_values.insert(setting, entry.value.clone());
                }
                KeyClass::CherryGit => {}
                KeyClass::Unreviewed { runs_commands } => {
                    if !unreviewed.iter().any(|key| key.key == entry.key) {
                        unreviewed.push(UnreviewedKey {
                            key: entry.key.clone(),
                            runs_commands,
                        });
                    }
                }
            }
        }

        let git_settings = SharedGitSetting::ALL
            .into_iter()
            .map(|setting| {
                let winner = effective
                    .iter()
                    .rev()
                    .find(|entry| entry.key.eq_ignore_ascii_case(setting.key()));
                let shared = shared_values.get(&setting).cloned();
                let overridden = applied
                    && winner.is_some_and(|winner| {
                        winner.scope != ConfigScope::Shared
                            && shared.as_ref().is_some_and(|shared| {
                                setting.normalize(shared).ok()
                                    != setting.normalize(&winner.value).ok()
                            })
                    });
                GitSettingState {
                    setting,
                    shared,
                    effective: winner.map(|entry| entry.value.clone()),
                    effective_scope: winner.map(|entry| entry.scope),
                    overridden,
                }
            })
            .collect();

        let editor_file = self
            .files
            .read_text(root, EDITOR_CONFIG_FILE_NAME)?
            .map(|text| EditorConfigFile::parse(&text))
            .unwrap_or_default();
        let editor = EditorProperty::ALL
            .into_iter()
            .map(|property| EditorPropertyState {
                property,
                value: editor_file.global(property).map(str::to_owned),
            })
            .collect();

        Ok(RepositorySettingsSnapshot {
            files,
            applied,
            unreviewed_keys: unreviewed,
            git_settings,
            editor,
            editor_other_sections: editor_file.other_section_count(),
        })
    }
}

/// Loads the repository's tag folders.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct LoadTagFolders {
    config: Arc<dyn RepositoryConfig>,
    files: Arc<dyn RepositoryFiles>,
}

/// The tag folders and whether they can be changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagFoldersSnapshot {
    /// Repository settings are enabled, so folders can be created.
    pub enabled: bool,
    /// The folders (empty when none, or not enabled).
    pub tree: TagFolderTree,
}

impl LoadTagFolders {
    /// Creates the query with injected ports.
    #[must_use]
    pub fn new(config: Arc<dyn RepositoryConfig>, files: Arc<dyn RepositoryFiles>) -> Self {
        Self { config, files }
    }

    /// The folders of the repository at `root`.
    ///
    /// # Errors
    ///
    /// git or the file system fails.
    pub fn execute(&self, root: &Path) -> Result<TagFoldersSnapshot, ApplicationError> {
        let files = shared_files(self.files.as_ref(), root)?;
        let tree = if files.gitconfig {
            load_tree(self.config.as_ref(), root)?
        } else {
            TagFolderTree::default()
        };
        Ok(TagFoldersSnapshot {
            enabled: files.enabled(),
            tree,
        })
    }
}

/// Reads the tag folders from the shared `.gitconfig`.
pub(crate) fn load_tree(
    config: &dyn RepositoryConfig,
    root: &Path,
) -> Result<TagFolderTree, ApplicationError> {
    let entries = config.shared_entries(root)?;
    Ok(TagFolderTree::from_config_entries(
        entries
            .iter()
            .map(|entry| (entry.key.as_str(), entry.value.as_str())),
    ))
}

/// Resolves the EditorConfig rules for files of a repository.
///
/// Blocks on the file system; run it off the UI thread.
#[derive(Clone)]
pub struct LoadEditorRules {
    files: Arc<dyn RepositoryFiles>,
}

impl LoadEditorRules {
    /// Creates the query with injected files.
    #[must_use]
    pub fn new(files: Arc<dyn RepositoryFiles>) -> Self {
        Self { files }
    }

    /// The rules for each of `paths` (relative to `root`, `/`-separated),
    /// from the working tree's `.editorconfig` files. Unreadable files are
    /// treated as absent so the diff still shows.
    #[must_use]
    pub fn execute(&self, root: &Path, paths: &[&str]) -> Vec<EditorRules> {
        let directories: BTreeSet<String> = paths
            .iter()
            .flat_map(|path| ancestor_directories(path))
            .collect();
        let located: Vec<LocatedEditorConfig> = directories
            .into_iter()
            .filter_map(|directory| {
                let relative = if directory.is_empty() {
                    EDITOR_CONFIG_FILE_NAME.to_owned()
                } else {
                    format!("{directory}/{EDITOR_CONFIG_FILE_NAME}")
                };
                match self.files.read_text(root, &relative) {
                    Ok(Some(text)) => Some(LocatedEditorConfig {
                        directory,
                        file: EditorConfigFile::parse(&text),
                    }),
                    Ok(None) => None,
                    Err(error) => {
                        tracing::warn!(%error, "could not read an .editorconfig");
                        None
                    }
                }
            })
            .collect();
        paths
            .iter()
            .map(|path| resolve_rules(&located, path))
            .collect()
    }
}

/// `""`, `a`, `a/b` for `a/b/file`.
fn ancestor_directories(path: &str) -> Vec<String> {
    let mut directories = vec![String::new()];
    let parts: Vec<&str> = path.split('/').collect();
    for length in 1..parts.len() {
        directories.push(parts[..length].join("/"));
    }
    directories
}

#[cfg(test)]
pub(crate) mod fakes {
    //! In-memory fakes for the shared settings ports.

    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::Mutex;

    use crate::ports::git_repository::GitError;
    use crate::ports::repository_config::{ConfigEntry, RepositoryConfig, ScopedEntry};
    use crate::ports::repository_files::{RepositoryFileError, RepositoryFiles};

    /// Fake git configuration.
    #[derive(Default)]
    pub(crate) struct FakeConfig {
        pub shared: Mutex<Vec<ConfigEntry>>,
        pub effective: Mutex<Vec<ScopedEntry>>,
        pub included: Mutex<bool>,
        pub staged: Mutex<Vec<String>>,
        pub staged_removals: Mutex<Vec<String>>,
        pub fail: bool,
    }

    impl FakeConfig {
        fn check(&self) -> Result<(), GitError> {
            if self.fail {
                Err(GitError::GitNotFound)
            } else {
                Ok(())
            }
        }
    }

    impl RepositoryConfig for FakeConfig {
        fn shared_entries(&self, _root: &Path) -> Result<Vec<ConfigEntry>, GitError> {
            self.check()?;
            Ok(self.shared.lock().expect("lock").clone())
        }

        fn set_shared_value(
            &self,
            _root: &Path,
            key: &str,
            value: Option<&str>,
        ) -> Result<(), GitError> {
            self.check()?;
            let mut shared = self.shared.lock().expect("lock");
            shared.retain(|entry| !entry.key.eq_ignore_ascii_case(key));
            if let Some(value) = value {
                shared.push(ConfigEntry::new(&key.to_ascii_lowercase(), value));
            }
            Ok(())
        }

        fn effective_entries(&self, _root: &Path) -> Result<Vec<ScopedEntry>, GitError> {
            self.check()?;
            Ok(self.effective.lock().expect("lock").clone())
        }

        fn is_shared_included(&self, _root: &Path) -> Result<bool, GitError> {
            self.check()?;
            Ok(*self.included.lock().expect("lock"))
        }

        fn include_shared(&self, _root: &Path) -> Result<(), GitError> {
            self.check()?;
            *self.included.lock().expect("lock") = true;
            Ok(())
        }

        fn remove_shared_include(&self, _root: &Path) -> Result<(), GitError> {
            self.check()?;
            *self.included.lock().expect("lock") = false;
            Ok(())
        }

        fn stage(&self, _root: &Path, paths: &[&str]) -> Result<(), GitError> {
            self.check()?;
            self.staged
                .lock()
                .expect("lock")
                .extend(paths.iter().map(|path| (*path).to_owned()));
            Ok(())
        }

        fn stage_removal(&self, _root: &Path, paths: &[&str]) -> Result<(), GitError> {
            self.check()?;
            self.staged_removals
                .lock()
                .expect("lock")
                .extend(paths.iter().map(|path| (*path).to_owned()));
            Ok(())
        }
    }

    /// Fake working tree: relative path → text (and → bytes for binary
    /// files).
    #[derive(Default)]
    pub(crate) struct FakeFiles {
        pub files: Mutex<HashMap<String, String>>,
        pub binary: Mutex<HashMap<String, Vec<u8>>>,
        pub fail: bool,
    }

    impl FakeFiles {
        pub(crate) fn with(files: &[(&str, &str)]) -> Self {
            Self {
                files: Mutex::new(
                    files
                        .iter()
                        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
                        .collect(),
                ),
                ..Self::default()
            }
        }

        pub(crate) fn text(&self, path: &str) -> Option<String> {
            self.files.lock().expect("lock").get(path).cloned()
        }

        fn error(path: &str) -> RepositoryFileError {
            RepositoryFileError::Io {
                path: path.to_owned(),
                source: std::io::Error::other("fail"),
            }
        }
    }

    impl RepositoryFiles for FakeFiles {
        fn read_text(
            &self,
            _root: &Path,
            relative: &str,
        ) -> Result<Option<String>, RepositoryFileError> {
            if self.fail {
                return Err(Self::error(relative));
            }
            Ok(self.text(relative))
        }

        fn write_text(
            &self,
            _root: &Path,
            relative: &str,
            text: &str,
        ) -> Result<(), RepositoryFileError> {
            if self.fail {
                return Err(Self::error(relative));
            }
            self.files
                .lock()
                .expect("lock")
                .insert(relative.to_owned(), text.to_owned());
            Ok(())
        }

        fn read_bytes(
            &self,
            _root: &Path,
            relative: &str,
        ) -> Result<Option<Vec<u8>>, RepositoryFileError> {
            if self.fail {
                return Err(Self::error(relative));
            }
            Ok(self.binary.lock().expect("lock").get(relative).cloned())
        }

        fn write_bytes(
            &self,
            _root: &Path,
            relative: &str,
            bytes: &[u8],
        ) -> Result<(), RepositoryFileError> {
            if self.fail {
                return Err(Self::error(relative));
            }
            self.binary
                .lock()
                .expect("lock")
                .insert(relative.to_owned(), bytes.to_vec());
            Ok(())
        }

        fn find_root_file(
            &self,
            _root: &Path,
            _names: &[&str],
        ) -> Result<Option<String>, RepositoryFileError> {
            Ok(None)
        }

        fn remove(&self, _root: &Path, relative: &str) -> Result<(), RepositoryFileError> {
            if self.fail {
                return Err(Self::error(relative));
            }
            self.binary.lock().expect("lock").remove(relative);
            self.files.lock().expect("lock").remove(relative);
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fakes::{FakeConfig, FakeFiles};
    use super::*;
    use crate::ports::repository_config::{ConfigEntry, ScopedEntry};
    use cherry_git_domain::{Charset, FolderPath};

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    fn scoped(key: &str, value: &str, scope: ConfigScope) -> ScopedEntry {
        ScopedEntry {
            key: key.to_owned(),
            value: value.to_owned(),
            scope,
        }
    }

    fn state<'a>(snapshot: &'a RepositorySettingsSnapshot, key: &str) -> &'a GitSettingState {
        snapshot
            .git_settings
            .iter()
            .find(|state| state.setting.key() == key)
            .expect("setting")
    }

    #[test]
    fn disabled_repository_has_nothing_shared() {
        let config = Arc::new(FakeConfig::default());
        config.effective.lock().expect("lock").push(scoped(
            "pull.rebase",
            "true",
            ConfigScope::Global,
        ));
        let files = Arc::new(FakeFiles::default());
        let snapshot = LoadRepositorySettings::new(config, files)
            .execute(root())
            .expect("load");
        assert!(!snapshot.files.enabled());
        assert!(!snapshot.applied);
        let pull = state(&snapshot, "pull.rebase");
        assert_eq!(pull.shared, None);
        assert_eq!(pull.effective.as_deref(), Some("true"));
        assert_eq!(pull.effective_scope, Some(ConfigScope::Global));
        assert!(!pull.overridden);
        assert_eq!(snapshot.git_settings.len(), SharedGitSetting::ALL.len());
        assert!(snapshot.editor.iter().all(|state| state.value.is_none()));
    }

    #[test]
    fn shared_values_overrides_and_unreviewed_keys_are_reported() {
        let config = Arc::new(FakeConfig::default());
        *config.included.lock().expect("lock") = true;
        *config.shared.lock().expect("lock") = vec![
            ConfigEntry::new("pull.rebase", "true"),
            ConfigEntry::new("fetch.prune", "yes"),
            ConfigEntry::new("diff.algorithm", "histogram"),
            ConfigEntry::new("cherrygit.version", "1"),
            ConfigEntry::new("core.fsmonitor", "evil"),
            ConfigEntry::new("core.fsmonitor", "evil2"),
            ConfigEntry::new("color.ui", "auto"),
        ];
        *config.effective.lock().expect("lock") = vec![
            scoped("pull.rebase", "false", ConfigScope::Global),
            scoped("pull.rebase", "true", ConfigScope::Shared),
            scoped("fetch.prune", "true", ConfigScope::Shared),
            scoped("fetch.prune", "1", ConfigScope::Local),
            scoped("diff.algorithm", "histogram", ConfigScope::Shared),
            scoped("diff.algorithm", "myers", ConfigScope::Local),
        ];
        let files = Arc::new(FakeFiles::with(&[(".gitconfig", "")]));
        let snapshot = LoadRepositorySettings::new(config, files)
            .execute(root())
            .expect("load");
        assert!(snapshot.applied);
        let pull = state(&snapshot, "pull.rebase");
        assert_eq!(pull.shared.as_deref(), Some("true"));
        assert_eq!(pull.effective_scope, Some(ConfigScope::Shared));
        assert!(!pull.overridden);
        // Same value with another spelling is not an override.
        assert!(!state(&snapshot, "fetch.prune").overridden);
        let diff = state(&snapshot, "diff.algorithm");
        assert!(diff.overridden);
        assert_eq!(diff.effective.as_deref(), Some("myers"));
        assert_eq!(
            snapshot.unreviewed_keys,
            [
                UnreviewedKey {
                    key: "core.fsmonitor".to_owned(),
                    runs_commands: true
                },
                UnreviewedKey {
                    key: "color.ui".to_owned(),
                    runs_commands: false
                },
            ]
        );
        assert!(snapshot.has_command_keys());
    }

    #[test]
    fn overrides_are_not_reported_until_applied() {
        let config = Arc::new(FakeConfig::default());
        *config.shared.lock().expect("lock") =
            vec![ConfigEntry::new("diff.algorithm", "histogram")];
        *config.effective.lock().expect("lock") =
            vec![scoped("diff.algorithm", "myers", ConfigScope::Global)];
        let files = Arc::new(FakeFiles::with(&[(".gitconfig", "")]));
        let snapshot = LoadRepositorySettings::new(config, files)
            .execute(root())
            .expect("load");
        assert!(!snapshot.applied);
        assert!(!state(&snapshot, "diff.algorithm").overridden);
    }

    #[test]
    fn editor_config_global_values_are_listed() {
        let config = Arc::new(FakeConfig::default());
        let files = Arc::new(FakeFiles::with(&[(
            ".editorconfig",
            cherry_git_domain::DEFAULT_EDITOR_CONFIG,
        )]));
        let snapshot = LoadRepositorySettings::new(config, files)
            .execute(root())
            .expect("load");
        assert!(snapshot.files.enabled());
        assert!(!snapshot.files.gitconfig);
        let charset = snapshot
            .editor
            .iter()
            .find(|state| state.property == EditorProperty::Charset)
            .expect("charset");
        assert_eq!(charset.value.as_deref(), Some("utf-8"));
        assert_eq!(snapshot.editor_other_sections, 1);
    }

    #[test]
    fn load_fails_when_ports_fail() {
        let failing_files = Arc::new(FakeFiles {
            fail: true,
            ..FakeFiles::default()
        });
        assert!(
            LoadRepositorySettings::new(Arc::new(FakeConfig::default()), failing_files)
                .execute(root())
                .is_err()
        );
        let failing_config = Arc::new(FakeConfig {
            fail: true,
            ..FakeConfig::default()
        });
        assert!(
            LoadRepositorySettings::new(failing_config, Arc::new(FakeFiles::default()))
                .execute(root())
                .is_err()
        );
    }

    #[test]
    fn tag_folders_load_only_when_the_file_exists() {
        let config = Arc::new(FakeConfig::default());
        *config.shared.lock().expect("lock") =
            vec![ConfigEntry::new("cherrygit-tags.folder", "Releases")];
        let none = LoadTagFolders::new(config.clone(), Arc::new(FakeFiles::default()))
            .execute(root())
            .expect("load");
        assert!(!none.enabled);
        assert!(none.tree.is_empty());
        let only_editor = LoadTagFolders::new(
            config.clone(),
            Arc::new(FakeFiles::with(&[(".editorconfig", "")])),
        )
        .execute(root())
        .expect("load");
        assert!(only_editor.enabled);
        assert!(only_editor.tree.is_empty());
        let loaded = LoadTagFolders::new(config, Arc::new(FakeFiles::with(&[(".gitconfig", "")])))
            .execute(root())
            .expect("load");
        assert!(loaded.enabled);
        assert!(
            loaded
                .tree
                .folder(&FolderPath::parse("Releases").expect("path"))
                .is_some()
        );
    }

    #[test]
    fn editor_rules_resolve_through_nested_files() {
        let files = Arc::new(FakeFiles::with(&[
            (
                ".editorconfig",
                "root = true\n[*]\ncharset = utf-8\ntab_width = 8\n",
            ),
            ("web/.editorconfig", "[*]\ntab_width = 2\n"),
        ]));
        let rules = LoadEditorRules::new(files).execute(root(), &["web/a/b.js", "main.rs"]);
        assert_eq!(rules[0].tab_width, Some(2));
        assert_eq!(rules[0].charset, Some(Charset::Utf8));
        assert_eq!(rules[1].tab_width, Some(8));
    }

    #[test]
    fn unreadable_editor_configs_are_skipped() {
        let files = Arc::new(FakeFiles {
            fail: true,
            ..FakeFiles::default()
        });
        let rules = LoadEditorRules::new(files).execute(root(), &["a.rs"]);
        assert_eq!(rules, [EditorRules::default()]);
    }

    #[test]
    fn ancestors_include_the_root() {
        assert_eq!(ancestor_directories("a.rs"), [""]);
        assert_eq!(ancestor_directories("a/b/c.rs"), ["", "a", "a/b"]);
    }
}
