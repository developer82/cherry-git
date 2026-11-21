//! Recently used repositories stored as a versioned TOML file.
//!
//! Schema (version 1), most recently used first:
//!
//! ```toml
//! version = 1
//!
//! [[repository]]
//! path = "/home/me/code/orbit-api"
//!
//! [[repository]]
//! path = "/home/me/code/design-tokens"
//! ```
//!
//! TOML strings are UTF-8, so a repository whose path is not valid UTF-8 is
//! not saved (a warning is logged). Entries without a `path` are ignored.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use cherry_git_application::{RecentRepositoriesStore, RecentRepositoriesStoreError};
use cherry_git_domain::RecentRepositories;
use serde::{Deserialize, Serialize};

use super::atomic_file::write_atomically;

/// Schema version written by this build.
const SCHEMA_VERSION: u32 = 1;

/// On-disk representation of [`RecentRepositories`].
#[derive(Debug, Serialize, Deserialize)]
struct RecentFile {
    #[serde(default = "current_version")]
    version: u32,
    #[serde(default, rename = "repository")]
    repositories: Vec<RepositoryEntry>,
}

fn current_version() -> u32 {
    SCHEMA_VERSION
}

#[derive(Debug, Serialize, Deserialize)]
struct RepositoryEntry {
    #[serde(default)]
    path: Option<String>,
}

impl From<&RecentRepositories> for RecentFile {
    fn from(recent: &RecentRepositories) -> Self {
        let repositories = recent
            .iter()
            .filter_map(|path| match path.to_str() {
                Some(path) => Some(RepositoryEntry {
                    path: Some(path.to_owned()),
                }),
                None => {
                    tracing::warn!(
                        path = %path.display(),
                        "repository path is not valid UTF-8; not saved in recent list"
                    );
                    None
                }
            })
            .collect();
        Self {
            version: SCHEMA_VERSION,
            repositories,
        }
    }
}

impl From<RecentFile> for RecentRepositories {
    fn from(file: RecentFile) -> Self {
        Self::from_paths(
            file.repositories
                .into_iter()
                .filter_map(|entry| entry.path)
                .filter(|path| !path.is_empty())
                .map(PathBuf::from),
        )
    }
}

/// Stores the recent repositories in a TOML file, replacing it atomically
/// on save.
#[derive(Debug, Clone)]
pub struct TomlRecentRepositoriesStore {
    path: PathBuf,
}

impl TomlRecentRepositoriesStore {
    /// Creates a store backed by the file at `path`. The file and its parent
    /// directories are created on the first save.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Path of the file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl RecentRepositoriesStore for TomlRecentRepositoriesStore {
    fn load(&self) -> Result<RecentRepositories, RecentRepositoriesStoreError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(RecentRepositories::default());
            }
            Err(error) => return Err(Box::new(error)),
        };
        match toml::from_str::<RecentFile>(&text) {
            Ok(file) => Ok(file.into()),
            Err(error) => {
                // A broken list is not worth failing over; it is replaced on
                // the next save.
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "recent repositories file is malformed; starting with an empty list"
                );
                Ok(RecentRepositories::default())
            }
        }
    }

    fn save(&self, recent: &RecentRepositories) -> Result<(), RecentRepositoriesStoreError> {
        let text = toml::to_string(&RecentFile::from(recent))?;
        Ok(write_atomically(&self.path, text.as_bytes())?)
    }
}

/// Keeps the recent repositories in memory for the current session only.
///
/// Fallback for systems without a per-user configuration directory.
#[derive(Debug, Default)]
pub struct InMemoryRecentRepositoriesStore {
    recent: Mutex<RecentRepositories>,
}

impl RecentRepositoriesStore for InMemoryRecentRepositoriesStore {
    fn load(&self) -> Result<RecentRepositories, RecentRepositoriesStoreError> {
        Ok(self
            .recent
            .lock()
            .map_err(|_| "recent repositories lock poisoned")?
            .clone())
    }

    fn save(&self, recent: &RecentRepositories) -> Result<(), RecentRepositoriesStoreError> {
        *self
            .recent
            .lock()
            .map_err(|_| "recent repositories lock poisoned")? = recent.clone();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn store_in(dir: &TempDir) -> TomlRecentRepositoriesStore {
        TomlRecentRepositoriesStore::new(dir.path().join("cherry-git").join("recent.toml"))
    }

    fn recent(paths: &[&str]) -> RecentRepositories {
        RecentRepositories::from_paths(paths.iter().map(PathBuf::from))
    }

    fn load_text(text: &str) -> RecentRepositories {
        let dir = TempDir::new().unwrap();
        let store = TomlRecentRepositoriesStore::new(dir.path().join("recent.toml"));
        fs::write(store.path(), text).unwrap();
        store.load().unwrap()
    }

    #[test]
    fn missing_file_loads_as_empty() {
        let dir = TempDir::new().unwrap();
        assert!(store_in(&dir).load().unwrap().is_empty());
    }

    #[test]
    fn list_round_trips_in_order() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let saved = recent(&["/b", "/a", "/c"]);
        store.save(&saved).unwrap();
        assert_eq!(store.load().unwrap(), saved);
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("version = 1"), "{text}");
        assert!(text.contains("[[repository]]"), "{text}");
    }

    #[test]
    fn malformed_file_loads_as_empty() {
        assert!(load_text("[[repository").is_empty());
    }

    #[test]
    fn entries_without_path_are_ignored() {
        assert_eq!(
            load_text(
                "[[repository]]\n[[repository]]\npath = \"\"\n[[repository]]\npath = \"/x\"\n"
            ),
            recent(&["/x"])
        );
    }

    #[test]
    fn unreadable_path_is_an_error() {
        let dir = TempDir::new().unwrap();
        assert!(TomlRecentRepositoriesStore::new(dir.path()).load().is_err());
    }

    #[test]
    fn failed_save_is_an_error() {
        let dir = TempDir::new().unwrap();
        let target = dir.path().join("recent.toml");
        fs::create_dir_all(target.join("occupied")).unwrap();
        assert!(
            TomlRecentRepositoriesStore::new(&target)
                .save(&recent(&["/a"]))
                .is_err()
        );
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_paths_are_not_saved() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let mut list = recent(&["/ok"]);
        list.record_opened(PathBuf::from(OsStr::from_bytes(b"/caf\xe9")));
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        store.save(&list).unwrap();
        assert_eq!(store.load().unwrap(), recent(&["/ok"]));
    }

    #[test]
    fn in_memory_store_keeps_last_saved_list() {
        let store = InMemoryRecentRepositoriesStore::default();
        assert!(store.load().unwrap().is_empty());
        store.save(&recent(&["/a"])).unwrap();
        assert_eq!(store.load().unwrap(), recent(&["/a"]));
    }
}
