use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Mutex;

use cherry_git_application::{
    DownloadProgress, PendingUpdateStore, ReleaseFeed, UpdateDownloader, UpdateInstaller,
};
use cherry_git_domain::{
    AppVersion, CHECKSUMS_ASSET_NAME, PendingUpdate, Release, ReleaseAsset, UpdateArch, UpdateOs,
    UpdateTarget, asset_name, encode_sha256,
};

use slint::ComponentHandle;

use super::*;
use crate::repository_controller::tests::immediate_spawner;
use crate::ui::UpdateIndicator as SlintUpdateIndicator;
use crate::view_models::ToastMessage;

const TARGET: UpdateTarget = UpdateTarget {
    os: UpdateOs::Linux,
    arch: UpdateArch::X86_64,
};
const SHA: [u8; 32] = [9; 32];

fn version(text: &str) -> AppVersion {
    AppVersion::parse(text).unwrap()
}

fn release(tag: &str, prerelease: bool) -> Release {
    let version = version(tag);
    let asset = |name: String| ReleaseAsset {
        download_url: format!("https://example.com/{name}"),
        name,
        size: 10,
    };
    Release {
        assets: vec![
            asset(asset_name(&version, TARGET)),
            asset(CHECKSUMS_ASSET_NAME.to_owned()),
        ],
        version,
        prerelease,
    }
}

impl Default for World {
    fn default() -> Self {
        Self {
            releases: Mutex::new(Ok(Vec::new())),
            download_error: Mutex::default(),
            install_error: Mutex::default(),
            pending: Mutex::default(),
            installed: Mutex::default(),
            checks: Mutex::default(),
        }
    }
}

/// Shared state of the fake ports.
struct World {
    releases: Mutex<Result<Vec<Release>, UpdateError>>,
    download_error: Mutex<Option<UpdateError>>,
    install_error: Mutex<Option<UpdateError>>,
    pending: Mutex<Option<PendingUpdate>>,
    installed: Mutex<Vec<PathBuf>>,
    checks: Mutex<u32>,
}

struct Feed(Arc<World>);
impl ReleaseFeed for Feed {
    fn releases(&self) -> Result<Vec<Release>, UpdateError> {
        *self.0.checks.lock().unwrap() += 1;
        self.0.releases.lock().unwrap().clone()
    }
}

struct Downloader(Arc<World>);
impl UpdateDownloader for Downloader {
    fn fetch_text(&self, _url: &str) -> Result<String, UpdateError> {
        let name = asset_name(&version("1.1.0"), TARGET);
        let beta = asset_name(&version("1.2.0-beta.1"), TARGET);
        Ok(format!(
            "{sha}  {name}\n{sha}  {beta}\n",
            sha = encode_sha256(&SHA)
        ))
    }
    fn download(
        &self,
        _url: &str,
        file_name: &str,
        _expected: &[u8; 32],
        progress: &dyn Fn(DownloadProgress),
        _cancel: &CancellationToken,
    ) -> Result<PathBuf, UpdateError> {
        progress(DownloadProgress {
            downloaded: 3,
            total: Some(4),
        });
        match self.0.download_error.lock().unwrap().clone() {
            Some(error) => Err(error),
            None => Ok(PathBuf::from("/updates").join(file_name)),
        }
    }
    fn is_intact(&self, _path: &Path, sha256: &[u8; 32]) -> bool {
        *sha256 == SHA
    }
    fn discard(&self, _path: &Path) {}
}

struct Installer(Arc<World>);
impl UpdateInstaller for Installer {
    fn target(&self) -> Option<UpdateTarget> {
        Some(TARGET)
    }
    fn install(&self, archive: &Path) -> Result<(), UpdateError> {
        if let Some(error) = self.0.install_error.lock().unwrap().clone() {
            return Err(error);
        }
        self.0.installed.lock().unwrap().push(archive.to_owned());
        Ok(())
    }
    fn relaunch(&self) -> Result<(), UpdateError> {
        Ok(())
    }
}

