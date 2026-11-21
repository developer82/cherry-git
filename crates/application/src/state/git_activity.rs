//! Recent git commands run by the application, for the Git output view.
//!
//! Thread ownership: shared (`Arc`) between the threads that run git (which
//! add records) and the UI thread (which reads them). The lock guards only
//! the small record list and is never held while calling the listener.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use crate::ports::git_activity::{GitActivityObserver, GitCommandRecord};

/// How many records are kept by default.
pub const DEFAULT_GIT_ACTIVITY_CAPACITY: usize = 500;

/// Called (on any thread) after records were added or cleared.
pub type GitActivityListener = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Records {
    entries: VecDeque<GitCommandRecord>,
    /// Increases on every change, so readers can skip unchanged lists.
    version: u64,
}

/// A bounded log of git commands; the oldest are dropped when full.
pub struct GitActivityFeed {
    capacity: usize,
    records: Mutex<Records>,
    listener: Mutex<Option<GitActivityListener>>,
}

impl GitActivityFeed {
    /// An empty feed keeping at most `capacity` (at least one) records.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            records: Mutex::new(Records::default()),
            listener: Mutex::new(None),
        }
    }

    /// Sets the function called after each change (replacing any earlier
    /// one).
    pub fn set_listener(&self, listener: GitActivityListener) {
        *self.listener.lock().unwrap_or_else(PoisonError::into_inner) = Some(listener);
    }

    /// The kept records, oldest first, and the feed's version.
    #[must_use]
    pub fn records(&self) -> (Vec<GitCommandRecord>, u64) {
        let records = self.records.lock().unwrap_or_else(PoisonError::into_inner);
        (records.entries.iter().cloned().collect(), records.version)
    }

    /// Current version; changes whenever the records change.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .version
    }

    /// Removes all records.
    pub fn clear(&self) {
        {
            let mut records = self.records.lock().unwrap_or_else(PoisonError::into_inner);
            records.entries.clear();
            records.version += 1;
        }
        self.notify();
    }

    fn notify(&self) {
        let listener = self
            .listener
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(listener) = listener {
            listener();
        }
    }
}

impl Default for GitActivityFeed {
    fn default() -> Self {
        Self::new(DEFAULT_GIT_ACTIVITY_CAPACITY)
    }
}

impl GitActivityObserver for GitActivityFeed {
    fn record(&self, record: GitCommandRecord) {
        {
            let mut records = self.records.lock().unwrap_or_else(PoisonError::into_inner);
            if records.entries.len() == self.capacity {
                records.entries.pop_front();
            }
            records.entries.push_back(record);
            records.version += 1;
        }
        self.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;

    fn record(name: &str) -> GitCommandRecord {
        GitCommandRecord {
            arguments: vec![name.to_owned()],
            exit_code: Some(0),
            duration: Duration::from_millis(3),
            error_output: String::new(),
        }
    }

    #[test]
    fn keeps_records_in_order_and_drops_the_oldest_when_full() {
        let feed = GitActivityFeed::new(2);
        feed.record(record("status"));
        feed.record(record("log"));
        feed.record(record("diff"));
        let (records, version) = feed.records();
        let names: Vec<_> = records.iter().map(|r| r.arguments[0].as_str()).collect();
        assert_eq!(names, ["log", "diff"]);
        assert_eq!(version, 3);
        assert_eq!(feed.version(), 3);
    }

    #[test]
    fn clear_empties_and_changes_version() {
        let feed = GitActivityFeed::default();
        feed.record(record("status"));
        feed.clear();
        let (records, version) = feed.records();
        assert!(records.is_empty());
        assert_eq!(version, 2);
    }

    #[test]
    fn listener_is_called_after_each_change_without_the_lock_held() {
        let feed = Arc::new(GitActivityFeed::new(0));
        let calls = Arc::new(AtomicUsize::new(0));
        let listener_feed = Arc::downgrade(&feed);
        let listener_calls = Arc::clone(&calls);
        feed.set_listener(Arc::new(move || {
            // Reading inside the listener would deadlock if the lock were held.
            let feed = listener_feed.upgrade().unwrap();
            assert!(feed.records().0.len() <= 1);
            listener_calls.fetch_add(1, Ordering::SeqCst);
        }));
        feed.record(record("status"));
        feed.record(record("log"));
        feed.clear();
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn success_is_exit_code_zero() {
        let mut failed = record("push");
        assert!(failed.succeeded());
        failed.exit_code = Some(1);
        assert!(!failed.succeeded());
        failed.exit_code = None;
        assert!(!failed.succeeded());
    }
}
