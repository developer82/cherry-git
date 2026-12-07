//! Queries reading uncommitted changes file by file, their diffs, and the
//! message of the commit an amend would replace, and recent commit messages.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{ChangeSide, DiffContext, WorkingDiff, WorkingTreeChanges};

use crate::errors::ApplicationError;
use crate::ports::working_copy::WorkingCopy;

/// Reads the uncommitted changes, the diff of one side of a file, and the
/// last commit's message.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct LoadWorkingCopy {
    working_copy: Arc<dyn WorkingCopy>,
}

impl LoadWorkingCopy {
    /// Creates the query with injected working-copy access.
    #[must_use]
    pub fn new(working_copy: Arc<dyn WorkingCopy>) -> Self {
        Self { working_copy }
    }

    /// Every file with uncommitted changes.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn changes(&self, root: &Path) -> Result<WorkingTreeChanges, ApplicationError> {
        Ok(self.working_copy.changes(root)?)
    }

    /// Diff of `path` on `side`, showing `context`.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn diff(
        &self,
        root: &Path,
        side: ChangeSide,
        path: &str,
        context: DiffContext,
    ) -> Result<WorkingDiff, ApplicationError> {
        Ok(self.working_copy.diff(root, side, path, context)?)
    }

    /// Message of the `HEAD` commit, or `None` before the first commit.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn head_message(&self, root: &Path) -> Result<Option<String>, ApplicationError> {
        Ok(self.working_copy.head_message(root)?)
    }

    /// Full messages of the last `limit` non-merge commits on `HEAD`,
    /// newest first (empty before the first commit).
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn recent_messages(
        &self,
        root: &Path,
        limit: usize,
    ) -> Result<Vec<String>, ApplicationError> {
        Ok(self.working_copy.recent_messages(root, limit)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::test_support::FakeWorkingCopy;
    use cherry_git_domain::WorkingTreeEntry;

    #[test]
    fn reads_changes_diffs_and_head_message() {
        let fake = Arc::new(FakeWorkingCopy::with_changes(vec![
            WorkingTreeEntry::untracked("a"),
        ]));
        fake.set_head_message(Some("Last"));
        let query = LoadWorkingCopy::new(fake);
        let root = Path::new("/repo");
        assert_eq!(query.changes(root).expect("read").entries.len(), 1);
        assert_eq!(
            query
                .diff(root, ChangeSide::Unstaged, "a", DiffContext::Changes)
                .expect("read"),
            WorkingDiff::default()
        );
        assert_eq!(
            query.head_message(root).expect("read").as_deref(),
            Some("Last")
        );
    }

    #[test]
    fn reads_recent_messages_up_to_the_limit() {
        let fake = Arc::new(FakeWorkingCopy::default());
        fake.set_recent_messages(&["Newest", "Middle\n\nBody", "Oldest"]);
        let query = LoadWorkingCopy::new(Arc::clone(&fake) as Arc<dyn WorkingCopy>);
        let root = Path::new("/repo");
        assert_eq!(
            query.recent_messages(root, 2).expect("read"),
            vec!["Newest".to_owned(), "Middle\n\nBody".to_owned()]
        );
        fake.fail_next(GitError::GitNotFound);
        let error = query.recent_messages(root, 2).expect_err("failed");
        assert!(matches!(error.git_error(), Some(GitError::GitNotFound)));
    }

    #[test]
    fn failures_are_repository_errors() {
        let fake = Arc::new(FakeWorkingCopy::default());
        fake.fail_next(GitError::GitNotFound);
        let error = LoadWorkingCopy::new(fake)
            .diff(
                Path::new("/repo"),
                ChangeSide::Staged,
                "a",
                DiffContext::FullFile,
            )
            .expect_err("failed");
        assert!(matches!(error.git_error(), Some(GitError::GitNotFound)));
    }
}
