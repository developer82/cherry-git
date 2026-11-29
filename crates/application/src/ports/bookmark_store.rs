//! Port for loading and saving the commit bookmarks of repositories.

use std::path::Path;

use cherry_git_domain::Bookmarks;

/// Boxed error returned by bookmark store implementations.
pub type BookmarkStoreError = Box<dyn std::error::Error + Send + Sync>;

/// Durable, per-user storage for each repository's [`Bookmarks`], keyed by
/// the repository's root folder.
///
/// Implementations block (file I/O); never call them on the UI thread.
pub trait BookmarkStore: Send + Sync {
    /// The bookmarks of the repository at `root`; empty when it has none.
    ///
    /// # Errors
    ///
    /// Returns an error if saved bookmarks exist but cannot be read.
    fn load(&self, root: &Path) -> Result<Bookmarks, BookmarkStoreError>;

    /// Saves `bookmarks` for the repository at `root`, replacing its
    /// previous ones and keeping other repositories' bookmarks.
    ///
    /// # Errors
    ///
    /// Returns an error if the bookmarks cannot be written.
    fn save(&self, root: &Path, bookmarks: &Bookmarks) -> Result<(), BookmarkStoreError>;
}
