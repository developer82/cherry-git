//! Port for noticing changes to a repository's files made outside the app
//! (an editor saving, a terminal command, another git client).

use std::path::Path;

use thiserror::Error;

/// What changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchEvent {
    /// Files in the working tree, or the index: the uncommitted changes
    /// may differ.
    WorkingTree,
    /// Branches, tags, `HEAD`, or an operation's state: the history may
    /// differ too.
    Repository,
}

/// Receives the events of one watched repository. Called on a background
/// thread, after a burst of changes has settled (never once per file).
pub type WatchSink = Box<dyn Fn(WatchEvent) + Send + 'static>;

/// Keeps a repository watched; dropping it stops watching.
pub struct WatchGuard {
    /// Whatever keeps the watch alive; only ever dropped.
    _resources: Box<dyn Send>,
}

impl WatchGuard {
    /// Wraps whatever keeps the watch alive.
    #[must_use]
    pub fn new(resources: impl Send + 'static) -> Self {
        Self {
            _resources: Box::new(resources),
        }
    }
}

impl std::fmt::Debug for WatchGuard {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("WatchGuard")
    }
}

/// Why a repository could not be watched.
#[derive(Debug, Error)]
#[error("cannot watch the repository: {0}")]
pub struct WatchError(pub String);

/// Watches repositories for changes on disk.
pub trait RepositoryWatcher: Send + Sync {
    /// Starts watching the repository whose working tree is at `root`,
    /// telling `sink` about changes until the returned guard is dropped.
    ///
    /// # Errors
    ///
    /// [`WatchError`] if the OS refuses (e.g. too many watched folders, or
    /// a file system without change notifications). The caller then has to
    /// read the repository again at other moments instead.
    fn watch(&self, root: &Path, sink: WatchSink) -> Result<WatchGuard, WatchError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guards_keep_their_resources_until_dropped() {
        let marker = std::sync::Arc::new(());
        let guard = WatchGuard::new(std::sync::Arc::clone(&marker));
        assert_eq!(std::sync::Arc::strong_count(&marker), 2);
        assert_eq!(format!("{guard:?}"), "WatchGuard");
        drop(guard);
        assert_eq!(std::sync::Arc::strong_count(&marker), 1);
        assert!(WatchError("x".into()).to_string().contains('x'));
    }
}
