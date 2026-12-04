//! Use cases for checking for, downloading, and installing updates.
//!
//! All of them block on network or file I/O; run them off the UI thread.

use std::sync::Arc;

use cherry_git_domain::{
    AppVersion, PendingUpdate, UpdateCandidate, parse_sha256sums, select_update,
};

use crate::ports::cancellation::CancellationToken;
use crate::ports::updates::{
    DownloadProgress, PendingUpdateStore, ReleaseFeed, UpdateDownloader, UpdateError,
    UpdateInstaller,
};

/// Finds the newest release this copy can update to.
#[derive(Clone)]
pub struct CheckForUpdates {
    feed: Arc<dyn ReleaseFeed>,
    installer: Arc<dyn UpdateInstaller>,
    current: AppVersion,
}

impl CheckForUpdates {
    /// Creates the use case for the running version `current`.
    #[must_use]
    pub fn new(
        feed: Arc<dyn ReleaseFeed>,
        installer: Arc<dyn UpdateInstaller>,
        current: AppVersion,
    ) -> Self {
        Self {
            feed,
            installer,
            current,
        }
    }

    /// The newest installable release newer than the running version, or
    /// `None` when up to date. Prereleases count only with `include_beta`.
    ///
    /// # Errors
    ///
    /// [`UpdateError::Unsupported`] when there are no release builds for
    /// this computer, or the feed's error.
    pub fn execute(&self, include_beta: bool) -> Result<Option<UpdateCandidate>, UpdateError> {
        let target = self.installer.target().ok_or(UpdateError::Unsupported)?;
        let releases = self.feed.releases()?;
        Ok(select_update(
            &self.current,
            &releases,
            include_beta,
            target,
        ))
    }
}

/// Downloads and verifies an update, then remembers it until installed.
#[derive(Clone)]
pub struct DownloadUpdate {
    downloader: Arc<dyn UpdateDownloader>,
    store: Arc<dyn PendingUpdateStore>,
}

impl DownloadUpdate {
    /// Creates the use case.
    #[must_use]
    pub fn new(downloader: Arc<dyn UpdateDownloader>, store: Arc<dyn PendingUpdateStore>) -> Self {
        Self { downloader, store }
    }

    /// Downloads `candidate`'s archive, checks it against the release's
    /// `SHA256SUMS`, and remembers it.
    ///
    /// # Errors
    ///
    /// [`UpdateError::ChecksumMissing`] when `SHA256SUMS` does not list the
    /// archive, or the downloader's or store's error.
    pub fn execute(
        &self,
        candidate: &UpdateCandidate,
        progress: &dyn Fn(DownloadProgress),
        cancel: &CancellationToken,
    ) -> Result<PendingUpdate, UpdateError> {
        let sums = self
            .downloader
            .fetch_text(&candidate.checksums.download_url)?;
        let sha256 =
            parse_sha256sums(&sums, &candidate.archive.name).ok_or(UpdateError::ChecksumMissing)?;
        let archive_path = self.downloader.download(
            &candidate.archive.download_url,
            &candidate.archive.name,
            &sha256,
            progress,
            cancel,
        )?;
        let pending = PendingUpdate {
            version: candidate.version.clone(),
            archive_path,
            sha256,
        };
        if let Err(error) = self.store.save(&pending) {
            self.downloader.discard(&pending.archive_path);
            return Err(error);
        }
        Ok(pending)
    }
}

/// Finds an update downloaded in an earlier session.
#[derive(Clone)]
pub struct LoadPendingUpdate {
    downloader: Arc<dyn UpdateDownloader>,
    store: Arc<dyn PendingUpdateStore>,
    current: AppVersion,
}

impl LoadPendingUpdate {
    /// Creates the use case for the running version `current`.
    #[must_use]
    pub fn new(
        downloader: Arc<dyn UpdateDownloader>,
        store: Arc<dyn PendingUpdateStore>,
        current: AppVersion,
    ) -> Self {
        Self {
            downloader,
            store,
            current,
        }
    }

