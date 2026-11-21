//! Queries about the recently used repositories.

use std::sync::Arc;

use cherry_git_domain::RecentRepositories;

use crate::errors::ApplicationError;
use crate::ports::git_repository::GitRepository;
use crate::ports::recent_repositories_store::RecentRepositoriesStore;

/// Loads the saved [`RecentRepositories`].
#[derive(Clone)]
pub struct LoadRecentRepositories {
    store: Arc<dyn RecentRepositoriesStore>,
}

impl LoadRecentRepositories {
    /// Creates the query with an injected store.
    #[must_use]
    pub fn new(store: Arc<dyn RecentRepositoriesStore>) -> Self {
        Self { store }
    }

    /// Executes the query.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::RecentRepositoriesUnavailable`] if a saved list
    /// exists but cannot be read.
    pub fn execute(&self) -> Result<RecentRepositories, ApplicationError> {
        self.store
            .load()
            .map_err(ApplicationError::RecentRepositoriesUnavailable)
    }
}

/// Reads the checked-out branch of each recent repository.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct LoadRecentBranches {
    git: Arc<dyn GitRepository>,
}

impl LoadRecentBranches {
    /// Creates the query with injected git access.
    #[must_use]
    pub fn new(git: Arc<dyn GitRepository>) -> Self {
        Self { git }
    }

    /// The branch of each repository in `recent`, in the same order. `None`
    /// when `HEAD` is detached or the repository cannot be read (e.g. it was
    /// deleted); such failures are not errors here.
    #[must_use]
    pub fn execute(&self, recent: &RecentRepositories) -> Vec<Option<String>> {
        recent
            .iter()
            .map(|root| {
                self.git.current_branch(root).unwrap_or_else(|error| {
                    tracing::debug!(
                        error = &error as &dyn std::error::Error,
                        "no branch for recent repository"
                    );
                    None
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::test_support::{FakeGit, FakeRecentStore};

    #[test]
    fn loads_saved_list() {
        let store = Arc::new(FakeRecentStore::with(&["a", "b"]));
        let recent = LoadRecentRepositories::new(store).execute().unwrap();
        assert_eq!(
            recent,
            RecentRepositories::from_paths(["a".into(), "b".into()])
        );
    }

    #[test]
    fn maps_load_failure() {
        let store = Arc::new(FakeRecentStore {
            fail_load: true,
            ..FakeRecentStore::default()
        });
        let error = LoadRecentRepositories::new(store).execute().unwrap_err();
        assert!(matches!(
            error,
            ApplicationError::RecentRepositoriesUnavailable(_)
        ));
    }

    #[test]
    fn branches_follow_list_order_and_unreadable_repositories_have_none() {
        let mut git = FakeGit::with_repository("repo");
        git.branches.insert(PathBuf::from("detached"), None);
        let recent = RecentRepositories::from_paths(
            ["gone", "repo", "detached"].into_iter().map(PathBuf::from),
        );
        assert_eq!(
            LoadRecentBranches::new(Arc::new(git)).execute(&recent),
            [None, Some("main".to_owned()), None]
        );
    }
}
