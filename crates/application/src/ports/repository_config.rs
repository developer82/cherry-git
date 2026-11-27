//! Port for a repository's git configuration: the shared, committed
//! `.gitconfig` and whether this clone applies it.

use std::path::Path;

use crate::ports::git_repository::GitError;

/// One `key = value` entry as `git config --list` prints it: section and
/// variable names lowercase, subsection as written, value unescaped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigEntry {
    /// `section[.subsection].name`.
    pub key: String,
    /// The value (empty for a key without `=`).
    pub value: String,
}

impl ConfigEntry {
    /// An entry from borrowed parts.
    #[must_use]
    pub fn new(key: &str, value: &str) -> Self {
        Self {
            key: key.to_owned(),
            value: value.to_owned(),
        }
    }
}

/// Where an effective configuration value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigScope {
    /// The system-wide file.
    System,
    /// The user's global file.
    Global,
    /// The repository's own `.git/config` (or a file it includes other than
    /// the shared one).
    Local,
    /// The per-worktree file.
    Worktree,
    /// The command line or environment.
    Command,
    /// The shared, committed `.gitconfig`, applied through `include.path`.
    Shared,
}

/// A value git would use, and where it is set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScopedEntry {
    /// `section[.subsection].name` (lowercase section and name).
    pub key: String,
    /// The value.
    pub value: String,
    /// Where it is set.
    pub scope: ConfigScope,
}

/// Reads and writes a repository's shared `.gitconfig` and its
/// `include.path` opt-in.
///
/// Implementations block on git; call them off the UI thread.
pub trait RepositoryConfig: Send + Sync {
    /// Entries of the shared `.gitconfig` at `root` in file order; empty
    /// when the file does not exist.
    ///
    /// # Errors
    ///
    /// git fails or the file cannot be parsed.
    fn shared_entries(&self, root: &Path) -> Result<Vec<ConfigEntry>, GitError>;

    /// Sets (`Some`) or removes (`None`) `key` in the shared `.gitconfig`,
    /// which must exist.
    ///
    /// # Errors
    ///
    /// git fails.
    fn set_shared_value(&self, root: &Path, key: &str, value: Option<&str>)
    -> Result<(), GitError>;

    /// Every value git sees in the repository, in git's reading order (the
    /// last entry for a key wins).
    ///
    /// # Errors
    ///
    /// git fails.
    fn effective_entries(&self, root: &Path) -> Result<Vec<ScopedEntry>, GitError>;

    /// Whether this clone's `.git/config` includes the shared file.
    ///
    /// # Errors
    ///
    /// git fails.
    fn is_shared_included(&self, root: &Path) -> Result<bool, GitError>;

    /// Adds the shared file to this clone's `include.path` (no-op when
    /// already there).
    ///
    /// # Errors
    ///
    /// git fails.
    fn include_shared(&self, root: &Path) -> Result<(), GitError>;

    /// Removes the shared file from this clone's `include.path`.
    ///
    /// # Errors
    ///
    /// git fails.
    fn remove_shared_include(&self, root: &Path) -> Result<(), GitError>;

    /// Stages `paths` (relative to `root`).
    ///
    /// # Errors
    ///
    /// git fails.
    fn stage(&self, root: &Path, paths: &[&str]) -> Result<(), GitError>;

    /// Stages the deletion of `paths` (relative to `root`) that were
    /// removed from the working tree; paths git does not track are skipped.
    ///
    /// # Errors
    ///
    /// git fails.
    fn stage_removal(&self, root: &Path, paths: &[&str]) -> Result<(), GitError>;
}
