//! Query reporting the disk space used by the application's caches.

use std::sync::Arc;

use crate::errors::ApplicationError;
use crate::ports::app_cache::{AppCache, CacheCategory, CacheUsage};

/// Reports the space each cache category uses, in [`CacheCategory::ALL`]
/// order.
///
/// Blocks on file I/O; run it off the UI thread.
#[derive(Clone)]
pub struct LoadCacheUsage {
    cache: Arc<dyn AppCache>,
}

impl LoadCacheUsage {
    /// Creates the query with an injected cache directory.
    #[must_use]
    pub fn new(cache: Arc<dyn AppCache>) -> Self {
        Self { cache }
    }

    /// Executes the query.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::CacheUnavailable`] if a category cannot be read.
    pub fn execute(&self) -> Result<Vec<CacheUsage>, ApplicationError> {
        CacheCategory::ALL
            .into_iter()
            .map(|category| {
                self.cache
                    .size(category)
                    .map(|bytes| CacheUsage { category, bytes })
                    .map_err(ApplicationError::CacheUnavailable)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::FakeAppCache;

    #[test]
    fn usage_lists_every_category() {
        let cache = Arc::new(FakeAppCache::with_size(4096));
        let usage = LoadCacheUsage::new(cache).execute().unwrap();
        assert_eq!(
            usage,
            [CacheUsage {
                category: CacheCategory::AuthorPhotos,
                bytes: 4096
            }]
        );
    }

    #[test]
    fn unreadable_cache_is_an_error() {
        let cache = Arc::new(FakeAppCache {
            fail: true,
            ..FakeAppCache::default()
        });
        assert!(matches!(
            LoadCacheUsage::new(cache).execute(),
            Err(ApplicationError::CacheUnavailable(_))
        ));
    }
}
