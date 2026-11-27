//! Port for switching branches or checking out commits (changes the working
//! tree).

use std::path::Path;

use crate::ports::git_repository::GitError;

/// Switches branches and stashes changes in git repositories.
///
/// Kept apart from the read-only [`GitRepository`](super::git_repository::GitRepository)
/// port because these operations change the working tree.
///
/// Implementations block (they run git processes); never call them on the
/// UI thread.
pub trait BranchCheckout: Send + Sync {
    /// Paths with uncommitted changes (staged, unstaged, or untracked),
    /// relative to `root`.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn changed_paths(&self, root: &Path) -> Result<Vec<String>, GitError>;

    /// Paths whose content differs between `HEAD` and `target_ref` (a full
    /// ref such as `refs/heads/main`). Without a `HEAD` commit, every path
    /// in `target_ref`.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn paths_differing_from_head(
        &self,
        root: &Path,
        target_ref: &str,
    ) -> Result<Vec<String>, GitError>;

    /// Checks out the existing local branch `name`.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git refuses (e.g. changes would be
    /// overwritten) or fails.
    fn switch_to(&self, root: &Path, name: &str) -> Result<(), GitError>;

    /// Creates local branch `local` tracking remote-tracking branch `remote`
    /// (e.g. `origin/feature`) and checks it out.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git refuses or fails.
    fn create_tracking(&self, root: &Path, remote: &str, local: &str) -> Result<(), GitError>;

    /// Checks out commit `commit` (a full id) directly, detaching `HEAD`.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git refuses (e.g. changes would be
    /// overwritten) or fails.
    fn detach_at(&self, root: &Path, commit: &str) -> Result<(), GitError>;

    /// Stashes all uncommitted changes, including untracked files, with
    /// `message`.
    ///
    /// # Errors
    ///
    /// Returns a [`GitError`] if git fails.
    fn stash_all(&self, root: &Path, message: &str) -> Result<(), GitError>;
}
