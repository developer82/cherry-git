//! Port for preparing commits: reading uncommitted changes file by file,
//! staging, unstaging, and discarding them (whole files or single hunks),
//! and committing.

use std::path::Path;

use cherry_git_domain::{
    ChangeSide, CommitMessage, DiffContext, HunkAction, HunkId, WorkingDiff, WorkingTreeChanges,
};

use crate::ports::git_repository::GitError;

/// Options for [`WorkingCopy::commit`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CommitOptions {
    /// Replace the last commit instead of adding a new one.
    pub amend: bool,
}

/// Changes the index and working tree of a repository, and commits.
///
/// Implementations block (they run git processes); never call them on the
/// UI thread. Paths are relative to the repository root with `/`
/// separators, as reported by [`WorkingCopy::changes`].
pub trait WorkingCopy: Send + Sync {
    /// Every file with uncommitted changes.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails or its output is not understood.
    fn changes(&self, root: &Path) -> Result<WorkingTreeChanges, GitError>;

    /// Diff of the file at `path` on `side`, with its hunks. With
    /// [`DiffContext::FullFile`] the lines are the whole file, each hunk
    /// header still placed before the change it covers, and the hunks are
    /// the same as with [`DiffContext::Changes`].
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn diff(
        &self,
        root: &Path,
        side: ChangeSide,
        path: &str,
        context: DiffContext,
    ) -> Result<WorkingDiff, GitError>;

    /// Stages all changes of `paths`, including deletions and untracked
    /// files.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn stage(&self, root: &Path, paths: &[String]) -> Result<(), GitError>;

    /// Unstages `paths`, keeping their changes in the working tree.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn unstage(&self, root: &Path, paths: &[String]) -> Result<(), GitError>;

    /// Throws away the unstaged changes of `paths`: tracked files get their
    /// staged content back, untracked files are deleted. Ignored files are
    /// never touched.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn discard(&self, root: &Path, paths: &[String]) -> Result<(), GitError>;

    /// Stages, unstages, or discards the single hunk `hunk` of `path`.
    ///
    /// # Errors
    ///
    /// [`GitError::HunkChanged`] if the file no longer has that hunk, or
    /// another [`GitError`] if git fails.
    fn apply_hunk(
        &self,
        root: &Path,
        path: &str,
        action: HunkAction,
        hunk: &HunkId,
    ) -> Result<(), GitError>;

    /// Commits the staged changes with `message`, running the repository's
    /// hooks. Returns the abbreviated id of the new commit.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git or a hook fails (the error carries
    /// git's and the hook's output).
    fn commit(
        &self,
        root: &Path,
        message: &CommitMessage,
        options: CommitOptions,
    ) -> Result<String, GitError>;

    /// Full message of the `HEAD` commit, or `None` before the first
    /// commit.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn head_message(&self, root: &Path) -> Result<Option<String>, GitError>;

    /// Full messages of the last `limit` commits on `HEAD` that are not
    /// merges, newest first; empty before the first commit.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn recent_messages(&self, root: &Path, limit: usize) -> Result<Vec<String>, GitError>;
}
