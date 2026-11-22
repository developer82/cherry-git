//! Port for reading and resolving conflicted files.

use std::path::Path;

use cherry_git_domain::{ConflictSide, ConflictedFile};

use crate::ports::git_repository::GitError;

/// Reads conflicted files and marks them resolved.
///
/// Implementations block (they run git and read files); never call them
/// on the UI thread.
pub trait ConflictResolution: Send + Sync {
    /// Files with unresolved conflicts, sorted by path.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git fails.
    fn conflicted_files(&self, root: &Path) -> Result<Vec<ConflictedFile>, GitError>;

    /// The working-tree text of `path`, with conflict markers.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if the file cannot be read as text.
    fn read_conflict(&self, root: &Path, path: &str) -> Result<String, GitError>;

    /// Writes `text` to `path` and marks it resolved.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if the file cannot be written or git fails.
    fn resolve_with_text(&self, root: &Path, path: &str, text: &str) -> Result<(), GitError>;

    /// Resolves `path` by keeping one side, or deleting the file.
    ///
    /// # Errors
    ///
    /// A [`GitError`] if git fails.
    fn resolve_with_side(
        &self,
        root: &Path,
        path: &str,
        side: ConflictSide,
    ) -> Result<(), GitError>;
}