    /// The remembered update, if it is still newer than the running
    /// version and its archive is intact. A stale record (already
    /// installed, or its archive deleted or damaged) is forgotten and its
    /// archive deleted.
    #[must_use]
    pub fn execute(&self) -> Option<PendingUpdate> {
        let pending = match self.store.load() {
            Ok(pending) => pending?,
            Err(error) => {
                tracing::warn!(%error, "pending update could not be read");
                return None;
            }
        };
        if pending.version > self.current
            && self
                .downloader
                .is_intact(&pending.archive_path, &pending.sha256)
        {
            return Some(pending);
        }
        tracing::info!(version = %pending.version, "forgetting a stale pending update");
        self.downloader.discard(&pending.archive_path);
        if let Err(error) = self.store.clear() {
            tracing::warn!(%error, "stale pending update could not be forgotten");
        }
        None
    }
}

/// Installs a downloaded update and restarts the application.
#[derive(Clone)]
pub struct InstallUpdate {
    downloader: Arc<dyn UpdateDownloader>,
    installer: Arc<dyn UpdateInstaller>,
    store: Arc<dyn PendingUpdateStore>,
}

impl InstallUpdate {
    /// Creates the use case.
    #[must_use]
    pub fn new(
        downloader: Arc<dyn UpdateDownloader>,
        installer: Arc<dyn UpdateInstaller>,
        store: Arc<dyn PendingUpdateStore>,
    ) -> Self {
        Self {
            downloader,
            installer,
            store,
        }
    }

    /// Checks the archive once more, installs it, and forgets it. The
    /// running application keeps working; call [`Self::relaunch`] after it
    /// has shut down.
    ///
    /// # Errors
    ///
    /// [`UpdateError::ChecksumMismatch`] when the archive changed since it
    /// was downloaded (it is then forgotten), or the installer's error.
    pub fn execute(&self, pending: &PendingUpdate) -> Result<(), UpdateError> {
        if !self
            .downloader
            .is_intact(&pending.archive_path, &pending.sha256)
        {
            self.forget(pending);
            return Err(UpdateError::ChecksumMismatch);
        }
        self.installer.install(&pending.archive_path)?;
        self.forget(pending);
        Ok(())
    }

    /// Starts the installed application.
    ///
    /// # Errors
    ///
    /// The installer's error if it could not be started.
    pub fn relaunch(&self) -> Result<(), UpdateError> {
        self.installer.relaunch()
    }

    fn forget(&self, pending: &PendingUpdate) {
        self.downloader.discard(&pending.archive_path);
        if let Err(error) = self.store.clear() {
            tracing::warn!(%error, "installed update could not be forgotten");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use cherry_git_domain::{
        CHECKSUMS_ASSET_NAME, Release, ReleaseAsset, UpdateArch, UpdateOs, UpdateTarget,
        asset_name, encode_sha256,
    };

    use super::*;

    const TARGET: UpdateTarget = UpdateTarget {
        os: UpdateOs::Linux,
        arch: UpdateArch::X86_64,
    };

    fn version(text: &str) -> AppVersion {
        AppVersion::parse(text).unwrap()
    }

    fn asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.to_owned(),
            download_url: format!("https://example.com/{name}"),
            size: 100,
        }
    }

    fn release(tag: &str, prerelease: bool) -> Release {
        let version = version(tag);
        Release {
            assets: vec![
                asset(&asset_name(&version, TARGET)),
                asset(CHECKSUMS_ASSET_NAME),
            ],
            version,
            prerelease,
        }
    }

    fn candidate(tag: &str) -> UpdateCandidate {
        let version = version(tag);
        UpdateCandidate {
            archive: asset(&asset_name(&version, TARGET)),
            checksums: asset(CHECKSUMS_ASSET_NAME),
            version,
        }
    }

    const SHA: [u8; 32] = [7; 32];

    fn pending(tag: &str) -> PendingUpdate {
        PendingUpdate {
            version: version(tag),
            archive_path: PathBuf::from("/updates/archive.tar.gz"),
            sha256: SHA,
        }
    }

    struct FakeFeed(Result<Vec<Release>, UpdateError>);

    impl ReleaseFeed for FakeFeed {
        fn releases(&self) -> Result<Vec<Release>, UpdateError> {
            self.0.clone()
        }
    }

