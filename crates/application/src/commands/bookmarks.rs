//! Commands reading and changing a repository's commit bookmarks.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::Bookmarks;

use crate::errors::ApplicationError;
use crate::ports::bookmark_store::BookmarkStore;

/// Reads, adds, and removes commit bookmarks.
///
/// Blocks on the file system; run it off the UI thread.
#[derive(Clone)]
pub struct ManageBookmarks {
    store: Arc<dyn BookmarkStore>,
}

impl ManageBookmarks {
    /// Creates the command with an injected store.
    #[must_use]
    pub fn new(store: Arc<dyn BookmarkStore>) -> Self {
        Self { store }
    }

    /// The bookmarks of the repository at `root`.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::BookmarksUnavailable`] if they cannot be read.
    pub fn load(&self, root: &Path) -> Result<Bookmarks, ApplicationError> {
        self.store
            .load(root)
            .map_err(ApplicationError::BookmarksUnavailable)
    }

    /// Bookmarks `commit_id` as `name` (renaming its bookmark if it has
    /// one) and returns the new bookmarks.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::InvalidBookmark`] if the name is refused, or
    /// [`ApplicationError::BookmarksUnavailable`] /
    /// [`ApplicationError::BookmarksNotSaved`] if storage fails.
    pub fn set(
        &self,
        root: &Path,
        name: &str,
        commit_id: &str,
    ) -> Result<Bookmarks, ApplicationError> {
        let mut bookmarks = self.load(root)?;
        bookmarks.set(name, commit_id)?;
        self.save(root, &bookmarks)?;
        tracing::info!(count = bookmarks.entries().len(), "bookmarked commit");
        Ok(bookmarks)
    }

    /// Removes the bookmark of `commit_id` and returns the new bookmarks.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::BookmarksUnavailable`] /
    /// [`ApplicationError::BookmarksNotSaved`] if storage fails.
    pub fn remove(&self, root: &Path, commit_id: &str) -> Result<Bookmarks, ApplicationError> {
        let mut bookmarks = self.load(root)?;
        if bookmarks.remove(commit_id) {
            self.save(root, &bookmarks)?;
            tracing::info!(count = bookmarks.entries().len(), "removed bookmark");
        }
        Ok(bookmarks)
    }

    fn save(&self, root: &Path, bookmarks: &Bookmarks) -> Result<(), ApplicationError> {
        self.store
            .save(root, bookmarks)
            .map_err(ApplicationError::BookmarksNotSaved)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Mutex;

    use cherry_git_domain::{Bookmark, BookmarkNameProblem};

    use super::*;
    use crate::ports::bookmark_store::BookmarkStoreError;

    #[derive(Default)]
    struct MemoryStore {
        saved: Mutex<HashMap<PathBuf, Bookmarks>>,
        fail_load: bool,
        fail_save: bool,
        saves: Mutex<usize>,
    }

    impl BookmarkStore for MemoryStore {
        fn load(&self, root: &Path) -> Result<Bookmarks, BookmarkStoreError> {
            if self.fail_load {
                return Err("unreadable".into());
            }
            Ok(self
                .saved
                .lock()
                .unwrap()
                .get(root)
                .cloned()
                .unwrap_or_default())
        }

        fn save(&self, root: &Path, bookmarks: &Bookmarks) -> Result<(), BookmarkStoreError> {
            if self.fail_save {
                return Err("read-only".into());
            }
            *self.saves.lock().unwrap() += 1;
            self.saved
                .lock()
                .unwrap()
                .insert(root.to_owned(), bookmarks.clone());
            Ok(())
        }
    }

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    #[test]
    fn bookmarks_are_saved_per_repository() {
        let store = Arc::new(MemoryStore::default());
        let command = ManageBookmarks::new(store.clone());
        command.set(root(), " Release ", "aaa").unwrap();
        command.set(Path::new("/other"), "Other", "bbb").unwrap();
        let bookmarks = command.load(root()).unwrap();
        assert_eq!(
            bookmarks.entries(),
            &[Bookmark {
                name: "Release".into(),
                commit_id: "aaa".into()
            }]
        );
        assert!(command.remove(root(), "aaa").unwrap().is_empty());
        // Removing nothing does not write.
        command.remove(root(), "aaa").unwrap();
        assert_eq!(*store.saves.lock().unwrap(), 3);
        assert_eq!(
            command.load(Path::new("/other")).unwrap().entries().len(),
            1
        );
    }

    #[test]
    fn invalid_names_and_storage_failures_are_errors() {
        let command = ManageBookmarks::new(Arc::new(MemoryStore::default()));
        assert!(matches!(
            command.set(root(), " ", "aaa"),
            Err(ApplicationError::InvalidBookmark(
                BookmarkNameProblem::Empty
            ))
        ));
        let unreadable = ManageBookmarks::new(Arc::new(MemoryStore {
            fail_load: true,
            ..MemoryStore::default()
        }));
        assert!(matches!(
            unreadable.load(root()),
            Err(ApplicationError::BookmarksUnavailable(_))
        ));
        let read_only = ManageBookmarks::new(Arc::new(MemoryStore {
            fail_save: true,
            ..MemoryStore::default()
        }));
        assert!(matches!(
            read_only.set(root(), "Name", "aaa"),
            Err(ApplicationError::BookmarksNotSaved(_))
        ));
    }
}