struct Store(Arc<World>);
impl PendingUpdateStore for Store {
    fn load(&self) -> Result<Option<PendingUpdate>, UpdateError> {
        Ok(self.0.pending.lock().unwrap().clone())
    }
    fn save(&self, update: &PendingUpdate) -> Result<(), UpdateError> {
        *self.0.pending.lock().unwrap() = Some(update.clone());
        Ok(())
    }
    fn clear(&self) -> Result<(), UpdateError> {
        *self.0.pending.lock().unwrap() = None;
        Ok(())
    }
}

fn services(world: &Arc<World>) -> UpdateServices {
    let feed = Arc::new(Feed(Arc::clone(world)));
    let downloader = Arc::new(Downloader(Arc::clone(world)));
    let installer = Arc::new(Installer(Arc::clone(world)));
    let store = Arc::new(Store(Arc::clone(world)));
    UpdateServices {
        check: CheckForUpdates::new(feed, installer.clone(), version("1.0.0")),
        download: DownloadUpdate::new(downloader.clone(), store.clone()),
        load_pending: LoadPendingUpdate::new(downloader.clone(), store.clone(), version("1.0.0")),
        install: InstallUpdate::new(downloader, installer, store),
        current_version: "1.0.0".into(),
    }
}

struct Harness {
    window: MainWindow,
    world: Arc<World>,
    toasts: Rc<ToastController>,
    updates: Rc<UpdateController>,
}

fn harness_with(spawn: LocalSpawner, include_beta: bool) -> Harness {
    i_slint_backend_testing::init_no_event_loop();
    let window = MainWindow::new().unwrap();
    let world = Arc::new(World {
        releases: Mutex::new(Ok(vec![release("1.1.0", false)])),
        ..World::default()
    });
    let toasts = ToastController::new(&window);
    let updates = UpdateController::new(
        window.as_weak(),
        services(&world),
        Rc::clone(&toasts),
        Rc::new(RepositoryWorker::inline()),
        spawn,
        include_beta,
    );
    Harness {
        window,
        world,
        toasts,
        updates,
    }
}

fn harness() -> Harness {
    harness_with(immediate_spawner(), false)
}

impl Harness {
    fn toast_messages(&self) -> Vec<(ToastMessage, String)> {
        self.toasts
            .toasts()
            .into_iter()
            .map(|toast| (toast.message, toast.arg))
            .collect()
    }

    fn indicator(&self) -> SlintUpdateIndicator {
        self.window.get_update_indicator()
    }
}

type PendingFuture = Pin<Box<dyn std::future::Future<Output = ()>>>;

/// A spawner keeping futures for the test to run later.
fn deferred_spawner() -> (LocalSpawner, Rc<RefCell<Vec<PendingFuture>>>) {
    let pending = Rc::new(RefCell::new(Vec::new()));
    let kept = Rc::clone(&pending);
    let spawn: LocalSpawner = Rc::new(move |future| kept.borrow_mut().push(future));
    (spawn, pending)
}

fn run_all(pending: &Rc<RefCell<Vec<PendingFuture>>>) {
    let futures = std::mem::take(&mut *pending.borrow_mut());
    for future in futures {
        immediate_spawner()(future);
    }
}

#[test]
fn a_manual_check_shows_its_progress_then_the_update() {
    let (spawn, pending) = deferred_spawner();
    let h = harness_with(spawn, false);
    h.updates.check(true);
    assert_eq!(h.indicator(), SlintUpdateIndicator::Checking);
    run_all(&pending);
    assert_eq!(h.indicator(), SlintUpdateIndicator::Available);
    assert_eq!(h.window.get_update_version(), "1.1.0");
    assert!(h.toast_messages().is_empty());
}

#[test]
fn a_manual_check_without_news_says_so() {
    let h = harness();
    *h.world.releases.lock().unwrap() = Ok(vec![release("1.0.0", false)]);
    h.updates.check(true);
    assert_eq!(h.indicator(), SlintUpdateIndicator::Hidden);
    assert_eq!(
        h.toast_messages(),
        [(ToastMessage::AppUpToDate, "1.0.0".to_owned())]
    );
}

#[test]
fn failed_checks_are_shown_only_when_asked_for() {
    let h = harness();
    *h.world.releases.lock().unwrap() = Err(UpdateError::Unreachable("offline".into()));
    h.updates.check(false);
    assert!(h.toast_messages().is_empty());
    h.updates.check(true);
    assert_eq!(
        h.toast_messages(),
        [(ToastMessage::UpdateCheckFailed, String::new())]
    );
    assert_eq!(h.indicator(), SlintUpdateIndicator::Hidden);
}

