//! Loads commit authors' profile photos in the background.
//!
//! Thread ownership: the [`AvatarLoader`] and its photos live on the UI
//! thread. Lookups ([`ResolveAvatar`], which blocks on the network and the
//! cache) run on the `avatar-worker` pool; results come back as futures run
//! with the injected local spawner, so no lock is shared with the UI.
//!
//! Each email address is looked up at most once per session (until the
//! cache is cleared or the feature is turned off and on), in the order
//! requested, so the authors of the newest commits come first.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use cherry_git_application::{AvatarRequest, ResolveAvatar};
use cherry_git_domain::{AvatarPhoto, RemoteHost, RepositorySnapshot, normalize_email};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use crate::repository_controller::LocalSpawner;
use crate::repository_worker::RepositoryWorker;

/// Lookups running at once.
pub(crate) const AVATAR_WORKERS: usize = 4;

/// Called on the UI thread when an author's photo arrives.
pub(crate) type PhotoListener = Box<dyn Fn(&str, &Image)>;

/// UI-thread loader and store of authors' photos; see the module
/// documentation.
pub(crate) struct AvatarLoader {
    resolve: ResolveAvatar,
    pool: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    enabled: Cell<bool>,
    /// See [`Self::revision`].
    revision: Cell<u64>,
    /// Bumped to drop queued lookups (repository switch, reset).
    generation: Arc<AtomicU64>,
    photos: RefCell<HashMap<String, Image>>,
    /// Emails queued or already looked up.
    requested: RefCell<HashSet<String>>,
    listener: RefCell<Option<PhotoListener>>,
}

impl AvatarLoader {
    pub(crate) fn new(
        resolve: ResolveAvatar,
        pool: Rc<RepositoryWorker>,
        spawn: LocalSpawner,
        enabled: bool,
    ) -> Rc<Self> {
        Rc::new(Self {
            resolve,
            pool,
            spawn,
            enabled: Cell::new(enabled),
            revision: Cell::new(0),
            generation: Arc::new(AtomicU64::new(0)),
            photos: RefCell::default(),
            requested: RefCell::default(),
            listener: RefCell::default(),
        })
    }

    /// Calls `listener` whenever a photo arrives (replacing any previous
    /// listener).
    pub(crate) fn set_listener(&self, listener: PhotoListener) {
        *self.listener.borrow_mut() = Some(listener);
    }

    /// Whether photos are looked up and shown.
    pub(crate) fn enabled(&self) -> bool {
        self.enabled.get()
    }

    /// Turns photos on or off. Turning them off forgets the loaded photos
    /// and drops queued lookups; the caller re-renders (and, when turning
    /// them on, requests the photos again).
    pub(crate) fn set_enabled(&self, enabled: bool) {
        self.enabled.set(enabled);
        self.revision.set(self.revision.get() + 1);
        if !enabled {
            self.reset();
        }
    }

    /// Forgets every photo and drops queued lookups (after the cache was
    /// cleared). The caller re-renders and requests the photos again.
    pub(crate) fn reset(&self) {
        self.cancel_pending();
        self.revision.set(self.revision.get() + 1);
        self.photos.borrow_mut().clear();
        self.requested.borrow_mut().clear();
    }

    /// Drops queued lookups (another repository is opening). Authors
    /// already looked up keep their photos.
    pub(crate) fn cancel_pending(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    /// The loaded photo of the author with (normalized) `email`.
    pub(crate) fn photo(&self, email: &str) -> Option<Image> {
        if !self.enabled.get() || email.is_empty() {
            return None;
        }
        self.photos.borrow().get(email).cloned()
    }

    /// Changes when photos already shown may no longer be right (photos were
    /// turned on or off, or forgotten). Photos that arrive do not count:
    /// they are reported one by one.
    pub(crate) fn revision(&self) -> u64 {
        self.revision.get()
    }

    /// Queues lookups for `requests`, skipping authors already queued or
    /// looked up. Does nothing while photos are off.
    pub(crate) fn request(self: &Rc<Self>, requests: Vec<AvatarRequest>) {
        if !self.enabled.get() {
            return;
        }
        for request in requests {
            if !self.requested.borrow_mut().insert(request.email.clone()) {
                continue;
            }
            self.lookup(request);
        }
    }

    fn lookup(self: &Rc<Self>, request: AvatarRequest) {
        let generation = self.generation.load(Ordering::SeqCst);
        let current = Arc::clone(&self.generation);
        let resolve = self.resolve.clone();
        let email = request.email.clone();
        let result = self.pool.run(move || {
            // Skipped when dropped while queued.
            (current.load(Ordering::SeqCst) == generation).then(|| resolve.execute(&request))
        });
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await.flatten();
            if this.generation.load(Ordering::SeqCst) != generation {
                // Dropped: allow it to be requested again.
                this.requested.borrow_mut().remove(&email);
                return;
            }
            match result {
                Some(Some(photo)) => this.show(email, &photo),
                // No photo anywhere: keep it marked as looked up.
                Some(None) => {}
                // The job did not run (worker stopped or panicked).
                None => {
                    this.requested.borrow_mut().remove(&email);
                }
            }
        }));
    }

    fn show(&self, email: String, photo: &AvatarPhoto) {
        let image = photo_image(photo);
        self.photos
            .borrow_mut()
            .insert(email.clone(), image.clone());
        if let Some(listener) = self.listener.borrow().as_ref() {
            listener(&email, &image);
        }
    }
}

