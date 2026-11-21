//! Query finding a commit author's profile photo.

use std::sync::Arc;

use cherry_git_domain::{AvatarPhoto, CachedAvatarKind, avatar_sources, is_cached_avatar_fresh};

use crate::ports::avatar_cache::{AvatarCache, CachedAvatar, CachedAvatarEntry};
use crate::ports::avatar_provider::{AvatarLookup, AvatarProvider, AvatarRequest};
use crate::ports::wall_clock::WallClock;

/// Finds an author's profile photo: uses the cached result while it is
/// fresh, otherwise asks the sources in the order
/// [`avatar_sources`] gives for the repository's host and remembers the
/// answer.
///
/// - The first photo found is cached and returned.
/// - When every source answers that it has none, the miss is cached.
/// - When a source could not answer (offline, rate-limited) and none had a
///   photo, nothing is cached and an expired cached photo is still returned,
///   so a network outage never loses photos.
///
/// Blocks on the network and file I/O; run it off the UI thread. Email
/// addresses are never logged.
#[derive(Clone)]
pub struct ResolveAvatar {
    providers: Arc<[Arc<dyn AvatarProvider>]>,
    cache: Arc<dyn AvatarCache>,
    clock: Arc<dyn WallClock>,
}

impl ResolveAvatar {
    /// Creates the query with injected sources, cache, and clock. Sources
    /// missing from `providers` are skipped.
    #[must_use]
    pub fn new(
        providers: Vec<Arc<dyn AvatarProvider>>,
        cache: Arc<dyn AvatarCache>,
        clock: Arc<dyn WallClock>,
    ) -> Self {
        Self {
            providers: providers.into(),
            cache,
            clock,
        }
    }

    /// The photo for `request`, or `None` when the author has none.
    #[must_use]
    pub fn execute(&self, request: &AvatarRequest) -> Option<AvatarPhoto> {
        let now = self.clock.now();
        let cached = self.cached(&request.email);
        if let Some(CachedAvatar { entry, stored_at }) = &cached {
            let kind = match entry {
                CachedAvatarEntry::Photo(_) => CachedAvatarKind::Found,
                CachedAvatarEntry::Missing => CachedAvatarKind::Missing,
            };
            if is_cached_avatar_fresh(kind, *stored_at, now) {
                return photo_of(cached);
            }
        }

        let mut unavailable = false;
        for source in avatar_sources(&request.remote) {
            let providers = self
                .providers
                .iter()
                .filter(|provider| provider.source() == source);
            for provider in providers {
                match provider.lookup(request) {
                    AvatarLookup::Found(photo) => {
                        tracing::debug!(?source, "author photo found");
                        if let Err(error) = self.cache.put_photo(&request.email, &photo, now) {
                            tracing::warn!(error = &*error, "could not cache author photo");
                        }
                        return Some(photo);
                    }
                    AvatarLookup::NotFound => {}
                    AvatarLookup::Unavailable => unavailable = true,
                }
            }
        }

        if unavailable {
            // Try again next time; keep showing what we had.
            return photo_of(cached);
        }
        if let Err(error) = self.cache.put_missing(&request.email, now) {
            tracing::warn!(error = &*error, "could not cache missing author photo");
        }
        None
    }

    fn cached(&self, email: &str) -> Option<CachedAvatar> {
        self.cache.get(email).unwrap_or_else(|error| {
            tracing::warn!(error = &*error, "could not read cached author photo");
            None
        })
    }
}

