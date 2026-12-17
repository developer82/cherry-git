//! The status bar's repository and directory sizes.
//!
//! Thread ownership: the [`RepositorySizeController`] lives on the UI
//! thread. Sizes are measured on a dedicated worker thread, so walking a
//! large working directory (dependencies, build output) never delays git
//! work or the UI; results come back as futures run with the injected local
//! spawner. At most one measurement runs at a time: a new repository or a
//! settings change cancels the running one through its
//! [`CancellationToken`], and its late result is ignored. Measuring walks
//! every file, so reloads soon after a measurement share one later one.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

use cherry_git_application::{CancellationToken, LoadRepositorySize, SizeMetrics};
use cherry_git_domain::UserSettings;

use crate::bindings::apply_repository_size;
use crate::presenters::{
    sizes_calculating, sizes_failed, sizes_for_new_repository, sizes_measured,
};
use crate::repository_controller::LocalSpawner;
use crate::repository_worker::RepositoryWorker;
use crate::ui::MainWindow;
use crate::view_models::RepositorySizeViewModel;

/// How often the sizes are measured again while a repository is open, so
/// growing build output or dependencies show up.
pub(crate) const REFRESH_INTERVAL: Duration = Duration::from_secs(5 * 60);

/// How long after a measurement reloads wait for the next one. Commits,
/// fetches, and edits can reload the repository every few seconds.
pub(crate) const RELOAD_INTERVAL: Duration = Duration::from_secs(60);

/// The sizes the settings ask the status bar to show.
#[must_use]
pub(crate) fn shown_metrics(settings: &UserSettings) -> SizeMetrics {
    SizeMetrics {
        repository: settings.status_repository_size,
        directory: settings.status_directory_size,
    }
}

/// What is measured and shown. UI thread only.
struct Tracking {
    /// Working directory of the shown repository.
    root: Option<PathBuf>,
    /// Sizes turned on in the settings.
    metrics: SizeMetrics,
    view: RepositorySizeViewModel,
    /// Cancels the running measurement, if any.
    running: Option<CancellationToken>,
    /// Bumped whenever a running measurement becomes stale.
    generation: u64,
    /// A reload came while waiting after a measurement.
    reloaded: bool,
}

impl Tracking {
    /// Cancels the running measurement; its result will be ignored.
    fn cancel_running(&mut self) {
        if let Some(token) = self.running.take() {
            token.cancel();
        }
        self.generation += 1;
    }
}

/// UI-thread handle for the status bar sizes; see the module documentation.
pub(crate) struct RepositorySizeController {
    window: slint::Weak<MainWindow>,
    query: LoadRepositorySize,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    tracking: RefCell<Tracking>,
    /// Measures again every [`REFRESH_INTERVAL`] while there is something
    /// to measure.
    timer: slint::Timer,
    /// Runs for [`RELOAD_INTERVAL`] after each measurement.
    pause: slint::Timer,
}

impl RepositorySizeController {
    /// Creates the controller showing `metrics`; nothing is measured until
    /// a repository is shown.
    pub(crate) fn new(
        window: slint::Weak<MainWindow>,
        query: LoadRepositorySize,
        worker: Rc<RepositoryWorker>,
        spawn: LocalSpawner,
        metrics: SizeMetrics,
    ) -> Rc<Self> {
        Rc::new(Self {
            window,
            query,
            worker,
            spawn,
            tracking: RefCell::new(Tracking {
                root: None,
                metrics,
                view: RepositorySizeViewModel::default(),
                running: None,
                generation: 0,
                reloaded: false,
            }),
            timer: slint::Timer::default(),
            pause: slint::Timer::default(),
        })
    }

    /// Shows the sizes of the repository at `root` (or none) as not yet
    /// measured; [`Self::refresh`] measures them. Does nothing if it is
    /// already shown, so it can follow every render.
    pub(crate) fn show_repository(self: &Rc<Self>, root: Option<&Path>) {
        {
            let mut tracking = self.tracking.borrow_mut();
            if tracking.root.as_deref() == root {
                return;
            }
            tracking.cancel_running();
            tracking.reloaded = false;
            self.pause.stop();
            tracking.root = root.map(Path::to_owned);
            tracking.view = if root.is_some() {
                sizes_for_new_repository(tracking.metrics)
            } else {
                RepositorySizeViewModel::default()
            };
        }
        self.apply();
        self.update_timer();
    }

