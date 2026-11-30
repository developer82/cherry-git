//! Command copying a remote repository into a new local folder.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cherry_git_domain::{CloneDirectoryName, RemoteUrl};

use crate::errors::ApplicationError;
use crate::ports::cancellation::CancellationToken;
use crate::ports::repository_cloner::RepositoryCloner;

/// Clones a repository into a new folder.
///
/// Blocks on git and the network; run it off the UI thread. The cloned
/// repository is not opened: open the returned folder with
/// [`crate::OpenRepository`].
#[derive(Clone)]
pub struct CloneRepository {
    cloner: Arc<dyn RepositoryCloner>,
}

impl CloneRepository {
    /// Creates the command with an injected cloner.
    #[must_use]
    pub fn new(cloner: Arc<dyn RepositoryCloner>) -> Self {
        Self { cloner }
    }

    /// Clones `url` into folder `name` inside `parent` and returns the new
    /// folder. The URL is not logged: it may embed credentials.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails, cannot authenticate,
    /// or is cancelled.
    pub fn execute(
        &self,
        url: &RemoteUrl,
        parent: &Path,
        name: &CloneDirectoryName,
        cancel: &CancellationToken,
    ) -> Result<PathBuf, ApplicationError> {
        let destination = parent.join(name.as_str());
        self.cloner.clone_repository(url, &destination, cancel)?;
        tracing::info!(folder = name.as_str(), "cloned repository");
        Ok(destination)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::ports::git_repository::GitError;

    #[derive(Default)]
    struct RecordingCloner {
        calls: Mutex<Vec<(String, PathBuf)>>,
        failure: Option<fn() -> GitError>,
    }

    impl RepositoryCloner for RecordingCloner {
        fn clone_repository(
            &self,
            url: &RemoteUrl,
            destination: &Path,
            _: &CancellationToken,
        ) -> Result<(), GitError> {
            self.calls
                .lock()
                .unwrap()
                .push((url.as_str().to_owned(), destination.to_owned()));
            self.failure.map_or(Ok(()), |failure| Err(failure()))
        }
    }

    fn url() -> RemoteUrl {
        RemoteUrl::parse("https://example.com/team/app.git").unwrap()
    }

    #[test]
    fn clones_into_the_named_folder_inside_the_parent() {
        let cloner = Arc::new(RecordingCloner::default());
        let name = CloneDirectoryName::parse("app").unwrap();
        let parent = Path::new("projects");
        let destination = CloneRepository::new(Arc::clone(&cloner) as _)
            .execute(&url(), parent, &name, &CancellationToken::new())
            .unwrap();
        assert_eq!(destination, parent.join("app"));
        assert_eq!(
            *cloner.calls.lock().unwrap(),
            [(url().as_str().to_owned(), parent.join("app"))]
        );
    }

    #[test]
    fn git_failures_are_reported() {
        let cloner = Arc::new(RecordingCloner {
            failure: Some(|| GitError::Cancelled),
            ..RecordingCloner::default()
        });
        let name = CloneDirectoryName::parse("app").unwrap();
        let error = CloneRepository::new(cloner)
            .execute(&url(), Path::new("p"), &name, &CancellationToken::new())
            .unwrap_err();
        assert!(matches!(error.git_error(), Some(GitError::Cancelled)));
    }
}
