//! Port for loading and saving the recently used repositories.

use cherry_git_domain::RecentRepositories;

/// Boxed error returned by recent-repositories store implementations.
pub type RecentRepositoriesStoreError = Box<dyn std::error::Error + Send + Sync>;

/// Durable storage for [`RecentRepositories`].
///
/// Implementations may block (file I/O); callers must not invoke them on the
/// UI thread except for the tiny synchronous read at startup.
pub trait RecentRepositoriesStore: Send + Sync {
    /// Loads the saved list; empty when nothing has been saved yet.
    ///
    /// # Errors
    ///
    /// Returns an error if a saved list exists but cannot be read.
    fn load(&self) -> Result<RecentRepositories, RecentRepositoriesStoreError>;

    /// Saves `recent`, replacing any previously saved list.
    ///
    /// # Errors
    ///
    /// Returns an error if the list cannot be written.
    fn save(&self, recent: &RecentRepositories) -> Result<(), RecentRepositoriesStoreError>;
}