/// The photo of a cached entry, if it has one.
fn photo_of(cached: Option<CachedAvatar>) -> Option<AvatarPhoto> {
    match cached?.entry {
        CachedAvatarEntry::Photo(photo) => Some(photo),
        CachedAvatarEntry::Missing => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::{Duration, SystemTime};

    use cherry_git_domain::{AvatarSource, FOUND_AVATAR_TTL, MISSING_AVATAR_TTL, RemoteHost};

    use super::*;
    use crate::ports::avatar_cache::AvatarCacheError;

    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    fn photo(shade: u8) -> AvatarPhoto {
        AvatarPhoto::new(1, 1, vec![shade; 4]).unwrap()
    }

    fn request(remote: RemoteHost) -> AvatarRequest {
        AvatarRequest {
            email: "ann@example.com".into(),
            remote,
            sample_commit: Some("abc".into()),
        }
    }

    fn github() -> RemoteHost {
        RemoteHost::GitHub {
            owner: "o".into(),
            repository: "r".into(),
        }
    }

    /// Fake source answering the same thing every time, counting calls.
    struct FakeProvider {
        source: AvatarSource,
        answer: AvatarLookup,
        calls: Mutex<u32>,
    }

    impl FakeProvider {
        fn new(source: AvatarSource, answer: AvatarLookup) -> Arc<Self> {
            Arc::new(Self {
                source,
                answer,
                calls: Mutex::new(0),
            })
        }

        fn calls(&self) -> u32 {
            *self.calls.lock().unwrap()
        }
    }

    impl AvatarProvider for FakeProvider {
        fn source(&self) -> AvatarSource {
            self.source
        }

        fn lookup(&self, _: &AvatarRequest) -> AvatarLookup {
            *self.calls.lock().unwrap() += 1;
            self.answer.clone()
        }
    }

    /// In-memory cache; reads and writes can be made to fail.
    #[derive(Default)]
    struct FakeCache {
        entries: Mutex<HashMap<String, CachedAvatar>>,
        fail_get: bool,
        fail_put: bool,
    }

    impl FakeCache {
        fn with(entry: CachedAvatarEntry, stored_at: SystemTime) -> Arc<Self> {
            let cache = Self::default();
            cache
                .entries
                .lock()
                .unwrap()
                .insert("ann@example.com".into(), CachedAvatar { entry, stored_at });
            Arc::new(cache)
        }

        fn entry(&self) -> Option<CachedAvatar> {
            self.entries.lock().unwrap().get("ann@example.com").cloned()
        }
    }

    impl AvatarCache for FakeCache {
        fn get(&self, email: &str) -> Result<Option<CachedAvatar>, AvatarCacheError> {
            if self.fail_get {
                return Err("unreadable".into());
            }
            Ok(self.entries.lock().unwrap().get(email).cloned())
        }

        fn put_photo(
            &self,
            email: &str,
            photo: &AvatarPhoto,
            now: SystemTime,
        ) -> Result<(), AvatarCacheError> {
            if self.fail_put {
                return Err("disk full".into());
            }
            self.entries.lock().unwrap().insert(
                email.into(),
                CachedAvatar {
                    entry: CachedAvatarEntry::Photo(photo.clone()),
                    stored_at: now,
                },
            );
            Ok(())
        }

        fn put_missing(&self, email: &str, now: SystemTime) -> Result<(), AvatarCacheError> {
            if self.fail_put {
                return Err("disk full".into());
            }
            self.entries.lock().unwrap().insert(
                email.into(),
                CachedAvatar {
                    entry: CachedAvatarEntry::Missing,
                    stored_at: now,
                },
            );
            Ok(())
        }
    }

    struct FixedClock(SystemTime);

    impl WallClock for FixedClock {
        fn now(&self) -> SystemTime {
            self.0
        }
    }

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + 1000 * DAY
    }

    fn resolve(providers: Vec<Arc<dyn AvatarProvider>>, cache: Arc<FakeCache>) -> ResolveAvatar {
        ResolveAvatar::new(providers, cache, Arc::new(FixedClock(now())))
    }

    #[test]
    fn first_photo_found_is_returned_and_cached() {
        let gitlab = FakeProvider::new(AvatarSource::GitLab, AvatarLookup::NotFound);
        let gravatar = FakeProvider::new(AvatarSource::Gravatar, AvatarLookup::Found(photo(1)));
        let favicon = FakeProvider::new(AvatarSource::Favicon, AvatarLookup::Found(photo(2)));
        let cache = Arc::new(FakeCache::default());
        let query = resolve(
            vec![favicon.clone(), gravatar.clone(), gitlab.clone()],
            Arc::clone(&cache),
        );

        assert_eq!(query.execute(&request(RemoteHost::Other)), Some(photo(1)));
        // Asked in rule order, not registration order; stops at the first hit.
        assert_eq!(
            (gitlab.calls(), gravatar.calls(), favicon.calls()),
            (1, 1, 0)
        );
        assert_eq!(
            cache.entry(),
            Some(CachedAvatar {
                entry: CachedAvatarEntry::Photo(photo(1)),
                stored_at: now(),
            })
        );
    }

    #[test]
    fn github_repositories_ask_the_github_commit_source() {
        let commit = FakeProvider::new(AvatarSource::GitHubCommit, AvatarLookup::Found(photo(3)));
        let query = resolve(vec![commit.clone()], Arc::new(FakeCache::default()));
        assert_eq!(query.execute(&request(RemoteHost::Other)), None);
        assert_eq!(commit.calls(), 0);
        assert_eq!(query.execute(&request(github())), None, "miss now cached");

        let query = resolve(vec![commit.clone()], Arc::new(FakeCache::default()));
        assert_eq!(query.execute(&request(github())), Some(photo(3)));
        assert_eq!(commit.calls(), 1);
    }

    #[test]
    fn misses_are_cached_when_every_source_answers() {
        let gravatar = FakeProvider::new(AvatarSource::Gravatar, AvatarLookup::NotFound);
        let cache = Arc::new(FakeCache::default());
        let query = resolve(vec![gravatar.clone()], Arc::clone(&cache));
        assert_eq!(query.execute(&request(RemoteHost::Other)), None);
        assert_eq!(
            cache.entry().map(|cached| cached.entry),
            Some(CachedAvatarEntry::Missing)
        );
    }

    #[test]
    fn fresh_cache_entries_are_used_without_lookups() {
        let gravatar = FakeProvider::new(AvatarSource::Gravatar, AvatarLookup::Found(photo(9)));
        let stored = now() - (FOUND_AVATAR_TTL - DAY);
        let cache = FakeCache::with(CachedAvatarEntry::Photo(photo(1)), stored);
        let query = resolve(vec![gravatar.clone()], cache);
        assert_eq!(query.execute(&request(RemoteHost::Other)), Some(photo(1)));

        let stored = now() - (MISSING_AVATAR_TTL - DAY);
        let cache = FakeCache::with(CachedAvatarEntry::Missing, stored);
        let query = resolve(vec![gravatar.clone()], cache);
        assert_eq!(query.execute(&request(RemoteHost::Other)), None);
        assert_eq!(gravatar.calls(), 0);
    }

    #[test]
    fn stale_entries_are_looked_up_again() {
        let gravatar = FakeProvider::new(AvatarSource::Gravatar, AvatarLookup::Found(photo(9)));
        let cache = FakeCache::with(CachedAvatarEntry::Missing, now() - MISSING_AVATAR_TTL);
        let query = resolve(vec![gravatar.clone()], Arc::clone(&cache));
        assert_eq!(query.execute(&request(RemoteHost::Other)), Some(photo(9)));
        assert_eq!(cache.entry().map(|cached| cached.stored_at), Some(now()));
    }

    #[test]
    fn stale_photo_is_dropped_when_every_source_says_none() {
        let gravatar = FakeProvider::new(AvatarSource::Gravatar, AvatarLookup::NotFound);
        let cache = FakeCache::with(CachedAvatarEntry::Photo(photo(1)), now() - FOUND_AVATAR_TTL);
        let query = resolve(vec![gravatar], Arc::clone(&cache));
        assert_eq!(query.execute(&request(RemoteHost::Other)), None);
        assert_eq!(
            cache.entry().map(|cached| cached.entry),
            Some(CachedAvatarEntry::Missing)
        );
    }

    #[test]
    fn unavailable_sources_keep_the_stale_photo_and_cache_nothing() {
        let gitlab = FakeProvider::new(AvatarSource::GitLab, AvatarLookup::Unavailable);
        let gravatar = FakeProvider::new(AvatarSource::Gravatar, AvatarLookup::NotFound);
        let stored = now() - FOUND_AVATAR_TTL - DAY;
        let cache = FakeCache::with(CachedAvatarEntry::Photo(photo(1)), stored);
        let query = resolve(vec![gitlab, gravatar.clone()], Arc::clone(&cache));
        assert_eq!(query.execute(&request(RemoteHost::Other)), Some(photo(1)));
        assert_eq!(gravatar.calls(), 1, "later sources are still asked");
        assert_eq!(cache.entry().map(|cached| cached.stored_at), Some(stored));
    }

    #[test]
    fn unavailable_sources_without_a_cached_photo_cache_no_miss() {
        let gitlab = FakeProvider::new(AvatarSource::GitLab, AvatarLookup::Unavailable);
        let cache = Arc::new(FakeCache::default());
        let query = resolve(vec![gitlab], Arc::clone(&cache));
        assert_eq!(query.execute(&request(RemoteHost::Other)), None);
        assert_eq!(cache.entry(), None);
    }

    #[test]
    fn cache_failures_do_not_prevent_lookups() {
        let gravatar = FakeProvider::new(AvatarSource::Gravatar, AvatarLookup::Found(photo(4)));
        let cache = Arc::new(FakeCache {
            fail_get: true,
            fail_put: true,
            ..FakeCache::default()
        });
        let query = resolve(vec![gravatar], Arc::clone(&cache));
        assert_eq!(query.execute(&request(RemoteHost::Other)), Some(photo(4)));

        let none = FakeProvider::new(AvatarSource::Gravatar, AvatarLookup::NotFound);
        let query = resolve(vec![none], cache);
        assert_eq!(query.execute(&request(RemoteHost::Other)), None);
    }
}
