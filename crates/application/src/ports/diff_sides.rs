//! Port reading both whole versions of a changed file, for a diff editor
//! that compares them itself.

use std::path::Path;

use cherry_git_domain::{ChangeSide, ChangeTarget};

use crate::ports::git_repository::GitError;

/// The two versions of a changed file as stored; `None` where the file
/// does not exist.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileVersions {
    /// Before the change.
    pub old: Option<Vec<u8>>,
    /// After the change.
    pub new: Option<Vec<u8>>,
}

/// Reads the versions a diff compares.
///
/// Implementations block (they run git); never call them on the UI thread.
/// Renamed files are read at their old path on the old side. Paths are
/// relative to the repository root with `/` separators.
pub trait DiffSides: Send + Sync {
    /// The versions of `path` that `target` compares.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git or reading the working tree fails, or
    /// a version is not a file (a submodule).
    fn changed(
        &self,
        root: &Path,
        target: &ChangeTarget,
        path: &str,
    ) -> Result<FileVersions, GitError>;

    /// The versions of the uncommitted file `path` on `side`: the index and
    /// the working tree, or `HEAD` and the index.
    ///
    /// # Errors
    ///
    /// As [`Self::changed`].
    fn uncommitted(
        &self,
        root: &Path,
        side: ChangeSide,
        path: &str,
    ) -> Result<FileVersions, GitError>;

    /// Both sides of the conflicted file `path`: the current one as `old`,
    /// the incoming one as `new`. A side that deleted the file is `None`.
    ///
    /// # Errors
    ///
    /// As [`Self::changed`].
    fn conflicted(&self, root: &Path, path: &str) -> Result<FileVersions, GitError>;
}