    #[derive(Default)]
    struct FakeInstaller {
        unsupported: bool,
        fail: Option<UpdateError>,
        installed: Mutex<Vec<PathBuf>>,
        relaunched: Mutex<bool>,
    }

    impl UpdateInstaller for FakeInstaller {
        fn target(&self) -> Option<UpdateTarget> {
            (!self.unsupported).then_some(TARGET)
        }
        fn install(&self, archive: &Path) -> Result<(), UpdateError> {
            if let Some(error) = &self.fail {
                return Err(error.clone());
            }
            self.installed.lock().unwrap().push(archive.to_owned());
            Ok(())
        }
        fn relaunch(&self) -> Result<(), UpdateError> {
            *self.relaunched.lock().unwrap() = true;
            Ok(())
        }
    }

    #[derive(Default)]
    struct FakeDownloader {
        sums: String,
        download_error: Option<UpdateError>,
        intact: bool,
        discarded: Mutex<Vec<PathBuf>>,
        requested: Mutex<Vec<(String, String, [u8; 32])>>,
    }

    impl UpdateDownloader for FakeDownloader {
        fn fetch_text(&self, url: &str) -> Result<String, UpdateError> {
            assert!(url.ends_with(CHECKSUMS_ASSET_NAME));
            Ok(self.sums.clone())
        }
        fn download(
            &self,
            url: &str,
            file_name: &str,
            expected_sha256: &[u8; 32],
            progress: &dyn Fn(DownloadProgress),
            _cancel: &CancellationToken,
        ) -> Result<PathBuf, UpdateError> {
            self.requested.lock().unwrap().push((
                url.to_owned(),
                file_name.to_owned(),
                *expected_sha256,
            ));
            progress(DownloadProgress {
                downloaded: 50,
                total: Some(100),
            });
            match &self.download_error {
                Some(error) => Err(error.clone()),
                None => Ok(PathBuf::from("/updates").join(file_name)),
            }
        }
        fn is_intact(&self, _path: &Path, sha256: &[u8; 32]) -> bool {
            self.intact && *sha256 == SHA
        }
        fn discard(&self, path: &Path) {
            self.discarded.lock().unwrap().push(path.to_owned());
        }
    }

    #[derive(Default)]
    struct FakeStore {
        saved: Mutex<Option<PendingUpdate>>,
        load_error: bool,
        save_error: bool,
        cleared: Mutex<bool>,
    }

    impl PendingUpdateStore for FakeStore {
        fn load(&self) -> Result<Option<PendingUpdate>, UpdateError> {
            if self.load_error {
                return Err(UpdateError::Io("broken".into()));
            }
            Ok(self.saved.lock().unwrap().clone())
        }
        fn save(&self, update: &PendingUpdate) -> Result<(), UpdateError> {
            if self.save_error {
                return Err(UpdateError::Io("read-only".into()));
            }
            *self.saved.lock().unwrap() = Some(update.clone());
            Ok(())
        }
        fn clear(&self) -> Result<(), UpdateError> {
            *self.cleared.lock().unwrap() = true;
            *self.saved.lock().unwrap() = None;
            Ok(())
        }
    }

    fn check(feed: FakeFeed, installer: FakeInstaller) -> CheckForUpdates {
        CheckForUpdates::new(Arc::new(feed), Arc::new(installer), version("1.0.0"))
    }

    #[test]
    fn check_finds_a_newer_release() {
        let feed = FakeFeed(Ok(vec![
            release("1.1.0", false),
            release("1.2.0-beta.1", true),
        ]));
        let use_case = check(feed, FakeInstaller::default());
        let stable = use_case.execute(false).unwrap().unwrap();
        assert_eq!(stable.version, version("1.1.0"));
        let beta = use_case.execute(true).unwrap().unwrap();
        assert_eq!(beta.version, version("1.2.0-beta.1"));
    }

    #[test]
    fn check_reports_up_to_date() {
        let feed = FakeFeed(Ok(vec![release("1.0.0", false)]));
        assert_eq!(
            check(feed, FakeInstaller::default()).execute(true),
            Ok(None)
        );
    }

