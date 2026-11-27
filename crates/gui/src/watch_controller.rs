//! Watches the open repository for files changed outside the app.
//!
//! Thread ownership: the [`WatchController`] lives on the UI thread and
//! keeps the watch of the open repository. The watcher reports from a
//! background thread; reports are posted to the Slint event loop (as
//! `ChangesBridge.files-changed`), where the changes and repository
//! controllers handle them.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use cherry_git_application::{RepositoryWatcher, WatchEvent, WatchGuard};
use slint::ComponentHandle;

use crate::ui::{ChangesBridge, MainWindow};

/// UI-thread owner of the open repository's watch; see the module
/// documentation.
pub(crate) struct WatchController {
    window: slint::Weak<MainWindow>,
    watcher: Arc<dyn RepositoryWatcher>,
    /// The watched repository and what keeps it watched (`None` for the
    /// guard when watching failed).
    current: RefCell<Option<(PathBuf, Option<WatchGuard>)>>,
}

impl WatchController {
    pub(crate) fn new(
        window: slint::Weak<MainWindow>,
        watcher: Arc<dyn RepositoryWatcher>,
    ) -> Self {
        Self {
            window,
            watcher,
            current: RefCell::default(),
        }
    }

    /// Watches the repository at `root` (stopping the previous watch), or
    /// nothing when `root` is `None`. Does nothing if `root` is already
    /// watched.
    pub(crate) fn set_repository(&self, root: Option<&Path>) {
        let same = self
            .current
            .borrow()
            .as_ref()
            .map(|(watched, _)| watched.as_path())
            == root;
        if same {
            return;
        }
        // Stop the old watch first.
        self.current.borrow_mut().take();
        let Some(root) = root else { return };
        let window = self.window.clone();
        let sink = Box::new(move |event: WatchEvent| {
            let repository = event == WatchEvent::Repository;
            // Fails only once the event loop has stopped.
            let _ = window.upgrade_in_event_loop(move |window| {
                window
                    .global::<ChangesBridge>()
                    .invoke_files_changed(repository);
            });
        });
        let guard = match self.watcher.watch(root, sink) {
            Ok(guard) => Some(guard),
            Err(error) => {
                // The window activation still reads the changes again.
                tracing::warn!(%error, "files changed outside the app won't show until the window is activated");
                None
            }
        };
        *self.current.borrow_mut() = Some((root.to_owned(), guard));
    }

    /// Whether a repository is being watched.
    #[cfg(test)]
    pub(crate) fn is_watching(&self) -> bool {
        self.current
            .borrow()
            .as_ref()
            .is_some_and(|(_, guard)| guard.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cherry_git_application::{WatchError, WatchSink};
    use std::sync::Mutex;

    /// Records watched roots; refuses `/refused`.
    #[derive(Default)]
    struct FixtureWatcher {
        watched: Mutex<Vec<PathBuf>>,
        sinks: Mutex<Vec<WatchSink>>,
    }

    impl RepositoryWatcher for FixtureWatcher {
        fn watch(&self, root: &Path, sink: WatchSink) -> Result<WatchGuard, WatchError> {
            if root == Path::new("/refused") {
                return Err(WatchError("too many watches".into()));
            }
            self.watched.lock().unwrap().push(root.to_owned());
            self.sinks.lock().unwrap().push(sink);
            Ok(WatchGuard::new(()))
        }
    }

    #[test]
    fn watches_the_open_repository_once() {
        let window = crate::toast_controller::tests::window();
        let watcher = Arc::new(FixtureWatcher::default());
        let controller = WatchController::new(window.as_weak(), watcher.clone());
        controller.set_repository(Some(Path::new("/a")));
        controller.set_repository(Some(Path::new("/a")));
        assert!(controller.is_watching());
        controller.set_repository(Some(Path::new("/b")));
        assert_eq!(
            *watcher.watched.lock().unwrap(),
            [PathBuf::from("/a"), PathBuf::from("/b")]
        );
        controller.set_repository(None);
        assert!(!controller.is_watching());
        controller.set_repository(Some(Path::new("/refused")));
        assert!(!controller.is_watching(), "failure is logged, not fatal");
        controller.set_repository(Some(Path::new("/refused")));
        assert_eq!(watcher.watched.lock().unwrap().len(), 2, "not retried");
    }
}
