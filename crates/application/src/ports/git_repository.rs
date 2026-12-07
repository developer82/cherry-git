//! Port for reading git repositories.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cherry_git_domain::{ChangeDetails, ChangeTarget, DiffContext, DiffLine, RepositorySnapshot};
use thiserror::Error;

/// Failures reading a repository through git.
#[derive(Debug, Error)]
pub enum GitError {
    /// The git executable is not installed or could not be found.
    #[error("git is not installed or not on the PATH")]
    GitNotFound,
    /// The directory does not exist (e.g. it was moved, deleted, or is on a
    /// disconnected drive).
    #[error("directory {} does not exist", .0.display())]
    MissingDirectory(PathBuf),
    /// The directory exists but is not inside a git working tree.
    #[error("{} is not a git repository", .0.display())]
    NotARepository(PathBuf),
    /// git ran but reported an error.
    #[error("git {command} failed: {message}")]
    CommandFailed {
        /// The git subcommand, e.g. `log`.
        command: String,
        /// What git wrote to its error output (trimmed).
        message: String,
    },
    /// git's output could not be understood.
    #[error("unexpected output from git {command}: {detail}")]
    UnexpectedOutput {
        /// The git subcommand, e.g. `status`.
        command: String,
        /// What was wrong with the output.
        detail: String,
    },
    /// git could not be started or its output could not be read.
    #[error("could not run git")]
    Io(#[source] std::io::Error),
    /// The operation was cancelled and git was stopped.
    #[error("git was cancelled")]
    Cancelled,
    /// The remote refused the credentials, or none were available.
    #[error("authentication failed: {message}")]
    AuthenticationFailed {
        /// What git wrote to its error output (trimmed).
        message: String,
    },
    /// The remote rejected a push because it has commits the local branch
    /// lacks.
    #[error("push rejected: {message}")]
    Rejected {
        /// What git wrote to its error output (trimmed).
        message: String,
    },
    /// The local and upstream branches diverged, so a fast-forward is
    /// impossible.
    #[error("branches have diverged")]
    Diverged,
    /// A hunk to stage, unstage, or discard is no longer in the file's diff
    /// (the file changed since the diff was read).
    #[error("the file changed; its diff is out of date")]
    HunkChanged,
}

/// Read access to git repositories.
///
/// Implementations block (they run git processes); never call them on the
/// UI thread. They must be `Send + Sync` so a worker thread can own them.
pub trait GitRepository: Send + Sync {
    /// Top-level directory of the working tree containing `path`.
    ///
    /// # Errors
    ///
    /// [`GitError::MissingDirectory`] if `path` is not an existing directory,
    /// [`GitError::NotARepository`] if it is not inside a working tree, or
    /// another [`GitError`] if git fails.
    fn resolve_root(&self, path: &Path) -> Result<PathBuf, GitError>;

    /// Reads the repository at `root`, including at most `max_commits`
    /// history commits.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails or its output is not understood.
    fn snapshot(&self, root: &Path, max_commits: usize) -> Result<RepositorySnapshot, GitError>;

    /// Name of the branch checked out in the repository at `root`, or `None`
    /// when `HEAD` is detached.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if the repository cannot be read.
    fn current_branch(&self, root: &Path) -> Result<Option<String>, GitError>;

    /// When the commit checked out in the repository at `root` was made, or
    /// `None` when the repository has no commits yet.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if the repository cannot be read.
    fn last_commit_time(&self, root: &Path) -> Result<Option<SystemTime>, GitError>;

    /// Summary and changed files of `target`.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails or its output is not understood.
    fn change_details(&self, root: &Path, target: &ChangeTarget)
    -> Result<ChangeDetails, GitError>;

    /// Full message (subject and body) of the commit `id`.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn commit_message(&self, root: &Path, id: &str) -> Result<String, GitError>;

    /// Unified diff of the file at `path` (as reported in
    /// [`ChangeDetails::files`]) within `target`: only the changed parts,
    /// or the whole file with [`DiffContext::FullFile`].
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn file_diff(
        &self,
        root: &Path,
        target: &ChangeTarget,
        path: &str,
        context: DiffContext,
    ) -> Result<Vec<DiffLine>, GitError>;

    /// Contents of the file at `path` (relative to `root`) in the `HEAD`
    /// commit, or `None` when `HEAD` has no such file (it is new, or there
    /// are no commits yet).
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn file_at_head(&self, root: &Path, path: &str) -> Result<Option<Vec<u8>>, GitError>;
}