#[test]
fn automatic_checks_are_quiet_until_they_find_something() {
    let (spawn, pending) = deferred_spawner();
    let h = harness_with(spawn, false);
    h.updates.check(false);
    assert_eq!(h.indicator(), SlintUpdateIndicator::Hidden);
    run_all(&pending);
    assert_eq!(h.indicator(), SlintUpdateIndicator::Available);
}

#[test]
fn turning_on_beta_checks_again_for_prereleases() {
    let h = harness();
    *h.world.releases.lock().unwrap() = Ok(vec![release("1.2.0-beta.1", true)]);
    h.updates.check(false);
    assert_eq!(h.indicator(), SlintUpdateIndicator::Hidden);
    h.updates.set_include_beta(true);
    assert_eq!(h.indicator(), SlintUpdateIndicator::Available);
    assert_eq!(h.window.get_update_version(), "1.2.0-beta.1");
    h.updates.set_include_beta(true);
    assert_eq!(
        *h.world.checks.lock().unwrap(),
        2,
        "no check when unchanged"
    );
}

#[test]
fn downloading_shows_progress_then_update_now() {
    let (spawn, pending) = deferred_spawner();
    let h = harness_with(spawn, false);
    h.updates.check(true);
    run_all(&pending);
    h.updates.download();
    assert_eq!(h.indicator(), SlintUpdateIndicator::Downloading);
    assert_eq!(h.window.get_update_percent(), 0);
    h.updates.show_progress();
    assert_eq!(h.window.get_update_percent(), 75);
    run_all(&pending);
    assert_eq!(h.indicator(), SlintUpdateIndicator::Ready);
    assert!(h.world.pending.lock().unwrap().is_some(), "remembered");
}

#[test]
fn a_failed_download_can_be_retried() {
    let h = harness();
    h.updates.check(false);
    *h.world.download_error.lock().unwrap() = Some(UpdateError::ChecksumMismatch);
    h.updates.download();
    assert_eq!(h.indicator(), SlintUpdateIndicator::Available);
    assert_eq!(
        h.toast_messages(),
        [(ToastMessage::UpdateDownloadFailed, String::new())]
    );
}

#[test]
fn a_download_from_an_earlier_session_is_offered_at_start() {
    let h = harness();
    *h.world.pending.lock().unwrap() = Some(PendingUpdate {
        version: version("1.1.0"),
        archive_path: PathBuf::from("/updates/a"),
        sha256: SHA,
    });
    h.updates.start(FIRST_CHECK_DELAY, CHECK_INTERVAL);
    assert_eq!(h.indicator(), SlintUpdateIndicator::Ready);
    assert_eq!(h.window.get_update_version(), "1.1.0");
    assert!(h.updates.check_timer.running());
    h.updates.finish();
    assert!(!h.updates.check_timer.running());
}

#[test]
fn the_first_check_runs_after_the_delay_then_repeats() {
    let h = harness();
    h.updates.start(FIRST_CHECK_DELAY, CHECK_INTERVAL);
    assert_eq!(*h.world.checks.lock().unwrap(), 0);
    i_slint_backend_testing::mock_elapsed_time(FIRST_CHECK_DELAY + Duration::from_millis(1));
    slint::platform::update_timers_and_animations();
    assert_eq!(*h.world.checks.lock().unwrap(), 1);
    assert_eq!(h.indicator(), SlintUpdateIndicator::Available);
    assert!(h.updates.check_timer.running(), "repeats daily");
}

#[test]
fn installing_closes_the_window_for_a_restart() {
    let h = harness();
    h.updates.check(false);
    h.updates.download();
    h.updates.install();
    assert_eq!(h.world.installed.lock().unwrap().len(), 1);
    assert!(h.updates.relaunch_requested());
    assert!(h.world.pending.lock().unwrap().is_none(), "forgotten");
}

