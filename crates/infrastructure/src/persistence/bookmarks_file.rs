//! Commit bookmarks of every repository, stored as a versioned TOML file.
//!
//! Schema (version 1):
//!
//! ```toml
//! version = 1
//!
//! [[repository]]
//! path = "/home/me/code/orbit-api"
//!
//! [[repository.bookmark]]
//! name = "Last good build"
//! commit = "4f1c2e…"
//! ```
//!
//! TOML strings are UTF-8, so bookmarks of a repository whose path is not
//! valid UTF-8 are kept in memory only (a warning is logged). A malformed
//! file is treated as empty and replaced on the next save.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use cherry_git_application::{BookmarkStore, BookmarkStoreError};
use cherry_git_domain::{Bookmark, Bookmarks};
use serde::{Deserialize, Serialize};

use super::atomic_file::write_atomically;

/// Schema version written by this build.
const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Default, Serialize, Deserialize)]
struct BookmarksFile {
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
    path: String,
    #[serde(default, rename = "bookmark")]
    bookmarks: Vec<BookmarkEntry>,
}

#[derive(Debug, Serialize, Deserialize)]
struct BookmarkEntry {
    #[serde(default)]
    name: String,
    #[serde(default)]
    commit: String,
}

impl RepositoryEntry {
    fn bookmarks(&self) -> Bookmarks {
        Bookmarks::from_entries(self.bookmarks.iter().map(|entry| Bookmark {
            name: entry.name.clone(),
            commit_id: entry.commit.clone(),
        }))
    }
}

/// Stores bookmarks in a TOML file, replacing it atomically on save.
#[derive(Debug)]
pub struct TomlBookmarkStore {
    path: PathBuf,
    /// Serializes read-modify-write cycles of the file.
    lock: Mutex<()>,
}

impl TomlBookmarkStore {
    /// Creates a store backed by the file at `path`. The file and its parent
    /// directories are created on the first save.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            lock: Mutex::new(()),
        }
    }

    fn read(&self) -> Result<BookmarksFile, BookmarkStoreError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(BookmarksFile::default());
            }
            Err(error) => return Err(Box::new(error)),
        };
        Ok(toml::from_str(&text).unwrap_or_else(|error| {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "bookmarks file is malformed; starting without bookmarks"
            );
            BookmarksFile::default()
        }))
    }
}

impl BookmarkStore for TomlBookmarkStore {
    fn load(&self, root: &Path) -> Result<Bookmarks, BookmarkStoreError> {
        let _guard = self.lock.lock().map_err(|_| "bookmark store poisoned")?;
        let Some(key) = root.to_str() else {
            return Ok(Bookmarks::default());
        };
        Ok(self
            .read()?
            .repositories
            .iter()
            .find(|entry| entry.path == key)
            .map(RepositoryEntry::bookmarks)
            .unwrap_or_default())
    }

    fn save(&self, root: &Path, bookmarks: &Bookmarks) -> Result<(), BookmarkStoreError> {
        let _guard = self.lock.lock().map_err(|_| "bookmark store poisoned")?;
        let Some(key) = root.to_str() else {
            tracing::warn!(
                path = %root.display(),
                "repository path is not valid UTF-8; bookmarks not saved"
            );
            return Ok(());
        };
        let mut file = self.read()?;
        file.version = SCHEMA_VERSION;
        file.repositories.retain(|entry| entry.path != key);
        if !bookmarks.is_empty() {
            file.repositories.push(RepositoryEntry {
                path: key.to_owned(),
                bookmarks: bookmarks
                    .entries()
                    .iter()
                    .map(|bookmark| BookmarkEntry {
                        name: bookmark.name.clone(),
                        commit: bookmark.commit_id.clone(),
                    })
                    .collect(),
            });
        }
        let text = toml::to_string(&file)?;
        Ok(write_atomically(&self.path, text.as_bytes())?)
    }
}

