//! Commands stashing uncommitted changes and restoring them.

use std::path::Path;
use std::sync::Arc;

use crate::errors::ApplicationError;
use crate::ports::repository_operations::{IntegrationResult, RepositoryOperations};

/// Stashes uncommitted changes.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct StashChanges {
    operations: Arc<dyn RepositoryOperations>,
}

impl StashChanges {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Stashes the changes under `message` (blank: git's default message),
    /// with untracked files when `include_untracked` is set.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn execute(
        &self,
        root: &Path,
        message: &str,
        include_untracked: bool,
    ) -> Result<(), ApplicationError> {
        let message = Some(message.trim()).filter(|message| !message.is_empty());
        self.operations
            .stash_push(root, message, include_untracked)?;
        tracing::info!(include_untracked, "stashed changes");
        Ok(())
    }
}

/// Applies and drops the latest stash.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct PopStash {
    operations: Arc<dyn RepositoryOperations>,
}

impl PopStash {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Pops the latest stash. On conflicts the stash is kept until the
    /// conflicts are resolved (see
    /// [`FinishConflicts`](crate::FinishConflicts)).
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses or fails.
    pub fn execute(&self, root: &Path) -> Result<IntegrationResult, ApplicationError> {
        let result = self.operations.stash_pop(root)?;
        tracing::info!(?result, "popped stash");
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::test_support::FakeOperations;

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    #[test]
    fn stash_trims_the_message_and_omits_a_blank_one() {
        let fake = Arc::new(FakeOperations::default());
        let stash = StashChanges::new(fake.clone());
        stash.execute(root(), "  wip  ", true).unwrap();
        stash.execute(root(), "   ", false).unwrap();
        assert_eq!(
            fake.calls(),
            vec!["stash Some(\"wip\") true", "stash None false"]
        );
        let failing = Arc::new(FakeOperations::failing("stash", GitError::GitNotFound));
        assert!(
            StashChanges::new(failing)
                .execute(root(), "", true)
                .is_err()
        );
    }

    #[test]
    fn pop_returns_the_result() {
        let fake = Arc::new(FakeOperations::default());
        *fake.integration.lock().unwrap() = Some(Ok(IntegrationResult::Conflicts));
        assert_eq!(
            PopStash::new(fake.clone()).execute(root()).unwrap(),
            IntegrationResult::Conflicts
        );
        assert_eq!(fake.calls(), vec!["pop"]);
        let failing = Arc::new(FakeOperations::failing("pop", GitError::GitNotFound));
        assert!(PopStash::new(failing).execute(root()).is_err());
    }
}