    #[test]
    fn check_is_unsupported_without_release_builds() {
        let installer = FakeInstaller {
            unsupported: true,
            ..FakeInstaller::default()
        };
        let feed = FakeFeed(Ok(vec![release("2.0.0", false)]));
        assert_eq!(
            check(feed, installer).execute(false),
            Err(UpdateError::Unsupported)
        );
    }

    #[test]
    fn check_passes_feed_errors_on() {
        let feed = FakeFeed(Err(UpdateError::RateLimited));
        assert_eq!(
            check(feed, FakeInstaller::default()).execute(false),
            Err(UpdateError::RateLimited)
        );
    }

    fn sums_for(candidate: &UpdateCandidate) -> String {
        format!(
            "{}  other.zip\n{}  {}\n",
            encode_sha256(&[1; 32]),
            encode_sha256(&SHA),
            candidate.archive.name
        )
    }

    #[test]
    fn download_verifies_and_remembers_the_archive() {
        let candidate = candidate("1.1.0");
        let downloader = Arc::new(FakeDownloader {
            sums: sums_for(&candidate),
            ..FakeDownloader::default()
        });
        let store = Arc::new(FakeStore::default());
        let progress = Mutex::new(Vec::new());
        let pending = DownloadUpdate::new(downloader.clone(), store.clone())
            .execute(
                &candidate,
                &|p| progress.lock().unwrap().push(p.percent()),
                &CancellationToken::new(),
            )
            .unwrap();
        assert_eq!(pending.version, version("1.1.0"));
        assert_eq!(pending.sha256, SHA);
        assert_eq!(
            pending.archive_path,
            PathBuf::from("/updates").join(&candidate.archive.name)
        );
        assert_eq!(*store.saved.lock().unwrap(), Some(pending));
        assert_eq!(*progress.lock().unwrap(), [Some(50)]);
        let requested = downloader.requested.lock().unwrap();
        assert_eq!(
            requested[0],
            (
                candidate.archive.download_url.clone(),
                candidate.archive.name.clone(),
                SHA
            )
        );
    }

    #[test]
    fn download_needs_a_listed_checksum() {
        let downloader = Arc::new(FakeDownloader {
            sums: format!("{}  other.zip\n", encode_sha256(&SHA)),
            ..FakeDownloader::default()
        });
        let store = Arc::new(FakeStore::default());
        let result = DownloadUpdate::new(downloader.clone(), store.clone()).execute(
            &candidate("1.1.0"),
            &|_| {},
            &CancellationToken::new(),
        );
        assert_eq!(result, Err(UpdateError::ChecksumMissing));
        assert!(downloader.requested.lock().unwrap().is_empty());
        assert_eq!(*store.saved.lock().unwrap(), None);
    }

    #[test]
    fn download_failures_remember_nothing() {
        let candidate = candidate("1.1.0");
        let downloader = Arc::new(FakeDownloader {
            sums: sums_for(&candidate),
            download_error: Some(UpdateError::ChecksumMismatch),
            ..FakeDownloader::default()
        });
        let store = Arc::new(FakeStore::default());
        let result = DownloadUpdate::new(downloader, store.clone()).execute(
            &candidate,
            &|_| {},
            &CancellationToken::new(),
        );
        assert_eq!(result, Err(UpdateError::ChecksumMismatch));
        assert_eq!(*store.saved.lock().unwrap(), None);
    }

    #[test]
    fn an_unrememberable_download_is_deleted() {
        let candidate = candidate("1.1.0");
        let downloader = Arc::new(FakeDownloader {
            sums: sums_for(&candidate),
            ..FakeDownloader::default()
        });
        let store = Arc::new(FakeStore {
            save_error: true,
            ..FakeStore::default()
        });
        let result = DownloadUpdate::new(downloader.clone(), store).execute(
            &candidate,
            &|_| {},
            &CancellationToken::new(),
        );
        assert!(matches!(result, Err(UpdateError::Io(_))));
        assert_eq!(downloader.discarded.lock().unwrap().len(), 1);
    }

