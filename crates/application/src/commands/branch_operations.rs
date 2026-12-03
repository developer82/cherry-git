//! Commands creating, deleting, and combining branches: create branch,
//! delete branch (locally and on its remote), merge, and rebase.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{BranchName, MergeMode};

use crate::errors::ApplicationError;
use crate::ports::cancellation::CancellationToken;
use crate::ports::remote_sync::RemoteSync;
use crate::ports::repository_operations::{
    BranchDeletion, IntegrationResult, RepositoryOperations,
};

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

/// Deletes a local branch.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct DeleteBranch {
    operations: Arc<dyn RepositoryOperations>,
}

impl DeleteBranch {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Deletes `name`; without `force`, a branch with unmerged commits is
    /// kept and [`BranchDeletion::NotFullyMerged`] returned.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses or fails.
    pub fn execute(
        &self,
        root: &Path,
        name: &BranchName,
        force: bool,
    ) -> Result<BranchDeletion, ApplicationError> {
        let result = self.operations.delete_branch(root, name, force)?;
        tracing::info!(force, ?result, "deleted branch");
        Ok(result)
    }
}

/// A branch on a remote, e.g. the upstream of a local branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranchRef {
    /// Remote name, e.g. `origin`.
    pub remote: String,
    /// Branch name on the remote, without `refs/heads/`.
    pub branch: String,
}

impl RemoteBranchRef {
    /// The short name shown to the user, e.g. `origin/feature`.
    #[must_use]
    pub fn display_name(&self) -> String {
        format!("{}/{}", self.remote, self.branch)
    }

    /// Splits remote-tracking branch `name` (e.g. `origin/feature/x`) into
    /// its remote and branch, given the configured `remotes`. Remote names
    /// may contain `/`, so the longest matching remote wins. `None` when no
    /// remote matches or the branch part is empty.
    #[must_use]
    pub fn from_tracking_name(name: &str, remotes: &[String]) -> Option<Self> {
        remotes
            .iter()
            .filter_map(|remote| {
                let branch = name.strip_prefix(remote.as_str())?.strip_prefix('/')?;
                (!remote.is_empty() && !branch.is_empty()).then(|| Self {
                    remote: remote.clone(),
                    branch: branch.to_owned(),
                })
            })
            .max_by_key(|candidate| candidate.remote.len())
    }
}

/// Deletes a branch on a remote.
///
/// Blocks on git and the network; run it off the UI thread.
#[derive(Clone)]
pub struct DeleteRemoteBranch {
    remote: Arc<dyn RemoteSync>,
}

impl DeleteRemoteBranch {
    /// Creates the command with injected remote access.
    #[must_use]
    pub fn new(remote: Arc<dyn RemoteSync>) -> Self {
        Self { remote }
    }

    /// Deletes `target` on its remote.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if the remote refuses, git fails,
    /// or `cancel` is cancelled.
    pub fn execute(
        &self,
        root: &Path,
        target: &RemoteBranchRef,
        cancel: &CancellationToken,
    ) -> Result<(), ApplicationError> {
        self.remote
            .delete_remote_branch(root, &target.remote, &target.branch, cancel)?;
        tracing::info!("deleted remote branch");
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
    fn delete_branch_passes_force_and_reports_unmerged_branches() {
        let fake = Arc::new(FakeOperations {
            unmerged: true,
            ..FakeOperations::default()
        });
        let name = BranchName::parse("topic").unwrap();
        let command = DeleteBranch::new(fake.clone());
        assert_eq!(
            command.execute(root(), &name, false).unwrap(),
            BranchDeletion::NotFullyMerged
        );
        assert_eq!(
            command.execute(root(), &name, true).unwrap(),
            BranchDeletion::Deleted
        );
        assert_eq!(
            fake.calls(),
            vec!["delete-branch topic false", "delete-branch topic true"]
        );
        let failing = Arc::new(FakeOperations::failing(
            "delete-branch",
            GitError::GitNotFound,
        ));
        assert!(
            DeleteBranch::new(failing)
                .execute(root(), &name, false)
                .is_err()
        );
    }

    #[test]
    fn tracking_names_split_at_the_longest_matching_remote() {
        let remotes = vec![
            "origin".to_owned(),
            "team/fork".to_owned(),
            "team".to_owned(),
        ];
        let split = |name: &str| {
            RemoteBranchRef::from_tracking_name(name, &remotes)
                .map(|target| (target.remote, target.branch))
        };
        assert_eq!(
            split("origin/feature/x"),
            Some(("origin".into(), "feature/x".into()))
        );
        assert_eq!(
            split("team/fork/main"),
            Some(("team/fork".into(), "main".into()))
        );
        assert_eq!(split("team/main"), Some(("team".into(), "main".into())));
        assert_eq!(split("upstream/main"), None, "unknown remote");
        assert_eq!(split("origin/"), None, "no branch");
        assert_eq!(split("originx/main"), None, "prefix of a longer word");
        assert_eq!(
            RemoteBranchRef::from_tracking_name("/main", &[String::new()]),
            None
        );
    }

    #[test]
    fn delete_remote_branch_deletes_on_the_named_remote() {
        let fake = Arc::new(FakeOperations::default());
        let target = RemoteBranchRef {
            remote: "origin".into(),
            branch: "feature/x".into(),
        };
        assert_eq!(target.display_name(), "origin/feature/x");
        DeleteRemoteBranch::new(fake.clone())
            .execute(root(), &target, &CancellationToken::new())
            .unwrap();
        assert_eq!(fake.calls(), vec!["delete-remote origin feature/x"]);
        let failing = Arc::new(FakeOperations::failing(
            "delete-remote",
            GitError::Cancelled,
        ));
        assert!(matches!(
            DeleteRemoteBranch::new(failing).execute(root(), &target, &CancellationToken::new()),
            Err(ApplicationError::Repository(GitError::Cancelled))
        ));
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