    /// Measures the shown sizes in the background (after the repository was
    /// opened or changed), keeping values already known until then. Within
    /// [`RELOAD_INTERVAL`] of the last measurement, waits for its end.
    pub(crate) fn refresh(self: &Rc<Self>) {
        if self.pause.running() {
            self.tracking.borrow_mut().reloaded = true;
        } else {
            self.measure();
        }
    }

    /// Holds back reloads for [`RELOAD_INTERVAL`]; one measurement follows
    /// if any came.
    fn start_pause(self: &Rc<Self>) {
        self.tracking.borrow_mut().reloaded = false;
        let weak: Weak<Self> = Rc::downgrade(self);
        self.pause
            .start(slint::TimerMode::SingleShot, RELOAD_INTERVAL, move || {
                if let Some(this) = weak.upgrade()
                    && this.tracking.borrow().reloaded
                {
                    this.measure();
                }
            });
    }

    /// Shows only `metrics` from now on: hides sizes turned off, measures
    /// those turned on.
    pub(crate) fn set_metrics(self: &Rc<Self>, metrics: SizeMetrics) {
        {
            let mut tracking = self.tracking.borrow_mut();
            if tracking.metrics == metrics {
                return;
            }
            tracking.cancel_running();
            tracking.metrics = metrics;
            if tracking.root.is_some() {
                sizes_calculating(&mut tracking.view, metrics);
            }
        }
        self.apply();
        self.update_timer();
        self.measure();
    }

    /// Cancels a running measurement and stops refreshing (at shutdown).
    pub(crate) fn finish(&self) {
        self.timer.stop();
        self.pause.stop();
        self.tracking.borrow_mut().cancel_running();
    }

