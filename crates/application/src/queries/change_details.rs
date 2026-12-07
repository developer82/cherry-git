//! Queries describing a commit or the uncommitted changes.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{ChangeDetails, ChangeTarget, DiffContext, DiffLine};

use crate::errors::ApplicationError;
use crate::ports::git_repository::GitRepository;

/// Reads the summary and changed files of a commit or of the working tree.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct LoadChangeDetails {
    git: Arc<dyn GitRepository>,
}

impl LoadChangeDetails {
    /// Creates the query with injected git access.
    #[must_use]
    pub fn new(git: Arc<dyn GitRepository>) -> Self {
        Self { git }
    }

    /// Executes the query for `target` in the repository at `root`.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn execute(
        &self,
        root: &Path,
        target: &ChangeTarget,
    ) -> Result<ChangeDetails, ApplicationError> {
        Ok(self.git.change_details(root, target)?)
    }
}

/// Reads the diff of one changed file.
///
/// Blocks on git; run it off the UI thread.
#[derive(Clone)]
pub struct LoadFileDiff {
    git: Arc<dyn GitRepository>,
}

impl LoadFileDiff {
    /// Creates the query with injected git access.
    #[must_use]
    pub fn new(git: Arc<dyn GitRepository>) -> Self {
        Self { git }
    }

    /// Executes the query for the file at `path` within `target`, showing
    /// `context`.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if git fails.
    pub fn execute(
        &self,
        root: &Path,
        target: &ChangeTarget,
        path: &str,
        context: DiffContext,
    ) -> Result<Vec<DiffLine>, ApplicationError> {
        Ok(self.git.file_diff(root, target, path, context)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::test_support::FakeGit;

    fn missing_git() -> Arc<FakeGit> {
        Arc::new(FakeGit {
            missing: true,
            ..FakeGit::default()
        })
    }

    #[test]
    fn details_describe_the_requested_target() {
        let target = ChangeTarget::Commit("abc".into());
        let details = LoadChangeDetails::new(Arc::new(FakeGit::default()))
            .execute(Path::new("repo"), &target)
            .unwrap();
        assert_eq!(details.target, target);
    }

    #[test]
    fn details_failures_carry_the_git_error() {
        let error = LoadChangeDetails::new(missing_git())
            .execute(Path::new("repo"), &ChangeTarget::WorkingTree)
            .unwrap_err();
        assert!(matches!(error.git_error(), Some(GitError::GitNotFound)));
    }

    #[test]
    fn diff_is_read_for_the_requested_file() {
        let diff = LoadFileDiff::new(Arc::new(FakeGit::default()))
            .execute(
                Path::new("repo"),
                &ChangeTarget::WorkingTree,
                "src/a.rs",
                DiffContext::FullFile,
            )
            .unwrap();
        assert_eq!(diff[0].text, "src/a.rs");
    }

    #[test]
    fn diff_failures_carry_the_git_error() {
        let error = LoadFileDiff::new(missing_git())
            .execute(
                Path::new("repo"),
                &ChangeTarget::WorkingTree,
                "a",
                DiffContext::Changes,
            )
            .unwrap_err();
        assert!(matches!(error.git_error(), Some(GitError::GitNotFound)));
    }
}
