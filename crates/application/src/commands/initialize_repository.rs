//! Command creating a new repository in a folder and opening it.

use std::path::Path;
use std::sync::Arc;

use crate::commands::open_repository::{OpenRepository, OpenedRepository};
use crate::errors::ApplicationError;
use crate::ports::repository_initializer::RepositoryInitializer;

/// Initializes a repository in a folder the user chose, then opens it (so
/// it is also recorded as recently used).
///
/// Blocks on git and file I/O; run it off the UI thread.
#[derive(Clone)]
pub struct InitializeRepository {
    initializer: Arc<dyn RepositoryInitializer>,
    open: OpenRepository,
}

impl InitializeRepository {
    /// Creates the command with an injected initializer and the command
    /// that opens the new repository.
    #[must_use]
    pub fn new(initializer: Arc<dyn RepositoryInitializer>, open: OpenRepository) -> Self {
        Self { initializer, open }
    }

    /// Initializes a repository in `folder` and opens it.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if the folder is missing, git
    /// cannot create the repository, or the new repository cannot be read.
    pub fn execute(&self, folder: &Path) -> Result<OpenedRepository, ApplicationError> {
        self.initializer.initialize_repository(folder)?;
        tracing::info!("initialized a new repository");
        self.open.execute(folder)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;

    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::test_support::{FakeGit, FakeRecentStore};

    #[derive(Default)]
    struct RecordingInitializer {
        calls: Mutex<Vec<PathBuf>>,
        fails: bool,
    }

    impl RepositoryInitializer for RecordingInitializer {
        fn initialize_repository(&self, folder: &Path) -> Result<(), GitError> {
            self.calls.lock().unwrap().push(folder.to_owned());
            if self.fails {
                Err(GitError::MissingDirectory(folder.to_owned()))
            } else {
                Ok(())
            }
        }
    }

    fn command(
        initializer: &Arc<RecordingInitializer>,
        git: FakeGit,
        store: &Arc<FakeRecentStore>,
    ) -> InitializeRepository {
        let open = OpenRepository::new(Arc::new(git), Arc::clone(store) as _);
        InitializeRepository::new(Arc::clone(initializer) as _, open)
    }

    #[test]
    fn initializes_the_folder_then_opens_and_records_it() {
        let initializer = Arc::new(RecordingInitializer::default());
        let store = Arc::new(FakeRecentStore::with(&[]));
        let opened = command(&initializer, FakeGit::with_repository("new"), &store)
            .execute(Path::new("new"))
            .unwrap();
        assert_eq!(*initializer.calls.lock().unwrap(), [PathBuf::from("new")]);
        assert_eq!(opened.snapshot.root, Path::new("new"));
        assert_eq!(opened.recent.most_recent(), Some(Path::new("new")));
    }

    #[test]
    fn a_failed_initialization_opens_nothing() {
        let initializer = Arc::new(RecordingInitializer {
            fails: true,
            ..RecordingInitializer::default()
        });
        let store = Arc::new(FakeRecentStore::with(&[]));
        let result = command(&initializer, FakeGit::with_repository("new"), &store)
            .execute(Path::new("new"));
        assert!(matches!(
            result,
            Err(ApplicationError::Repository(GitError::MissingDirectory(_)))
        ));
        assert_eq!(store.saved().unwrap().most_recent(), None);
    }
}
