//! Commands resolving conflicts and finishing or abandoning the operation
//! that caused them.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{ConflictSide, ConflictedFile, InProgressOperation};

use crate::errors::ApplicationError;
use crate::ports::conflict_resolution::ConflictResolution;
use crate::ports::repository_operations::{IntegrationResult, RepositoryOperations};

/// How a conflicted file is resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    /// Replace the file with this text.
    Text(String),
    /// Keep one side, or delete the file.
    Side(ConflictSide),
}

/// Resolves one conflicted file.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct ResolveConflict {
    conflicts: Arc<dyn ConflictResolution>,
}

impl ResolveConflict {
    /// Creates the command with injected conflict access.
    #[must_use]
    pub fn new(conflicts: Arc<dyn ConflictResolution>) -> Self {
        Self { conflicts }
    }

    /// Resolves `path` with `resolution` and returns the files still
    /// conflicted.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if writing or git fails.
    pub fn execute(
        &self,
        root: &Path,
        path: &str,
        resolution: &Resolution,
    ) -> Result<Vec<ConflictedFile>, ApplicationError> {
        match resolution {
            Resolution::Text(text) => self.conflicts.resolve_with_text(root, path, text)?,
            Resolution::Side(side) => self.conflicts.resolve_with_side(root, path, *side)?,
        }
        Ok(self.conflicts.conflicted_files(root)?)
    }
}

/// Finishes an operation after its conflicts were resolved.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct FinishConflicts {
    operations: Arc<dyn RepositoryOperations>,
}

impl FinishConflicts {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Continues `operation`. A merge is committed and a rebase applies its
    /// next commit (which may conflict again). A stash apply leaves the
    /// resolved changes unstaged, as a clean pop would, and drops the stash
    /// whose commit id is `drop_stash`, if given (the app popped it, so git
    /// kept it only because of the conflicts).
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git refuses or fails.
    pub fn execute(
        &self,
        root: &Path,
        operation: &InProgressOperation,
        drop_stash: Option<&str>,
    ) -> Result<IntegrationResult, ApplicationError> {
        let result = if *operation == InProgressOperation::StashApply {
            self.operations.unstage_all(root)?;
            if let Some(id) = drop_stash {
                self.operations.stash_drop(root, id)?;
            }
            IntegrationResult::Completed
        } else {
            self.operations.continue_operation(root, operation)?
        };
        tracing::info!(?operation, ?result, "continued after conflicts");
        Ok(result)
    }
}

/// Abandons an unfinished operation.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct AbortOperation {
    operations: Arc<dyn RepositoryOperations>,
}

impl AbortOperation {
    /// Creates the command with injected repository operations.
    #[must_use]
    pub fn new(operations: Arc<dyn RepositoryOperations>) -> Self {
        Self { operations }
    }

    /// Aborts `operation`, restoring the state before it.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn execute(
        &self,
        root: &Path,
        operation: &InProgressOperation,
    ) -> Result<(), ApplicationError> {
        self.operations.abort_operation(root, operation)?;
        tracing::info!(?operation, "aborted");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::test_support::FakeOperations;
    use cherry_git_domain::ConflictKind;

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    #[test]
    fn resolving_returns_the_remaining_conflicts() {
        let fake = Arc::new(FakeOperations {
            conflicted: vec![ConflictedFile {
                path: "b.txt".into(),
                kind: ConflictKind::Content,
            }],
            ..FakeOperations::default()
        });
        let command = ResolveConflict::new(fake.clone());
        let remaining = command
            .execute(root(), "a.txt", &Resolution::Text("x\n".into()))
            .unwrap();
        assert_eq!(remaining.len(), 1);
        command
            .execute(root(), "c.bin", &Resolution::Side(ConflictSide::Theirs))
            .unwrap();
        assert_eq!(
            fake.calls(),
            vec!["resolve a.txt text", "resolve c.bin Theirs"]
        );
        let failing = Arc::new(FakeOperations::failing("resolve", GitError::GitNotFound));
        assert!(
            ResolveConflict::new(failing)
                .execute(root(), "a", &Resolution::Side(ConflictSide::Ours))
                .is_err()
        );
    }

    #[test]
    fn finishing_a_merge_or_rebase_continues_it() {
        let fake = Arc::new(FakeOperations::default());
        *fake.integration.lock().unwrap() = Some(Ok(IntegrationResult::Conflicts));
        let result = FinishConflicts::new(fake.clone())
            .execute(
                root(),
                &InProgressOperation::Rebase { step: 1, total: 2 },
                Some("5ta5h"),
            )
            .unwrap();
        assert_eq!(result, IntegrationResult::Conflicts);
        assert_eq!(fake.calls(), vec!["continue Rebase { step: 1, total: 2 }"]);
    }

    #[test]
    fn finishing_a_stash_apply_unstages_and_optionally_drops() {
        let fake = Arc::new(FakeOperations::default());
        let command = FinishConflicts::new(fake.clone());
        let operation = InProgressOperation::StashApply;
        assert_eq!(
            command.execute(root(), &operation, Some("5ta5h")).unwrap(),
            IntegrationResult::Completed
        );
        command.execute(root(), &operation, None).unwrap();
        assert_eq!(fake.calls(), vec!["unstage", "drop 5ta5h", "unstage"]);
        let failing = Arc::new(FakeOperations::failing("unstage", GitError::GitNotFound));
        assert!(
            FinishConflicts::new(failing)
                .execute(root(), &operation, Some("5ta5h"))
                .is_err()
        );
    }

    #[test]
    fn abort_calls_the_port() {
        let fake = Arc::new(FakeOperations::default());
        AbortOperation::new(fake.clone())
            .execute(root(), &InProgressOperation::Merge)
            .unwrap();
        assert_eq!(fake.calls(), vec!["abort Merge"]);
        let failing = Arc::new(FakeOperations::failing("abort", GitError::GitNotFound));
        assert!(
            AbortOperation::new(failing)
                .execute(root(), &InProgressOperation::Merge)
                .is_err()
        );
    }
}