/// A Slint image of `photo`.
pub(crate) fn photo_image(photo: &AvatarPhoto) -> Image {
    Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
        photo.rgba(),
        photo.width(),
        photo.height(),
    ))
}

/// Lookups for the authors of `snapshot`'s history, newest commits first,
/// one per author (with their newest commit as the sample commit).
/// Authors without a usable email address are skipped.
pub(crate) fn history_requests(snapshot: &RepositorySnapshot) -> Vec<AvatarRequest> {
    let remote = remote_host(snapshot);
    let mut seen = HashSet::new();
    snapshot
        .commits
        .iter()
        .filter_map(|commit| {
            let email = normalize_email(&commit.author_email)?;
            seen.insert(email.clone()).then(|| AvatarRequest {
                email,
                remote: remote.clone(),
                sample_commit: Some(commit.id.clone()),
            })
        })
        .collect()
}

/// Where `snapshot`'s main remote is hosted.
pub(crate) fn remote_host(snapshot: &RepositorySnapshot) -> RemoteHost {
    snapshot
        .remote_url
        .as_deref()
        .map_or(RemoteHost::Other, RemoteHost::from_remote_url)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Mutex;
    use std::time::SystemTime;

    use cherry_git_application::{
        AvatarCache, AvatarCacheError, AvatarLookup, AvatarProvider, CachedAvatar, WallClock,
    };
    use cherry_git_domain::AvatarSource;

    use super::*;
    use crate::presenters::fixtures::{fixture_email, fixture_snapshot};
    use crate::repository_controller::tests::immediate_spawner;
    use crate::repository_worker::tests::block_on;

    /// A 1×1 photo of one shade.
    pub(crate) fn photo(shade: u8) -> AvatarPhoto {
        AvatarPhoto::new(1, 1, vec![shade; 4]).unwrap()
    }

    /// Gravatar stand-in with photos for some emails, recording lookups.
    #[derive(Default)]
    pub(crate) struct FakeGravatar {
        pub photos: HashMap<String, AvatarPhoto>,
        pub looked_up: Mutex<Vec<String>>,
    }

    impl AvatarProvider for FakeGravatar {
        fn source(&self) -> AvatarSource {
            AvatarSource::Gravatar
        }

        fn lookup(&self, request: &AvatarRequest) -> AvatarLookup {
            self.looked_up.lock().unwrap().push(request.email.clone());
            self.photos
                .get(&request.email)
                .cloned()
                .map_or(AvatarLookup::NotFound, AvatarLookup::Found)
        }
    }

    /// Cache that remembers nothing.
    struct NoCache;

    impl AvatarCache for NoCache {
        fn get(&self, _: &str) -> Result<Option<CachedAvatar>, AvatarCacheError> {
            Ok(None)
        }

        fn put_photo(
            &self,
            _: &str,
            _: &AvatarPhoto,
            _: SystemTime,
        ) -> Result<(), AvatarCacheError> {
            Ok(())
        }

        fn put_missing(&self, _: &str, _: SystemTime) -> Result<(), AvatarCacheError> {
            Ok(())
        }
    }

    struct Clock;

    impl WallClock for Clock {
        fn now(&self) -> SystemTime {
            SystemTime::UNIX_EPOCH
        }
    }

    /// The lookup query backed by `gravatar` only.
    pub(crate) fn resolve_with(gravatar: Arc<FakeGravatar>) -> ResolveAvatar {
        ResolveAvatar::new(vec![gravatar], Arc::new(NoCache), Arc::new(Clock))
    }

    /// A future run on the UI thread.
    type LocalFuture = std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>;

    /// Spawner that keeps futures until `run_queued` polls them.
    #[derive(Clone, Default)]
    pub(crate) struct QueuedSpawner(Rc<RefCell<Vec<LocalFuture>>>);

    impl QueuedSpawner {
        pub(crate) fn spawner(&self) -> LocalSpawner {
            let queue = Rc::clone(&self.0);
            Rc::new(move |future| queue.borrow_mut().push(future))
        }

        pub(crate) fn run_queued(&self) {
            let futures = std::mem::take(&mut *self.0.borrow_mut());
            for future in futures {
                block_on(future);
            }
        }
    }

    fn request(email: &str) -> AvatarRequest {
        AvatarRequest {
            email: email.into(),
            remote: RemoteHost::Other,
            sample_commit: None,
        }
    }

    /// Gravatar stand-in with photos for `emails`.
    pub(crate) fn gravatar_with(emails: &[&str]) -> Arc<FakeGravatar> {
        Arc::new(FakeGravatar {
            photos: emails
                .iter()
                .map(|email| ((*email).to_owned(), photo(7)))
                .collect(),
            ..FakeGravatar::default()
        })
    }

    /// A loader asking only `gravatar`, with an inline worker.
    pub(crate) fn loader(
        gravatar: &Arc<FakeGravatar>,
        spawn: LocalSpawner,
        enabled: bool,
    ) -> Rc<AvatarLoader> {
        AvatarLoader::new(
            resolve_with(Arc::clone(gravatar)),
            Rc::new(RepositoryWorker::inline()),
            spawn,
            enabled,
        )
    }

    #[test]
    fn found_photos_are_kept_and_announced() {
        let gravatar = gravatar_with(&["ann@x.io"]);
        let loader = loader(&gravatar, immediate_spawner(), true);
        let announced = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&announced);
        loader.set_listener(Box::new(move |email, image| {
            sink.borrow_mut()
                .push((email.to_owned(), image.size().width));
        }));

        loader.request(vec![request("ann@x.io"), request("bo@x.io")]);

        assert_eq!(*announced.borrow(), [("ann@x.io".to_owned(), 1)]);
        assert!(loader.photo("ann@x.io").is_some());
        assert!(loader.photo("bo@x.io").is_none());
        assert!(loader.photo("").is_none());
    }

    #[test]
    fn each_author_is_looked_up_once() {
        let gravatar = gravatar_with(&["ann@x.io"]);
        let loader = loader(&gravatar, immediate_spawner(), true);
        loader.request(vec![request("ann@x.io"), request("bo@x.io")]);
        loader.request(vec![request("ann@x.io"), request("bo@x.io")]);
        assert_eq!(*gravatar.looked_up.lock().unwrap(), ["ann@x.io", "bo@x.io"]);
    }

    #[test]
    fn nothing_is_looked_up_while_off() {
        let gravatar = gravatar_with(&["ann@x.io"]);
        let loader = loader(&gravatar, immediate_spawner(), false);
        assert!(!loader.enabled());
        loader.request(vec![request("ann@x.io")]);
        assert!(gravatar.looked_up.lock().unwrap().is_empty());
    }

    #[test]
    fn turning_off_hides_photos_and_on_looks_them_up_again() {
        let gravatar = gravatar_with(&["ann@x.io"]);
        let loader = loader(&gravatar, immediate_spawner(), true);
        loader.request(vec![request("ann@x.io")]);
        loader.set_enabled(false);
        assert!(loader.photo("ann@x.io").is_none());
        loader.set_enabled(true);
        assert!(
            loader.photo("ann@x.io").is_none(),
            "forgotten until looked up"
        );
        loader.request(vec![request("ann@x.io")]);
        assert!(loader.photo("ann@x.io").is_some());
        assert_eq!(gravatar.looked_up.lock().unwrap().len(), 2);
    }

    #[test]
    fn reset_forgets_photos_so_they_are_looked_up_again() {
        let gravatar = gravatar_with(&["ann@x.io"]);
        let loader = loader(&gravatar, immediate_spawner(), true);
        loader.request(vec![request("ann@x.io")]);
        loader.reset();
        assert!(loader.photo("ann@x.io").is_none());
        loader.request(vec![request("ann@x.io")]);
        assert_eq!(gravatar.looked_up.lock().unwrap().len(), 2);
    }

    #[test]
    fn results_of_cancelled_lookups_are_dropped_and_can_be_requested_again() {
        let gravatar = gravatar_with(&["ann@x.io"]);
        let spawner = QueuedSpawner::default();
        let loader = loader(&gravatar, spawner.spawner(), true);
        loader.request(vec![request("ann@x.io")]);
        loader.cancel_pending();
        spawner.run_queued();
        assert!(loader.photo("ann@x.io").is_none());

        loader.request(vec![request("ann@x.io")]);
        spawner.run_queued();
        assert!(loader.photo("ann@x.io").is_some());
    }

    #[test]
    fn lookups_that_could_not_run_can_be_requested_again() {
        let gravatar = gravatar_with(&["ann@x.io"]);
        let pool = RepositoryWorker::spawn_pool("avatar-test", 1).unwrap();
        pool.finish();
        let loader = AvatarLoader::new(
            resolve_with(Arc::clone(&gravatar)),
            Rc::new(pool),
            immediate_spawner(),
            true,
        );
        loader.request(vec![request("ann@x.io")]);
        assert!(loader.requested.borrow().is_empty());
    }

    #[test]
    fn history_requests_list_each_author_once_newest_first() {
        let snapshot = fixture_snapshot();
        let requests = history_requests(&snapshot);
        let first = &snapshot.commits[0];
        assert_eq!(requests[0].email, fixture_email(&first.author));
        assert_eq!(
            requests[0].sample_commit.as_deref(),
            Some(first.id.as_str())
        );
        assert_eq!(
            requests[0].remote,
            RemoteHost::GitHub {
                owner: "orbit".into(),
                repository: "orbit-api".into()
            }
        );
        let emails: HashSet<_> = requests.iter().map(|r| r.email.as_str()).collect();
        assert_eq!(emails.len(), requests.len());
        let authors: HashSet<_> = snapshot.commits.iter().map(|c| c.author.as_str()).collect();
        assert_eq!(requests.len(), authors.len());
    }

    #[test]
    fn authors_without_usable_emails_and_remotes_are_handled() {
        let mut snapshot = fixture_snapshot();
        snapshot.remote_url = None;
        for commit in &mut snapshot.commits {
            commit.author_email = "not an email".into();
        }
        snapshot.commits[0].author_email = " Ann@X.io ".into();
        let requests = history_requests(&snapshot);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].email, "ann@x.io");
        assert_eq!(requests[0].remote, RemoteHost::Other);
    }

    // No `#[edition]`: the harness must compile `avatar.slint` with the same
    // (default) language edition as the app's build script, which sets
    // none. The macro reports that as a deprecation warning.
    #[allow(deprecated)]
    mod harness {
        slint::slint! {
            import { Avatar } from "ui/components/avatar.slint";

            export component AvatarHarness inherits Window {
                in property <bool> has-photo;
                out property <float> photo-opacity: avatar.photo-opacity;
                avatar := Avatar {
                    initials: "AL";
                    has-photo: root.has-photo;
                }
            }
        }
    }
    use harness::AvatarHarness;

    /// Advances Slint's mock clock and runs pending animations.
    fn advance(millis: u64) {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(millis));
        slint::platform::update_timers_and_animations();
    }

    #[test]
    fn arriving_photo_cross_fades_over_the_initials() {
        use slint::ComponentHandle as _;

        i_slint_backend_testing::init_no_event_loop();
        let avatar = AvatarHarness::new().unwrap();
        avatar.show().unwrap();
        assert!(avatar.get_photo_opacity().abs() < f32::EPSILON);

        avatar.set_has_photo(true);
        advance(100);
        let midway = avatar.get_photo_opacity();
        assert!(midway > 0.0 && midway < 1.0, "mid-fade, got {midway}");
        advance(200);
        assert!((avatar.get_photo_opacity() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn avatar_created_with_a_photo_shows_it_at_once() {
        use slint::ComponentHandle as _;

        i_slint_backend_testing::init_no_event_loop();
        let avatar = AvatarHarness::new().unwrap();
        avatar.set_has_photo(true);
        avatar.show().unwrap();
        assert!((avatar.get_photo_opacity() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn photos_become_images_of_the_same_size() {
        let image = photo_image(&AvatarPhoto::new(2, 3, vec![0; 24]).unwrap());
        assert_eq!((image.size().width, image.size().height), (2, 3));
    }
}
