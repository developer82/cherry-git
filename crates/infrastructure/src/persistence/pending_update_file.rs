//! The downloaded-but-not-installed update, stored as a versioned TOML
//! file so it survives a restart.
//!
//! Schema (version 1):
//!
//! ```toml
//! version = 1
//!
//! [update]
//! version = "1.2.0"
//! archive = "/Users/me/Library/Caches/cherry-git/updates/cherry-git-1.2.0-macos-aarch64.zip"
//! sha256 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"
//! ```
//!
//! A malformed file loads as "nothing pending": the update is simply found
//! and downloaded again.

use std::fs;
use std::io;
use std::path::PathBuf;

use cherry_git_application::{PendingUpdateStore, UpdateError};
use cherry_git_domain::{AppVersion, PendingUpdate, decode_sha256, encode_sha256};
use serde::{Deserialize, Serialize};

use super::atomic_file::write_atomically;

/// Schema version written by this build.
const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct PendingUpdateFile {
    #[serde(default = "current_version")]
    version: u32,
    #[serde(default)]
    update: Option<UpdateEntry>,
}

fn current_version() -> u32 {
    SCHEMA_VERSION
}

#[derive(Debug, Serialize, Deserialize)]
struct UpdateEntry {
    version: String,
    archive: PathBuf,
    sha256: String,
}

impl UpdateEntry {
    fn pending(self) -> Option<PendingUpdate> {
        Some(PendingUpdate {
            version: AppVersion::parse(&self.version).ok()?,
            archive_path: self.archive,
            sha256: decode_sha256(&self.sha256)?,
        })
    }
}

/// Stores the pending update in a TOML file, replacing it atomically.
#[derive(Debug, Clone)]
pub struct TomlPendingUpdateStore {
    path: PathBuf,
}

impl TomlPendingUpdateStore {
    /// A store backed by the file at `path`, created on the first save.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }
}

fn io_error(error: impl std::fmt::Display) -> UpdateError {
    UpdateError::Io(error.to_string())
}

impl PendingUpdateStore for TomlPendingUpdateStore {
    fn load(&self) -> Result<Option<PendingUpdate>, UpdateError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io_error(error)),
        };
        match toml::from_str::<PendingUpdateFile>(&text) {
            Ok(file) => Ok(file.update.and_then(UpdateEntry::pending)),
            Err(error) => {
                tracing::warn!(%error, "pending update file is malformed; ignoring it");
                Ok(None)
            }
        }
    }

    fn save(&self, update: &PendingUpdate) -> Result<(), UpdateError> {
        let file = PendingUpdateFile {
            version: SCHEMA_VERSION,
            update: Some(UpdateEntry {
                version: update.version.to_string(),
                archive: update.archive_path.clone(),
                sha256: encode_sha256(&update.sha256),
            }),
        };
        let text = toml::to_string(&file).map_err(io_error)?;
        write_atomically(&self.path, text.as_bytes()).map_err(io_error)
    }

    fn clear(&self) -> Result<(), UpdateError> {
        match fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(io_error(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending() -> PendingUpdate {
        PendingUpdate {
            version: AppVersion::parse("1.2.0-beta.1").unwrap(),
            archive_path: PathBuf::from("/cache/updates/a.zip"),
            sha256: [0xab; 32],
        }
    }

    #[test]
    fn round_trips_and_clears() {
        let folder = tempfile::tempdir().unwrap();
        let store = TomlPendingUpdateStore::new(folder.path().join("config/pending_update.toml"));
        assert_eq!(store.load(), Ok(None));
        store.save(&pending()).unwrap();
        assert_eq!(store.load(), Ok(Some(pending())));
        store.clear().unwrap();
        assert_eq!(store.load(), Ok(None));
        store.clear().unwrap();
    }

    #[test]
    fn malformed_files_hold_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("pending_update.toml");
        let store = TomlPendingUpdateStore::new(&path);
        for text in [
            "not toml [",
            "version = 1\n",
            "[update]\nversion = \"x\"\narchive = \"a\"\nsha256 = \"00\"\n",
            "[update]\nversion = \"1.0.0\"\narchive = \"a\"\nsha256 = \"zz\"\n",
        ] {
            fs::write(&path, text).unwrap();
            assert_eq!(store.load(), Ok(None), "{text}");
        }
    }

    #[test]
    fn unreadable_files_are_errors() {
        let folder = tempfile::tempdir().unwrap();
        // A folder where the file should be cannot be read as text.
        let store = TomlPendingUpdateStore::new(folder.path());
        assert!(matches!(store.load(), Err(UpdateError::Io(_))));
        assert!(matches!(store.clear(), Err(UpdateError::Io(_))));
    }
}