    /// Starts measuring the shown sizes unless there is nothing to measure
    /// or a measurement already runs.
    fn measure(self: &Rc<Self>) {
        let (root, metrics, cancel, generation) = {
            let mut tracking = self.tracking.borrow_mut();
            let Some(root) = tracking.root.clone() else {
                return;
            };
            if tracking.metrics.is_empty() || tracking.running.is_some() {
                return;
            }
            tracking.generation += 1;
            let cancel = CancellationToken::new();
            tracking.running = Some(cancel.clone());
            let metrics = tracking.metrics;
            sizes_calculating(&mut tracking.view, metrics);
            (root, metrics, cancel, tracking.generation)
        };
        self.apply();
        let query = self.query.clone();
        let result = self
            .worker
            .run(move || query.execute(&root, metrics, &cancel));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await;
            {
                let mut tracking = this.tracking.borrow_mut();
                if tracking.generation != generation {
                    // Cancelled or replaced meanwhile.
                    return;
                }
                tracking.running = None;
                match result {
                    Some(Ok(size)) => sizes_measured(&mut tracking.view, size),
                    Some(Err(error)) if error.is_cancelled_measurement() => return,
                    Some(Err(error)) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "could not measure the repository size"
                        );
                        sizes_failed(&mut tracking.view, metrics);
                    }
                    None => sizes_failed(&mut tracking.view, metrics),
                }
            }
            this.apply();
            this.start_pause();
        }));
    }

    /// Runs the refresh timer while a repository with sizes to show is open.
    fn update_timer(self: &Rc<Self>) {
        let active = {
            let tracking = self.tracking.borrow();
            tracking.root.is_some() && !tracking.metrics.is_empty()
        };
        if !active {
            self.timer.stop();
        } else if !self.timer.running() {
            let weak: Weak<Self> = Rc::downgrade(self);
            self.timer
                .start(slint::TimerMode::Repeated, REFRESH_INTERVAL, move || {
                    if let Some(this) = weak.upgrade() {
                        this.measure();
                    }
                });
        }
    }

    fn apply(&self) {
        if let Some(window) = self.window.upgrade() {
            apply_repository_size(&window, &self.tracking.borrow().view);
        }
    }

    /// The sizes currently shown (for tests).
    #[cfg(test)]
    pub(crate) fn view(&self) -> RepositorySizeViewModel {
        self.tracking.borrow().view.clone()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::mpsc::{self, Receiver, Sender};
    use std::sync::{Arc, Mutex};

    use cherry_git_application::{DiskUsageError, RepositoryDiskUsage};
    use slint::ComponentHandle;

    use super::*;
    use crate::repository_controller::tests::immediate_spawner;
    use crate::repository_worker::tests::block_on;
    use crate::ui::{SizeMetricState, SizeUnit as SlintSizeUnit};
    use crate::view_models::{DisplaySize, SizeMetric, SizeUnit};

    const BOTH: SizeMetrics = SizeMetrics {
        repository: true,
        directory: true,
    };

    /// Fake disk usage with settable sizes, recording measurements and the
    /// thread they ran on. With a gate, each measurement waits for a
    /// message first.
    #[derive(Default)]
    pub(crate) struct FakeDiskUsage {
        pub git_bytes: Mutex<u64>,
        pub directory_bytes: Mutex<u64>,
        pub fail: bool,
        calls: Mutex<Vec<String>>,
        threads: Mutex<Vec<Option<String>>>,
        gate: Mutex<Option<Receiver<()>>>,
        cancelled: Mutex<Vec<bool>>,
    }

    impl FakeDiskUsage {
        pub(crate) fn with_sizes(git_bytes: u64, directory_bytes: u64) -> Self {
            let fake = Self::default();
            *fake.git_bytes.lock().unwrap() = git_bytes;
            *fake.directory_bytes.lock().unwrap() = directory_bytes;
            fake
        }

        pub(crate) fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }

        /// Makes each measurement wait for a message on the returned sender.
        fn gated(&self) -> Sender<()> {
            let (sender, receiver) = mpsc::channel();
            *self.gate.lock().unwrap() = Some(receiver);
            sender
        }

        fn measure(
            &self,
            kind: &str,
            root: &Path,
            cancel: &CancellationToken,
            bytes: &Mutex<u64>,
        ) -> Result<u64, DiskUsageError> {
            if let Some(gate) = self.gate.lock().unwrap().as_ref() {
                gate.recv().unwrap();
            }
            self.threads
                .lock()
                .unwrap()
                .push(std::thread::current().name().map(str::to_owned));
            self.cancelled.lock().unwrap().push(cancel.is_cancelled());
            if cancel.is_cancelled() {
                return Err(DiskUsageError::Cancelled);
            }
            if self.fail {
                return Err(DiskUsageError::Io("denied".into()));
            }
            self.calls
                .lock()
                .unwrap()
                .push(format!("{kind} {}", root.display()));
            Ok(*bytes.lock().unwrap())
        }
    }

    impl RepositoryDiskUsage for FakeDiskUsage {
        fn git_dir_size(
            &self,
            root: &Path,
            cancel: &CancellationToken,
        ) -> Result<u64, DiskUsageError> {
            self.measure("git", root, cancel, &self.git_bytes)
        }

        fn directory_size(
            &self,
            root: &Path,
            cancel: &CancellationToken,
        ) -> Result<u64, DiskUsageError> {
            self.measure("directory", root, cancel, &self.directory_bytes)
        }
    }

    fn window() -> MainWindow {
        i_slint_backend_testing::init_no_event_loop();
        MainWindow::new().unwrap()
    }

    fn controller_with(
        window: &MainWindow,
        disk: &Arc<FakeDiskUsage>,
        worker: Rc<RepositoryWorker>,
        spawn: LocalSpawner,
        metrics: SizeMetrics,
    ) -> Rc<RepositorySizeController> {
        RepositorySizeController::new(
            window.as_weak(),
            LoadRepositorySize::new(Arc::clone(disk) as _),
            worker,
            spawn,
            metrics,
        )
    }

    fn controller(
        window: &MainWindow,
        disk: &Arc<FakeDiskUsage>,
        metrics: SizeMetrics,
    ) -> Rc<RepositorySizeController> {
        controller_with(
            window,
            disk,
            Rc::new(RepositoryWorker::inline()),
            immediate_spawner(),
            metrics,
        )
    }

    fn known(value: &str, unit: SizeUnit) -> SizeMetric {
        SizeMetric::Known(DisplaySize {
            value: value.into(),
            unit,
        })
    }

    /// A future kept by [`deferred_spawner`].
    type PendingFuture = Pin<Box<dyn Future<Output = ()>>>;

    /// A spawner keeping futures to be polled later by the test.
    fn deferred_spawner() -> (LocalSpawner, Rc<RefCell<Vec<PendingFuture>>>) {
        let pending = Rc::new(RefCell::new(Vec::new()));
        let kept = Rc::clone(&pending);
        let spawn: LocalSpawner = Rc::new(move |future| kept.borrow_mut().push(future));
        (spawn, pending)
    }

    #[test]
    fn shown_metrics_follow_the_settings() {
        assert_eq!(shown_metrics(&UserSettings::default()), BOTH);
        let settings = UserSettings::default().with_status_directory_size(false);
        assert_eq!(
            shown_metrics(&settings),
            SizeMetrics {
                repository: true,
                directory: false
            }
        );
    }

    #[test]
    fn showing_a_repository_measures_and_shows_both_sizes() {
        let window = window();
        let disk = Arc::new(FakeDiskUsage::with_sizes(
            42 * 1024 * 1024,
            3 * 1024_u64.pow(3),
        ));
        let sizes = controller(&window, &disk, BOTH);
        sizes.show_repository(Some(Path::new("/repo")));
        sizes.refresh();
        assert_eq!(disk.calls(), ["git /repo", "directory /repo"]);
        let repository = window.get_status_repository_size();
        assert_eq!(repository.state, SizeMetricState::Known);
        assert_eq!(repository.size, "42");
        assert_eq!(repository.unit, SlintSizeUnit::Megabytes);
        let directory = window.get_status_directory_size();
        assert_eq!(directory.size, "3.0");
        assert_eq!(directory.unit, SlintSizeUnit::Gigabytes);
        assert!(sizes.timer.running());
    }

    #[test]
    fn showing_the_same_repository_keeps_its_sizes() {
        let window = window();
        let disk = Arc::new(FakeDiskUsage::with_sizes(1, 2));
        let sizes = controller(&window, &disk, BOTH);
        sizes.show_repository(Some(Path::new("/repo")));
        assert!(disk.calls().is_empty(), "showing alone does not measure");
        assert_eq!(sizes.view().repository, SizeMetric::Calculating);
        sizes.refresh();
        sizes.show_repository(Some(Path::new("/repo")));
        assert_eq!(disk.calls().len(), 2);
        assert_eq!(sizes.view().repository, known("1", SizeUnit::Bytes));
        // Reloads soon after wait, and share one measurement.
        *disk.git_bytes.lock().unwrap() = 2048;
        sizes.refresh();
        sizes.refresh();
        assert_eq!(disk.calls().len(), 2);
        i_slint_backend_testing::mock_elapsed_time(RELOAD_INTERVAL + Duration::from_millis(1));
        assert_eq!(disk.calls().len(), 4);
        assert_eq!(sizes.view().repository, known("2.0", SizeUnit::Kilobytes));
    }

    #[test]
    fn without_a_reload_the_pause_ends_quietly() {
        let window = window();
        let disk = Arc::new(FakeDiskUsage::with_sizes(1, 2));
        let sizes = controller(&window, &disk, BOTH);
        sizes.show_repository(Some(Path::new("/repo")));
        sizes.refresh();
        i_slint_backend_testing::mock_elapsed_time(RELOAD_INTERVAL + Duration::from_millis(1));
        assert_eq!(disk.calls().len(), 2);
        // The next reload does not wait.
        sizes.refresh();
        assert_eq!(disk.calls().len(), 4);
        // Nor does another repository.
        sizes.show_repository(Some(Path::new("/other")));
        sizes.refresh();
        assert_eq!(disk.calls().len(), 6);
    }

    #[test]
    fn no_repository_hides_the_sizes_and_stops_refreshing() {
        let window = window();
        let disk = Arc::new(FakeDiskUsage::with_sizes(1, 2));
        let sizes = controller(&window, &disk, BOTH);
        sizes.show_repository(Some(Path::new("/repo")));
        sizes.refresh();
        sizes.show_repository(None);
        assert_eq!(sizes.view(), RepositorySizeViewModel::default());
        assert!(!sizes.timer.running());
        sizes.refresh();
        assert_eq!(disk.calls().len(), 2);
    }

    #[test]
    fn hidden_sizes_are_not_measured() {
        let window = window();
        let disk = Arc::new(FakeDiskUsage::with_sizes(1, 2));
        let sizes = controller(&window, &disk, SizeMetrics::default());
        sizes.show_repository(Some(Path::new("/repo")));
        sizes.refresh();
        assert!(disk.calls().is_empty());
        assert_eq!(
            window.get_status_repository_size().state,
            SizeMetricState::Hidden
        );
        assert_eq!(
            window.get_status_directory_size().state,
            SizeMetricState::Hidden
        );
        assert!(!sizes.timer.running());
    }

    #[test]
    fn turning_sizes_on_and_off_measures_and_hides_them() {
        let window = window();
        let disk = Arc::new(FakeDiskUsage::with_sizes(1024, 2048));
        let sizes = controller(&window, &disk, SizeMetrics::default());
        sizes.show_repository(Some(Path::new("/repo")));
        sizes.refresh();
        let only_directory = SizeMetrics {
            repository: false,
            directory: true,
        };
        sizes.set_metrics(only_directory);
        assert_eq!(disk.calls(), ["directory /repo"]);
        assert_eq!(sizes.view().repository, SizeMetric::Hidden);
        assert_eq!(sizes.view().directory, known("2.0", SizeUnit::Kilobytes));
        assert!(sizes.timer.running());
        // The same choice again changes nothing.
        sizes.set_metrics(only_directory);
        assert_eq!(disk.calls().len(), 1);

        sizes.set_metrics(SizeMetrics::default());
        assert_eq!(sizes.view(), RepositorySizeViewModel::default());
        assert!(!sizes.timer.running());
    }

    #[test]
    fn changing_metrics_without_a_repository_shows_nothing() {
        let window = window();
        let disk = Arc::new(FakeDiskUsage::with_sizes(1, 2));
        let sizes = controller(&window, &disk, SizeMetrics::default());
        sizes.set_metrics(BOTH);
        assert_eq!(sizes.view(), RepositorySizeViewModel::default());
        assert!(disk.calls().is_empty());
        assert!(!sizes.timer.running());
    }

    #[test]
    fn failed_measurements_show_unavailable() {
        let window = window();
        let disk = Arc::new(FakeDiskUsage {
            fail: true,
            ..FakeDiskUsage::default()
        });
        let sizes = controller(&window, &disk, BOTH);
        sizes.show_repository(Some(Path::new("/repo")));
        sizes.refresh();
        assert_eq!(
            window.get_status_repository_size().state,
            SizeMetricState::Unavailable
        );
        assert_eq!(
            window.get_status_directory_size().state,
            SizeMetricState::Unavailable
        );
    }

    #[test]
    fn a_stopped_worker_shows_unavailable() {
        let window = window();
        let disk = Arc::new(FakeDiskUsage::with_sizes(1, 2));
        let worker = Rc::new(RepositoryWorker::spawn_pool("stopped", 1).unwrap());
        worker.finish();
        let (spawn, pending) = deferred_spawner();
        let sizes = controller_with(&window, &disk, worker, spawn, BOTH);
        sizes.show_repository(Some(Path::new("/repo")));
        sizes.refresh();
        for future in pending.borrow_mut().drain(..) {
            block_on(future);
        }
        assert_eq!(sizes.view().directory, SizeMetric::Unavailable);
    }

    #[test]
    fn measuring_runs_on_the_worker_and_leaves_the_ui_thread_free() {
        let window = window();
        let disk = Arc::new(FakeDiskUsage::with_sizes(10, 20));
        let release = disk.gated();
        let worker = Rc::new(RepositoryWorker::spawn_pool("disk-usage-worker", 1).unwrap());
        let (spawn, pending) = deferred_spawner();
        let sizes = controller_with(&window, &disk, Rc::clone(&worker), spawn, BOTH);

        // Returns at once although the measurement is blocked.
        sizes.show_repository(Some(Path::new("/repo")));
        sizes.refresh();
        assert_eq!(
            window.get_status_repository_size().state,
            SizeMetricState::Calculating
        );
        // A second request while one runs does not queue another.
        sizes.refresh();
        assert_eq!(pending.borrow().len(), 1);

        release.send(()).unwrap();
        release.send(()).unwrap();
        for future in pending.borrow_mut().drain(..) {
            block_on(future);
        }
        assert_eq!(sizes.view().repository, known("10", SizeUnit::Bytes));
        assert_eq!(
            *disk.threads.lock().unwrap(),
            [
                Some("disk-usage-worker".to_owned()),
                Some("disk-usage-worker".to_owned())
            ]
        );
        worker.finish();
    }

    #[test]
    fn switching_repositories_cancels_and_ignores_the_old_measurement() {
        let window = window();
        let disk = Arc::new(FakeDiskUsage::with_sizes(10, 20));
        let release = disk.gated();
        let worker = Rc::new(RepositoryWorker::spawn_pool("disk-usage-worker", 1).unwrap());
        let (spawn, pending) = deferred_spawner();
        let sizes = controller_with(&window, &disk, Rc::clone(&worker), spawn, BOTH);

        sizes.show_repository(Some(Path::new("/old")));
        sizes.refresh();
        sizes.show_repository(Some(Path::new("/new")));
        sizes.refresh();
        assert_eq!(pending.borrow().len(), 2);
        // The old walk sees its cancellation; the new one runs both sizes.
        for _ in 0..3 {
            release.send(()).unwrap();
        }
        for future in pending.borrow_mut().drain(..) {
            block_on(future);
        }
        assert_eq!(disk.calls(), ["git /new", "directory /new"]);
        assert!(disk.cancelled.lock().unwrap()[0]);
        assert_eq!(sizes.view().directory, known("20", SizeUnit::Bytes));
        worker.finish();
    }

    #[test]
    fn finishing_cancels_the_running_measurement() {
        let window = window();
        let disk = Arc::new(FakeDiskUsage::with_sizes(10, 20));
        let release = disk.gated();
        let worker = Rc::new(RepositoryWorker::spawn_pool("disk-usage-worker", 1).unwrap());
        let (spawn, pending) = deferred_spawner();
        let sizes = controller_with(&window, &disk, Rc::clone(&worker), spawn, BOTH);
        sizes.show_repository(Some(Path::new("/repo")));
        sizes.refresh();
        sizes.finish();
        assert!(!sizes.timer.running());
        release.send(()).unwrap();
        for future in pending.borrow_mut().drain(..) {
            block_on(future);
        }
        assert_eq!(*disk.cancelled.lock().unwrap(), [true]);
        assert!(disk.calls().is_empty());
        worker.finish();
    }

    #[test]
    fn the_timer_measures_again_periodically() {
        let window = window();
        let disk = Arc::new(FakeDiskUsage::with_sizes(1, 2));
        let sizes = controller(&window, &disk, BOTH);
        sizes.show_repository(Some(Path::new("/repo")));
        sizes.refresh();
        assert_eq!(disk.calls().len(), 2);
        *disk.directory_bytes.lock().unwrap() = 5 * 1024;
        i_slint_backend_testing::mock_elapsed_time(REFRESH_INTERVAL + Duration::from_millis(1));
        slint::platform::update_timers_and_animations();
        assert_eq!(disk.calls().len(), 4);
        assert_eq!(sizes.view().directory, known("5.0", SizeUnit::Kilobytes));
    }
}