/// Keeps bookmarks in memory for the current session only.
///
/// Fallback for systems without a per-user data directory.
#[derive(Debug, Default)]
pub struct InMemoryBookmarkStore {
    bookmarks: Mutex<HashMap<PathBuf, Bookmarks>>,
}

impl BookmarkStore for InMemoryBookmarkStore {
    fn load(&self, root: &Path) -> Result<Bookmarks, BookmarkStoreError> {
        Ok(self
            .bookmarks
            .lock()
            .map_err(|_| "bookmark store poisoned")?
            .get(root)
            .cloned()
            .unwrap_or_default())
    }

    fn save(&self, root: &Path, bookmarks: &Bookmarks) -> Result<(), BookmarkStoreError> {
        self.bookmarks
            .lock()
            .map_err(|_| "bookmark store poisoned")?
            .insert(root.to_owned(), bookmarks.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bookmarks(entries: &[(&str, &str)]) -> Bookmarks {
        Bookmarks::from_entries(entries.iter().map(|(name, id)| Bookmark {
            name: (*name).to_owned(),
            commit_id: (*id).to_owned(),
        }))
    }

    #[test]
    fn bookmarks_round_trip_per_repository() {
        let directory = tempfile::tempdir().unwrap();
        let store = TomlBookmarkStore::new(directory.path().join("data").join("bookmarks.toml"));
        let first = Path::new("/code/first");
        let second = Path::new("/code/second");
        assert!(store.load(first).unwrap().is_empty());
        store
            .save(first, &bookmarks(&[("A", "aaa"), ("B", "bbb")]))
            .unwrap();
        store.save(second, &bookmarks(&[("C", "ccc")])).unwrap();
        store.save(first, &bookmarks(&[("B", "bbb")])).unwrap();
        assert_eq!(store.load(first).unwrap(), bookmarks(&[("B", "bbb")]));
        assert_eq!(store.load(second).unwrap(), bookmarks(&[("C", "ccc")]));
        // Saving none removes the repository's entry.
        store.save(second, &Bookmarks::default()).unwrap();
        let text =
            fs::read_to_string(directory.path().join("data").join("bookmarks.toml")).unwrap();
        assert!(text.contains("version = 1"));
        assert!(!text.contains("/code/second"));
    }

    #[test]
    fn malformed_files_and_entries_are_tolerated() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("bookmarks.toml");
        fs::write(&path, "this is [not toml").unwrap();
        let store = TomlBookmarkStore::new(&path);
        assert!(store.load(Path::new("/code/first")).unwrap().is_empty());
        fs::write(
            &path,
            "[[repository]]\npath = \"/code/first\"\n[[repository.bookmark]]\nname = \"\"\ncommit = \"aaa\"\n[[repository.bookmark]]\nname = \"Ok\"\ncommit = \"bbb\"\n",
        )
        .unwrap();
        assert_eq!(
            store.load(Path::new("/code/first")).unwrap(),
            bookmarks(&[("Ok", "bbb")])
        );
        // Still writable after a malformed read.
        store
            .save(Path::new("/code/first"), &bookmarks(&[("X", "xxx")]))
            .unwrap();
        assert_eq!(
            store.load(Path::new("/code/first")).unwrap(),
            bookmarks(&[("X", "xxx")])
        );
    }

    #[test]
    fn unreadable_files_are_errors() {
        let directory = tempfile::tempdir().unwrap();
        // A directory where the file should be cannot be read as text.
        let store = TomlBookmarkStore::new(directory.path());
        assert!(store.load(Path::new("/code/first")).is_err());
    }

    #[test]
    fn in_memory_store_keeps_bookmarks_for_the_session() {
        let store = InMemoryBookmarkStore::default();
        let root = Path::new("/code/first");
        assert!(store.load(root).unwrap().is_empty());
        store.save(root, &bookmarks(&[("A", "aaa")])).unwrap();
        assert_eq!(store.load(root).unwrap(), bookmarks(&[("A", "aaa")]));
    }
}
