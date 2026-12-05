//! Recently used repositories stored as a versioned TOML file.
//!
//! Schema (version 2): the pinned repositories first, in the user's order,
//! then the others, most recently used first. `last_opened` names the
//! repository opened last.
//!
//! ```toml
//! version = 2
//! last_opened = "/home/me/code/design-tokens"
//!
//! [[repository]]
//! path = "/home/me/code/orbit-api"
//! pinned = true
//!
//! [[repository]]
//! path = "/home/me/code/design-tokens"
//! ```
//!
//! Version 1 files have neither `pinned` nor `last_opened`: they load as an
//! unpinned list whose first entry was opened last. Files from a newer
//! version are read as far as this build understands them (a warning is
//! logged).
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
const SCHEMA_VERSION: u32 = 2;

/// On-disk representation of [`RecentRepositories`].
#[derive(Debug, Serialize, Deserialize)]
struct RecentFile {
    #[serde(default = "current_version")]
    version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_opened: Option<String>,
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
    #[serde(default, skip_serializing_if = "is_false")]
    pinned: bool,
}

/// serde's `skip_serializing_if` passes a reference.
fn is_false(value: &bool) -> bool {
    !*value
}

/// `path` as a string, or `None` (with a warning) when it is not UTF-8.
fn utf8_path(path: &Path) -> Option<String> {
    let text = path.to_str().map(str::to_owned);
    if text.is_none() {
        tracing::warn!(
            path = %path.display(),
            "repository path is not valid UTF-8; not saved in recent list"
        );
    }
    text
}

impl From<&RecentRepositories> for RecentFile {
    fn from(recent: &RecentRepositories) -> Self {
        let repositories = recent
            .iter()
            .filter_map(|path| {
                utf8_path(path).map(|text| RepositoryEntry {
                    path: Some(text),
                    pinned: recent.is_pinned(path),
                })
            })
            .collect();
        Self {
            version: SCHEMA_VERSION,
            last_opened: recent.last_opened().and_then(utf8_path),
            repositories,
        }
    }
}

impl From<RecentFile> for RecentRepositories {
    fn from(file: RecentFile) -> Self {
        if file.version > SCHEMA_VERSION {
            tracing::warn!(
                version = file.version,
                supported = SCHEMA_VERSION,
                "recent repositories file is from a newer version; reading what is understood"
            );
        }
        let (pinned, recent): (Vec<_>, Vec<_>) = file
            .repositories
            .into_iter()
            .filter(|entry| entry.path.as_deref().is_some_and(|path| !path.is_empty()))
            .partition(|entry| entry.pinned);
        let paths = |entries: Vec<RepositoryEntry>| {
            entries
                .into_iter()
                .filter_map(|entry| entry.path)
                .map(PathBuf::from)
                .collect::<Vec<_>>()
        };
        let recent = paths(recent);
        // Version 1 lists start with the repository opened last.
        let last_opened = file
            .last_opened
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                (file.version < 2)
                    .then(|| recent.first().cloned())
                    .flatten()
            });
        Self::from_entries(paths(pinned), recent, last_opened)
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
        assert!(text.contains("version = 2"), "{text}");
        assert!(text.contains("[[repository]]"), "{text}");
    }

    #[test]
    fn pinned_entries_and_last_opened_round_trip() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let saved = RecentRepositories::from_entries(
            ["/p2".into(), "/p1".into()],
            ["/a".into(), "/b".into()],
            Some("/p1".into()),
        );
        store.save(&saved).unwrap();
        let loaded = store.load().unwrap();
        assert_eq!(loaded, saved);
        assert_eq!(loaded.most_recent(), Some(Path::new("/p1")));
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("pinned = true"), "{text}");
        assert!(text.contains("last_opened = \"/p1\""), "{text}");
    }

    #[test]
    fn version_1_file_loads_unpinned_with_the_first_opened_last() {
        let loaded = load_text(
            "version = 1\n[[repository]]\npath = \"/b\"\n[[repository]]\npath = \"/a\"\n",
        );
        assert_eq!(loaded.pinned_count(), 0);
        assert_eq!(
            loaded.iter().collect::<Vec<_>>(),
            [Path::new("/b"), Path::new("/a")]
        );
        assert_eq!(loaded.last_opened(), Some(Path::new("/b")));
    }

    #[test]
    fn pinned_entries_come_first_whatever_their_place_in_the_file() {
        let loaded = load_text(
            "version = 2\n[[repository]]\npath = \"/a\"\n[[repository]]\npath = \"/p\"\npinned = true\n",
        );
        assert_eq!(
            loaded.iter().collect::<Vec<_>>(),
            [Path::new("/p"), Path::new("/a")]
        );
        assert_eq!(loaded.last_opened(), None);
    }

    #[test]
    fn newer_file_is_read_as_far_as_understood() {
        let loaded = load_text(
            "version = 99\nfuture = 1\n[[repository]]\npath = \"/p\"\npinned = true\ncolor = \"red\"\n",
        );
        assert_eq!(loaded.iter().collect::<Vec<_>>(), [Path::new("/p")]);
        assert!(loaded.is_pinned(Path::new("/p")));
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
