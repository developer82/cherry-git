//! Command deleting cached data.

use std::sync::Arc;

use crate::errors::ApplicationError;
use crate::ports::app_cache::{AppCache, CacheCategory};

/// What to clear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheScope {
    /// One category.
    Category(CacheCategory),
    /// The whole cache directory.
    All,
}

/// Deletes one cache category or the whole cache.
///
/// Blocks on file I/O; run it off the UI thread.
#[derive(Clone)]
pub struct ClearCache {
    cache: Arc<dyn AppCache>,
}

impl ClearCache {
    /// Creates the command with an injected cache directory.
    #[must_use]
    pub fn new(cache: Arc<dyn AppCache>) -> Self {
        Self { cache }
    }

    /// Executes the command.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::CacheNotCleared`] if files cannot be removed.
    pub fn execute(&self, scope: CacheScope) -> Result<(), ApplicationError> {
        match scope {
            CacheScope::Category(category) => self.cache.clear(category),
            CacheScope::All => self.cache.clear_all(),
        }
        .map_err(ApplicationError::CacheNotCleared)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::FakeAppCache;

    #[test]
    fn clearing_a_category_clears_only_it() {
        let cache = Arc::new(FakeAppCache::default());
        ClearCache::new(cache.clone())
            .execute(CacheScope::Category(CacheCategory::AuthorPhotos))
            .unwrap();
        assert_eq!(cache.cleared(), ["author-photos"]);
    }

    #[test]
    fn clearing_all_clears_the_directory() {
        let cache = Arc::new(FakeAppCache::default());
        ClearCache::new(cache.clone())
            .execute(CacheScope::All)
            .unwrap();
        assert_eq!(cache.cleared(), ["all"]);
    }

    #[test]
    fn failures_are_reported() {
        let cache = Arc::new(FakeAppCache {
            fail: true,
            ..FakeAppCache::default()
        });
        let command = ClearCache::new(cache);
        for scope in [
            CacheScope::All,
            CacheScope::Category(CacheCategory::AuthorPhotos),
        ] {
            assert!(matches!(
                command.execute(scope),
                Err(ApplicationError::CacheNotCleared(_))
            ));
        }
    }
}
