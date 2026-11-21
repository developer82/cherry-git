//! Port for inspecting and clearing the application's on-disk caches.

/// Boxed error returned by application-cache implementations.
pub type AppCacheError = Box<dyn std::error::Error + Send + Sync>;

/// A kind of cached data the user can clear separately.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CacheCategory {
    /// Commit authors' profile photos.
    AuthorPhotos,
}

impl CacheCategory {
    /// Every category, in the order they are listed to the user.
    pub const ALL: [Self; 1] = [Self::AuthorPhotos];
}

/// Disk space used by one cache category.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheUsage {
    /// The category.
    pub category: CacheCategory,
    /// Bytes used on disk.
    pub bytes: u64,
}

/// The application's cache directory.
///
/// Implementations block on file I/O; never call them on the UI thread.
pub trait AppCache: Send + Sync {
    /// Bytes used by `category`.
    ///
    /// # Errors
    ///
    /// Returns an error if the cache cannot be read.
    fn size(&self, category: CacheCategory) -> Result<u64, AppCacheError>;

    /// Deletes everything cached for `category`.
    ///
    /// # Errors
    ///
    /// Returns an error if the cached files cannot be removed.
    fn clear(&self, category: CacheCategory) -> Result<(), AppCacheError>;

    /// Deletes the whole cache directory, including files of categories
    /// this version does not know.
    ///
    /// # Errors
    ///
    /// Returns an error if the cached files cannot be removed.
    fn clear_all(&self) -> Result<(), AppCacheError>;
}
