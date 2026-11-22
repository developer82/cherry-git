//! Commands creating branches and combining histories: create branch,
//! merge, and rebase.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{BranchName, MergeMode};

use crate::errors::ApplicationError;
use crate::ports::repository_operations::{IntegrationResult, RepositoryOperations};

/// Creates a local branch.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct CreateBranch {
    operations: Arc<dyn RepositoryOperations>,
}

impl CreateBranch {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Creates `name` at `base` and, with `switch`, checks it out.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses or fails.
    pub fn execute(
        &self,
        root: &Path,
        name: &BranchName,
        base: &str,
        switch: bool,
    ) -> Result<(), ApplicationError> {
        self.operations.create_branch(root, name, base, switch)?;
        tracing::info!(branch = name.as_str(), switch, "created branch");
        Ok(())
    }
}

/// Merges a branch into the checked-out one.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct Merge {
    operations: Arc<dyn RepositoryOperations>,
}

impl Merge {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Merges `branch` with `mode`; with `autostash`, uncommitted changes
    /// are stashed around the merge.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses or fails.
    pub fn execute(
        &self,
        root: &Path,
        branch: &str,
        mode: MergeMode,
        autostash: bool,
    ) -> Result<IntegrationResult, ApplicationError> {
        let result = self.operations.merge(root, branch, mode, autostash)?;
        tracing::info!(?mode, autostash, ?result, "merged");
        Ok(result)
    }
}

/// Rebases the checked-out branch.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct Rebase {
    operations: Arc<dyn RepositoryOperations>,
}

impl Rebase {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Rebases onto `onto`; with `autostash`, uncommitted changes are
    /// stashed around the rebase.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses or fails.
    pub fn execute(
        &self,
        root: &Path,
        onto: &str,
        autostash: bool,
    ) -> Result<IntegrationResult, ApplicationError> {
        let result = self.operations.rebase(root, onto, autostash)?;
        tracing::info!(autostash, ?result, "rebased");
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
    fn create_branch_passes_its_arguments() {
        let fake = Arc::new(FakeOperations::default());
        let name = BranchName::parse("feature/x").unwrap();
        CreateBranch::new(fake.clone())
            .execute(root(), &name, "main", true)
            .unwrap();
        assert_eq!(fake.calls(), vec!["branch feature/x main true"]);
        let failing = Arc::new(FakeOperations::failing("branch", GitError::GitNotFound));
        assert!(
            CreateBranch::new(failing)
                .execute(root(), &name, "main", false)
                .is_err()
        );
    }

    #[test]
    fn merge_passes_mode_and_returns_the_result() {
        let fake = Arc::new(FakeOperations::default());
        *fake.integration.lock().unwrap() = Some(Ok(IntegrationResult::Conflicts));
        let result = Merge::new(fake.clone())
            .execute(root(), "dev", MergeMode::Squash, true)
            .unwrap();
        assert_eq!(result, IntegrationResult::Conflicts);
        assert_eq!(fake.calls(), vec!["merge dev Squash true"]);
        let failing = Arc::new(FakeOperations::failing("merge", GitError::GitNotFound));
        assert!(
            Merge::new(failing)
                .execute(root(), "dev", MergeMode::NoFastForward, false)
                .is_err()
        );
    }

    #[test]
    fn rebase_passes_autostash() {
        let fake = Arc::new(FakeOperations::default());
        let result = Rebase::new(fake.clone())
            .execute(root(), "origin/main", true)
            .unwrap();
        assert_eq!(result, IntegrationResult::Completed);
        assert_eq!(fake.calls(), vec!["rebase origin/main true"]);
        let failing = Arc::new(FakeOperations::failing("rebase", GitError::GitNotFound));
        assert!(Rebase::new(failing).execute(root(), "x", false).is_err());
    }
}