#[test]
fn a_failed_install_can_be_retried() {
    let h = harness();
    h.updates.check(false);
    h.updates.download();
    *h.world.install_error.lock().unwrap() =
        Some(UpdateError::PermissionDenied("/Applications".into()));
    h.updates.install();
    assert!(!h.updates.relaunch_requested());
    assert_eq!(h.indicator(), SlintUpdateIndicator::Ready);
    assert_eq!(
        h.toast_messages(),
        [(
            ToastMessage::UpdateInstallFailed,
            "/Applications".to_owned()
        )]
    );
}

#[test]
fn nothing_happens_without_an_update() {
    let h = harness();
    h.updates.download();
    h.updates.install();
    assert_eq!(h.updates.phase(), UpdatePhase::Idle);
    assert_eq!(h.indicator(), SlintUpdateIndicator::Hidden);
}

// ── Rendered title bar ──────────────────────────────────────────────────

/// Advances Slint's mock clock and runs pending timers and animations.
fn advance(millis: u64) {
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(millis));
    slint::platform::update_timers_and_animations();
}

fn shown(window: &MainWindow, label: &str) -> bool {
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
        .next()
        .is_some()
}

#[test]
fn the_title_bar_status_fades_through_its_states() {
    let h = harness();
    h.window.show().unwrap();
    h.window
        .set_update_indicator(SlintUpdateIndicator::Checking);
    advance(10);
    assert!(shown(&h.window, "Checking for updates…"));

    h.window
        .set_update_indicator(SlintUpdateIndicator::Available);
    advance(100);
    assert!(
        shown(&h.window, "Checking for updates…"),
        "fading out first"
    );
    advance(250);
    assert!(!shown(&h.window, "Checking for updates…"));
    assert!(shown(&h.window, "Update"));

    h.window.set_update_indicator(SlintUpdateIndicator::Hidden);
    advance(100);
    assert!(shown(&h.window, "Update"), "kept while fading out");
    advance(250);
    assert!(
        !shown(&h.window, "Update"),
        "removed once hidden, so it leaves the accessibility tree"
    );
}

#[test]
fn the_title_bar_buttons_download_and_install() {
    let h = harness();
    h.window.show().unwrap();
    let downloads = Rc::new(Cell::new(0));
    let installs = Rc::new(Cell::new(0));
    let counted = Rc::clone(&downloads);
    h.window
        .on_update_download_requested(move || counted.set(counted.get() + 1));
    let counted = Rc::clone(&installs);
    h.window
        .on_update_install_requested(move || counted.set(counted.get() + 1));

    h.window
        .set_update_indicator(SlintUpdateIndicator::Available);
    advance(10);
    let update =
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(&h.window, "Update")
            .next()
            .unwrap();
    update.invoke_accessible_default_action();
    assert_eq!(downloads.get(), 1);

    h.window.set_update_indicator(SlintUpdateIndicator::Ready);
    // The change starts the fade-out; the next state shows once it ends.
    advance(10);
    advance(300);
    let update_now =
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(&h.window, "Update Now")
            .next()
            .unwrap();
    update_now.invoke_accessible_default_action();
    assert_eq!(installs.get(), 1);
}

#[test]
fn the_download_shows_its_percentage() {
    let h = harness();
    h.window.show().unwrap();
    h.window
        .set_update_indicator(SlintUpdateIndicator::Downloading);
    h.window.set_update_percent(42);
    advance(10);
    assert!(shown(&h.window, "Downloading update… 42%"));
}

#[test]
fn the_help_menu_opens_about_and_checks_for_updates() {
    let h = harness();
    h.window.show().unwrap();
    let checks = Rc::new(Cell::new(0));
    let counted = Rc::clone(&checks);
    h.window
        .on_check_for_updates_requested(move || counted.set(counted.get() + 1));
    let open_help = || {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(&h.window, "Help")
            .next()
            .expect("Help menu in the title bar")
            .invoke_accessible_default_action();
        advance(10);
    };
    let pick = |label: &str| {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(&h.window, label)
            .find(|row| {
                row.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Button)
            })
            .unwrap_or_else(|| panic!("menu row {label:?}"))
            .invoke_accessible_default_action();
    };

    open_help();
    pick("Check for updates…");
    assert_eq!(checks.get(), 1);
    assert!(!h.window.get_about_open());

    open_help();
    pick("About Cherry Git");
    assert!(h.window.get_about_open());
}
