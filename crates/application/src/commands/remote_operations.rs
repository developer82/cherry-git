//! Commands changing a repository's remotes.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{RemoteName, RemoteUrl};

use crate::errors::ApplicationError;
use crate::ports::repository_operations::RepositoryOperations;

/// Adds a remote to a repository.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct AddRemote {
    operations: Arc<dyn RepositoryOperations>,
}

impl AddRemote {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Adds remote `name` at `url`. The URL is not logged: it may embed
    /// credentials.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses or fails.
    pub fn execute(
        &self,
        root: &Path,
        name: &RemoteName,
        url: &RemoteUrl,
    ) -> Result<(), ApplicationError> {
        self.operations.add_remote(root, name, url)?;
        tracing::info!(remote = name.as_str(), "added remote");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::test_support::FakeOperations;

    #[test]
    fn add_remote_passes_its_arguments_and_reports_failures() {
        let root = Path::new("/repo");
        let name = RemoteName::parse("origin").unwrap();
        let url = RemoteUrl::parse("https://example.com/r.git").unwrap();
        let fake = Arc::new(FakeOperations::default());
        AddRemote::new(fake.clone())
            .execute(root, &name, &url)
            .unwrap();
        assert_eq!(
            fake.calls(),
            vec!["remote origin https://example.com/r.git"]
        );
        let failing = Arc::new(FakeOperations::failing("remote", GitError::GitNotFound));
        assert!(matches!(
            AddRemote::new(failing).execute(root, &name, &url),
            Err(ApplicationError::Repository(_))
        ));
    }
}
