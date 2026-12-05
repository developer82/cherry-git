//! Command opening a repository and recording it as recently used.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cherry_git_domain::{RecentRepositories, RepositorySnapshot};

use crate::errors::ApplicationError;
use crate::ports::git_repository::GitRepository;
use crate::ports::recent_repositories_store::RecentRepositoriesStore;

/// Maximum number of history commits read when a repository is opened.
pub const DEFAULT_HISTORY_LIMIT: usize = 2000;

/// A repository that was opened successfully.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedRepository {
    /// The repository's current state.
    pub snapshot: RepositorySnapshot,
    /// The recent repositories, with this one recorded as opened last.
    pub recent: RecentRepositories,
}

/// Opens the repository containing a folder: reads it through git and moves
/// it to the front of the recent repositories.
///
/// Blocks on git and file I/O; run it off the UI thread.
#[derive(Clone)]
pub struct OpenRepository {
    git: Arc<dyn GitRepository>,
    recent: Arc<dyn RecentRepositoriesStore>,
    history_limit: usize,
}

impl OpenRepository {
    /// Creates the command with injected git access and recent-repositories
    /// store, reading up to [`DEFAULT_HISTORY_LIMIT`] commits.
    #[must_use]
    pub fn new(git: Arc<dyn GitRepository>, recent: Arc<dyn RecentRepositoriesStore>) -> Self {
        Self {
            git,
            recent,
            history_limit: DEFAULT_HISTORY_LIMIT,
        }
    }

    /// Reads at most `limit` history commits.
    #[must_use]
    pub fn with_history_limit(mut self, limit: usize) -> Self {
        self.history_limit = limit;
        self
    }

    /// Opens the repository containing `path` (any folder inside its
    /// working tree).
    ///
    /// Failing to read or save the recent list does not fail the command:
    /// the problem is logged and the returned list still has the repository
    /// first.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if the folder is missing, is not in
    /// a git repository, or git fails.
    pub fn execute(&self, path: &Path) -> Result<OpenedRepository, ApplicationError> {
        let root = self.git.resolve_root(path)?;
        let snapshot = self.git.snapshot(&root, self.history_limit)?;
        let recent = self.remember(root);
        Ok(OpenedRepository { snapshot, recent })
    }

    /// Moves `root` to the front of the saved recent list. When the saved
    /// list cannot be read it is left untouched (not overwritten).
    fn remember(&self, root: PathBuf) -> RecentRepositories {
        match self.recent.load() {
            Ok(mut recent) => {
                recent.record_opened(root);
                if let Err(error) = self.recent.save(&recent) {
                    tracing::warn!(
                        error = &*error as &dyn std::error::Error,
                        "could not save recent repositories"
                    );
                }
                recent
            }
            Err(error) => {
                tracing::warn!(
                    error = &*error as &dyn std::error::Error,
                    "could not load recent repositories; not updating them"
                );
                RecentRepositories::from_paths([root])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::test_support::{FakeGit, FakeRecentStore};

    fn command(git: FakeGit, store: &Arc<FakeRecentStore>) -> OpenRepository {
        OpenRepository::new(Arc::new(git), Arc::clone(store) as _)
    }

    #[test]
    fn opens_repository_root_from_a_subfolder_and_records_it_first() {
        let store = Arc::new(FakeRecentStore::with(&["other", "repo"]));
        let opened = command(FakeGit::with_repository("repo"), &store)
            .execute(&Path::new("repo").join("sub"))
            .unwrap();
        assert_eq!(opened.snapshot.root, Path::new("repo"));
        let expected = RecentRepositories::from_entries(
            [],
            ["repo".into(), "other".into()],
            Some("repo".into()),
        );
        assert_eq!(opened.recent, expected);
        assert_eq!(store.saved(), Some(expected));
    }

    #[test]
    fn reads_history_up_to_the_configured_limit() {
        let git = Arc::new(FakeGit::with_repository("repo"));
        let store = Arc::new(FakeRecentStore::default());
        OpenRepository::new(Arc::clone(&git) as _, store)
            .with_history_limit(5)
            .execute(Path::new("repo"))
            .unwrap();
        OpenRepository::new(Arc::clone(&git) as _, Arc::new(FakeRecentStore::default()))
            .execute(Path::new("repo"))
            .unwrap();
        assert_eq!(
            *git.snapshot_limits.lock().unwrap(),
            [5, DEFAULT_HISTORY_LIMIT]
        );
    }

    #[test]
    fn folder_outside_a_repository_is_reported_and_not_recorded() {
        let store = Arc::new(FakeRecentStore::default());
        let error = command(FakeGit::with_repository("repo"), &store)
            .execute(Path::new("elsewhere"))
            .unwrap_err();
        assert!(matches!(
            error.git_error(),
            Some(GitError::NotARepository(path)) if path == Path::new("elsewhere")
        ));
        assert_eq!(store.saved(), None);
    }

    #[test]
    fn missing_git_is_reported() {
        let git = FakeGit {
            missing: true,
            ..FakeGit::default()
        };
        let error = command(git, &Arc::new(FakeRecentStore::default()))
            .execute(Path::new("repo"))
            .unwrap_err();
        assert!(matches!(error.git_error(), Some(GitError::GitNotFound)));
    }

    #[test]
    fn failed_save_still_opens_the_repository() {
        let store = Arc::new(FakeRecentStore {
            fail_save: true,
            ..FakeRecentStore::default()
        });
        let opened = command(FakeGit::with_repository("repo"), &store)
            .execute(Path::new("repo"))
            .unwrap();
        assert_eq!(opened.recent.most_recent(), Some(Path::new("repo")));
    }

    #[test]
    fn unreadable_list_is_not_overwritten() {
        let store = Arc::new(FakeRecentStore {
            fail_load: true,
            ..FakeRecentStore::with(&["kept"])
        });
        let opened = command(FakeGit::with_repository("repo"), &store)
            .execute(Path::new("repo"))
            .unwrap();
        assert_eq!(
            opened.recent,
            RecentRepositories::from_paths(["repo".into()])
        );
        assert_eq!(
            store.saved(),
            Some(RecentRepositories::from_paths(["kept".into()]))
        );
    }
}
