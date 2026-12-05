//! Command curating the recent repositories: pinning, reordering, and
//! removing them.

use std::path::PathBuf;
use std::sync::Arc;

use cherry_git_domain::RecentRepositories;

use crate::errors::ApplicationError;
use crate::ports::recent_repositories_store::RecentRepositoriesStore;

/// A change to the recent repositories. Repositories are named by path, so a
/// change made from an out-of-date list cannot affect the wrong one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecentChange {
    /// Pin the repository (it goes last among the pinned ones).
    Pin(PathBuf),
    /// Unpin the repository (it becomes the most recently used unpinned one).
    Unpin(PathBuf),
    /// Move the pinned repository at `from` to `to` among the pinned ones.
    MovePinned {
        /// Current position among the pinned repositories.
        from: usize,
        /// New position among the pinned repositories.
        to: usize,
    },
    /// Remove the repository from the list.
    Remove(PathBuf),
    /// Remove every unpinned repository.
    ClearUnpinned,
}

/// Applies a [`RecentChange`] to the saved recent repositories.
///
/// Blocks on file I/O; run it off the UI thread.
#[derive(Clone)]
pub struct ManageRecentRepositories {
    store: Arc<dyn RecentRepositoriesStore>,
}

impl ManageRecentRepositories {
    /// Creates the command with an injected store.
    #[must_use]
    pub fn new(store: Arc<dyn RecentRepositoriesStore>) -> Self {
        Self { store }
    }

    /// Loads the saved list, applies `change`, saves it, and returns it.
    ///
    /// # Errors
    ///
    /// - [`ApplicationError::RecentRepositoriesUnavailable`] if the saved
    ///   list cannot be read (it is then left untouched).
    /// - [`ApplicationError::InvalidData`] if the change names a repository
    ///   (or pinned position) that is not in the list.
    /// - [`ApplicationError::RecentRepositoriesNotSaved`] if saving fails.
    pub fn execute(&self, change: RecentChange) -> Result<RecentRepositories, ApplicationError> {
        let mut recent = self
            .store
            .load()
            .map_err(ApplicationError::RecentRepositoriesUnavailable)?;
        match change {
            RecentChange::Pin(path) => recent.pin(&path)?,
            RecentChange::Unpin(path) => recent.unpin(&path)?,
            RecentChange::MovePinned { from, to } => recent.move_pinned(from, to)?,
            RecentChange::Remove(path) => recent.remove(&path)?,
            RecentChange::ClearUnpinned => recent.clear_unpinned(),
        }
        self.store
            .save(&recent)
            .map_err(ApplicationError::RecentRepositoriesNotSaved)?;
        Ok(recent)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::test_support::FakeRecentStore;

    fn run(
        store: FakeRecentStore,
        change: RecentChange,
    ) -> (
        Arc<FakeRecentStore>,
        Result<RecentRepositories, ApplicationError>,
    ) {
        let store = Arc::new(store);
        let result = ManageRecentRepositories::new(store.clone()).execute(change);
        (store, result)
    }

    fn paths(recent: &RecentRepositories) -> Vec<&Path> {
        recent.iter().collect()
    }

    #[test]
    fn pinning_saves_the_repository_first() {
        let (store, result) = run(
            FakeRecentStore::with(&["a", "b"]),
            RecentChange::Pin("b".into()),
        );
        let recent = result.unwrap();
        assert_eq!(paths(&recent), [Path::new("b"), Path::new("a")]);
        assert!(recent.is_pinned(Path::new("b")));
        assert_eq!(store.saved(), Some(recent));
    }

    #[test]
    fn unpinning_moving_and_removing_are_saved() {
        let store = Arc::new(FakeRecentStore::with(&["a", "b", "c"]));
        let command = ManageRecentRepositories::new(store.clone());
        command.execute(RecentChange::Pin("a".into())).unwrap();
        command.execute(RecentChange::Pin("b".into())).unwrap();
        command
            .execute(RecentChange::MovePinned { from: 1, to: 0 })
            .unwrap();
        assert_eq!(
            paths(&store.saved().unwrap()),
            [Path::new("b"), Path::new("a"), Path::new("c")]
        );
        command.execute(RecentChange::Unpin("b".into())).unwrap();
        command.execute(RecentChange::Remove("c".into())).unwrap();
        let saved = store.saved().unwrap();
        assert_eq!(paths(&saved), [Path::new("a"), Path::new("b")]);
        assert_eq!(saved.pinned_count(), 1);
    }

    #[test]
    fn clearing_keeps_the_pinned_repositories() {
        let store = Arc::new(FakeRecentStore::with(&["a", "b"]));
        let command = ManageRecentRepositories::new(store.clone());
        command.execute(RecentChange::Pin("b".into())).unwrap();
        let recent = command.execute(RecentChange::ClearUnpinned).unwrap();
        assert_eq!(paths(&recent), [Path::new("b")]);
    }

    #[test]
    fn unknown_repository_is_invalid_and_not_saved() {
        let (store, result) = run(
            FakeRecentStore::with(&["a"]),
            RecentChange::Remove("z".into()),
        );
        assert!(matches!(result, Err(ApplicationError::InvalidData(_))));
        assert_eq!(paths(&store.saved().unwrap()), [Path::new("a")]);
    }

    #[test]
    fn unreadable_list_is_left_untouched() {
        let (store, result) = run(
            FakeRecentStore {
                fail_load: true,
                ..FakeRecentStore::default()
            },
            RecentChange::ClearUnpinned,
        );
        assert!(matches!(
            result,
            Err(ApplicationError::RecentRepositoriesUnavailable(_))
        ));
        assert_eq!(store.saved(), None);
    }

    #[test]
    fn failed_save_is_an_error() {
        let (_, result) = run(
            FakeRecentStore {
                fail_save: true,
                ..FakeRecentStore::with(&["a"])
            },
            RecentChange::Pin("a".into()),
        );
        assert!(matches!(
            result,
            Err(ApplicationError::RecentRepositoriesNotSaved(_))
        ));
    }
}
