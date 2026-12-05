//! Queries about the recently used repositories.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use cherry_git_domain::{AvatarPhoto, RecentRepositories};

use crate::errors::ApplicationError;
use crate::ports::git_repository::GitRepository;
use crate::ports::recent_repositories_store::RecentRepositoriesStore;
use crate::queries::repository_icon::LoadRepositoryIcon;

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

/// What the repository history shows about one recent repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentRepositoryDetails {
    /// The repository's root.
    pub path: PathBuf,
    /// Whether the repository could be read (it may have been moved or
    /// deleted).
    pub available: bool,
    /// The repository's icon, if it has one.
    pub icon: Option<AvatarPhoto>,
    /// When the checked-out commit was made; `None` when unavailable or
    /// the repository has no commits.
    pub last_commit: Option<SystemTime>,
}

/// Reads the icon and last commit time of each recent repository.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct LoadRecentRepositoryDetails {
    git: Arc<dyn GitRepository>,
    icon: LoadRepositoryIcon,
}

impl LoadRecentRepositoryDetails {
    /// Creates the query with injected git access and icon query.
    #[must_use]
    pub fn new(git: Arc<dyn GitRepository>, icon: LoadRepositoryIcon) -> Self {
        Self { git, icon }
    }

    /// The details of each repository in `recent`, in the same order. A
    /// repository that cannot be read is reported unavailable, not as an
    /// error.
    #[must_use]
    pub fn execute(&self, recent: &RecentRepositories) -> Vec<RecentRepositoryDetails> {
        recent.iter().map(|root| self.details(root)).collect()
    }

    fn details(&self, root: &std::path::Path) -> RecentRepositoryDetails {
        let (available, last_commit) = match self.git.last_commit_time(root) {
            Ok(time) => (true, time),
            Err(error) => {
                tracing::debug!(
                    error = &error as &dyn std::error::Error,
                    "recent repository cannot be read"
                );
                (false, None)
            }
        };
        let icon = if available {
            self.icon.execute(root).unwrap_or_else(|error| {
                tracing::debug!(
                    error = &error as &dyn std::error::Error,
                    "recent repository icon cannot be read"
                );
                None
            })
        } else {
            None
        };
        RecentRepositoryDetails {
            path: root.to_owned(),
            available,
            icon,
            last_commit,
        }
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

    #[test]
    fn details_report_icons_and_commit_times_and_unreadable_repositories() {
        use std::time::{Duration, UNIX_EPOCH};

        use cherry_git_domain::REPOSITORY_ICON_FILE_NAME;

        use crate::queries::repository_icon::fakes::{FakeImages, pixel};
        use crate::queries::repository_settings::fakes::FakeFiles;

        let time = UNIX_EPOCH + Duration::from_secs(1_000);
        let mut git = FakeGit::default();
        git.commit_times.insert(PathBuf::from("repo"), Some(time));
        git.commit_times.insert(PathBuf::from("empty"), None);
        let files = FakeFiles::default();
        files
            .binary
            .lock()
            .unwrap()
            .insert(REPOSITORY_ICON_FILE_NAME.to_owned(), b"png".to_vec());
        let icon = LoadRepositoryIcon::new(Arc::new(files), Arc::new(FakeImages::default()));
        let recent = RecentRepositories::from_paths(
            ["repo", "empty", "gone"].into_iter().map(PathBuf::from),
        );
        let details = LoadRecentRepositoryDetails::new(Arc::new(git), icon).execute(&recent);
        assert_eq!(
            details,
            [
                RecentRepositoryDetails {
                    path: "repo".into(),
                    available: true,
                    icon: Some(pixel()),
                    last_commit: Some(time),
                },
                RecentRepositoryDetails {
                    path: "empty".into(),
                    available: true,
                    icon: Some(pixel()),
                    last_commit: None,
                },
                RecentRepositoryDetails {
                    path: "gone".into(),
                    available: false,
                    icon: None,
                    last_commit: None,
                },
            ]
        );
    }

    #[test]
    fn unreadable_icon_is_no_icon() {
        use crate::queries::repository_icon::fakes::FakeImages;
        use crate::queries::repository_settings::fakes::FakeFiles;

        let mut git = FakeGit::default();
        git.commit_times.insert(PathBuf::from("repo"), None);
        let files = FakeFiles {
            fail: true,
            ..FakeFiles::default()
        };
        let icon = LoadRepositoryIcon::new(Arc::new(files), Arc::new(FakeImages::default()));
        let recent = RecentRepositories::from_paths([PathBuf::from("repo")]);
        let details = LoadRecentRepositoryDetails::new(Arc::new(git), icon).execute(&recent);
        assert!(details[0].available);
        assert_eq!(details[0].icon, None);
    }
}
