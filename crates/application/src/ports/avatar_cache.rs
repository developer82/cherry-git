//! Port for remembering profile-photo lookups between sessions.

use std::time::SystemTime;

use cherry_git_domain::AvatarPhoto;

/// Boxed error returned by avatar-cache implementations.
pub type AvatarCacheError = Box<dyn std::error::Error + Send + Sync>;

/// What a cached lookup found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CachedAvatarEntry {
    /// A photo.
    Photo(AvatarPhoto),
    /// No source had a photo.
    Missing,
}

/// A remembered lookup and when it was stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedAvatar {
    /// What was found.
    pub entry: CachedAvatarEntry,
    /// When it was stored.
    pub stored_at: SystemTime,
}

/// Durable storage of lookup results, keyed by normalized email address.
///
/// Implementations block on file I/O; never call them on the UI thread.
pub trait AvatarCache: Send + Sync {
    /// The remembered result for `email`, or `None` if there is none.
    ///
    /// # Errors
    ///
    /// Returns an error if a stored entry exists but cannot be read.
    fn get(&self, email: &str) -> Result<Option<CachedAvatar>, AvatarCacheError>;

    /// Remembers `photo` for `email`, stored at `now`.
    ///
    /// # Errors
    ///
    /// Returns an error if the entry cannot be written.
    fn put_photo(
        &self,
        email: &str,
        photo: &AvatarPhoto,
        now: SystemTime,
    ) -> Result<(), AvatarCacheError>;

    /// Remembers that no source has a photo for `email`, as of `now`.
    ///
    /// # Errors
    ///
    /// Returns an error if the entry cannot be written.
    fn put_missing(&self, email: &str, now: SystemTime) -> Result<(), AvatarCacheError>;
}