    fn load(
        stored: Option<PendingUpdate>,
        intact: bool,
    ) -> (Option<PendingUpdate>, Arc<FakeDownloader>, Arc<FakeStore>) {
        let downloader = Arc::new(FakeDownloader {
            intact,
            ..FakeDownloader::default()
        });
        let store = Arc::new(FakeStore {
            saved: Mutex::new(stored),
            ..FakeStore::default()
        });
        let result =
            LoadPendingUpdate::new(downloader.clone(), store.clone(), version("1.0.0")).execute();
        (result, downloader, store)
    }

    #[test]
    fn a_newer_intact_download_is_offered_again() {
        let (result, downloader, store) = load(Some(pending("1.1.0")), true);
        assert_eq!(result, Some(pending("1.1.0")));
        assert!(downloader.discarded.lock().unwrap().is_empty());
        assert!(!*store.cleared.lock().unwrap());
    }

    #[test]
    fn nothing_is_offered_without_a_record() {
        let (result, downloader, store) = load(None, true);
        assert_eq!(result, None);
        assert!(downloader.discarded.lock().unwrap().is_empty());
        assert!(!*store.cleared.lock().unwrap());
    }

    #[test]
    fn an_installed_or_damaged_download_is_forgotten() {
        for (stored, intact) in [(pending("1.0.0"), true), (pending("1.1.0"), false)] {
            let (result, downloader, store) = load(Some(stored.clone()), intact);
            assert_eq!(result, None);
            assert_eq!(*downloader.discarded.lock().unwrap(), [stored.archive_path]);
            assert!(*store.cleared.lock().unwrap());
        }
    }

    #[test]
    fn an_unreadable_record_offers_nothing() {
        let downloader = Arc::new(FakeDownloader::default());
        let store = Arc::new(FakeStore {
            load_error: true,
            ..FakeStore::default()
        });
        assert_eq!(
            LoadPendingUpdate::new(downloader, store, version("1.0.0")).execute(),
            None
        );
    }

    /// What an install test observes: the result, the use case, and the
    /// fakes it used.
    type Installed = (
        Result<(), UpdateError>,
        InstallUpdate,
        Arc<FakeInstaller>,
        Arc<FakeDownloader>,
        Arc<FakeStore>,
    );

    fn install(intact: bool, fail: Option<UpdateError>) -> Installed {
        let downloader = Arc::new(FakeDownloader {
            intact,
            ..FakeDownloader::default()
        });
        let installer = Arc::new(FakeInstaller {
            fail,
            ..FakeInstaller::default()
        });
        let store = Arc::new(FakeStore {
            saved: Mutex::new(Some(pending("1.1.0"))),
            ..FakeStore::default()
        });
        let use_case = InstallUpdate::new(downloader.clone(), installer.clone(), store.clone());
        let result = use_case.execute(&pending("1.1.0"));
        (result, use_case, installer, downloader, store)
    }

    #[test]
    fn installing_replaces_the_app_and_forgets_the_download() {
        let (result, use_case, installer, downloader, store) = install(true, None);
        assert_eq!(result, Ok(()));
        assert_eq!(
            *installer.installed.lock().unwrap(),
            [pending("1.1.0").archive_path]
        );
        assert_eq!(downloader.discarded.lock().unwrap().len(), 1);
        assert_eq!(*store.saved.lock().unwrap(), None);
        use_case.relaunch().unwrap();
        assert!(*installer.relaunched.lock().unwrap());
    }

    #[test]
    fn a_changed_archive_is_not_installed() {
        let (result, _, installer, downloader, store) = install(false, None);
        assert_eq!(result, Err(UpdateError::ChecksumMismatch));
        assert!(installer.installed.lock().unwrap().is_empty());
        assert_eq!(downloader.discarded.lock().unwrap().len(), 1);
        assert_eq!(*store.saved.lock().unwrap(), None);
    }

    #[test]
    fn a_failed_install_keeps_the_download_for_a_retry() {
        let denied = UpdateError::PermissionDenied("/Applications".into());
        let (result, _, _, downloader, store) = install(true, Some(denied.clone()));
        assert_eq!(result, Err(denied));
        assert!(downloader.discarded.lock().unwrap().is_empty());
        assert!(store.saved.lock().unwrap().is_some());
    }
}
