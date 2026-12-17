//! The images and videos the page may fetch: those of the preview it shows.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use cherry_git_domain::MediaFile;

/// Files by the number the page asks for them with. Shared between the
/// surface and the web view's request handler.
#[derive(Clone, Default)]
pub(super) struct MediaStore(Arc<Mutex<Files>>);

#[derive(Default)]
struct Files {
    /// The preview the files belong to.
    key: Option<String>,
    by_id: HashMap<u64, MediaFile>,
    /// Never used twice, so an answer cannot be taken from a cache.
    last_id: u64,
}

impl MediaStore {
    fn files(&self) -> MutexGuard<'_, Files> {
        // Every change leaves the map whole, so a panic elsewhere is fine.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts over for what is shown next: the preview named `key`, or
    /// nothing to fetch.
    pub(super) fn show(&self, key: Option<&str>) {
        let mut files = self.files();
        files.key = key.map(str::to_owned);
        files.by_id.clear();
    }

    /// Drops the files if they belong to the preview named `key`.
    pub(super) fn forget(&self, key: &str) {
        let mut files = self.files();
        if files.key.as_deref() == Some(key) {
            files.by_id.clear();
        }
    }

    /// Keeps `file` and returns its number.
    pub(super) fn add(&self, file: MediaFile) -> u64 {
        let mut files = self.files();
        files.last_id += 1;
        let id = files.last_id;
        files.by_id.insert(id, file);
        id
    }

    /// The file at `path` (`/media/<number>`).
    pub(super) fn at(&self, path: &str) -> Option<MediaFile> {
        let id: u64 = path.strip_prefix("/media/")?.parse().ok()?;
        self.files().by_id.get(&id).cloned()
    }
}
