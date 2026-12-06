//! Application updates: checking for a newer release, downloading it, and
//! installing it (see `docs/decisions/0030-auto-updates.md`).
//!
//! Checks run shortly after launch and then once a day, quietly; a check
//! the user asks for (Help ▸ Check for updates) shows its progress and its
//! outcome. An update downloaded but not installed is offered again
//! ("Update Now") after a restart. [`UpdatePhase`] holds the rules.
//!
//! Thread ownership: the controller, its timers, and its phase live on the
//! UI thread. Network and file work runs on the update worker; download
//! progress crosses threads through an atomic the progress timer reads, so
//! no UI state is touched off the UI thread.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use cherry_git_application::{
    CancellationToken, CheckForUpdates, DownloadUpdate, InstallUpdate, LoadPendingUpdate,
    UpdateError, UpdatePhase,
};

use crate::bindings::{apply_about_update, apply_update_status};
use crate::presenters::{
    CheckOutcome, check_failed_toast, download_failed_toast, install_failed_toast,
    present_about_update, present_update_status, up_to_date_toast,
};
use crate::repository_controller::LocalSpawner;
use crate::repository_worker::RepositoryWorker;
use crate::toast_controller::ToastController;
use crate::ui::MainWindow;

/// Wait after launch before the first automatic check, so it does not
/// compete with opening the repository.
pub(crate) const FIRST_CHECK_DELAY: Duration = Duration::from_secs(10);

/// Time between automatic checks.
pub(crate) const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);

/// How often the download percentage is read while downloading.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

/// The update use cases the GUI runs (all on the update worker).
#[derive(Clone)]
pub struct UpdateServices {
    /// Finds a newer release.
    pub check: CheckForUpdates,
    /// Downloads and verifies a release.
    pub download: DownloadUpdate,
    /// Finds an update downloaded in an earlier session.
    pub load_pending: LoadPendingUpdate,
    /// Installs a downloaded update.
    pub install: InstallUpdate,
    /// The running version, shown when a check finds nothing newer.
    pub current_version: String,
}

/// UI-thread owner of the update workflow; see the module documentation.
pub(crate) struct UpdateController {
    window: slint::Weak<MainWindow>,
    services: UpdateServices,
    toasts: Rc<ToastController>,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    phase: RefCell<UpdatePhase>,
    /// How the last check ended (shown in the About dialog).
    outcome: Cell<CheckOutcome>,
    include_beta: Cell<bool>,
    /// Repeats the automatic check.
    check_timer: slint::Timer,
    /// Reads the download percentage while downloading.
    progress_timer: slint::Timer,
    /// Download percentage, written by the worker.
    progress: Arc<AtomicU8>,
    /// Stops the running download (when the window closes).
    cancel: RefCell<Option<CancellationToken>>,
    /// Set once an update is installed: the app restarts after closing.
    relaunch: Cell<bool>,
    this: Weak<Self>,
}

impl UpdateController {
    pub(crate) fn new(
        window: slint::Weak<MainWindow>,
        services: UpdateServices,
        toasts: Rc<ToastController>,
        worker: Rc<RepositoryWorker>,
        spawn: LocalSpawner,
        include_beta: bool,
    ) -> Rc<Self> {
        Rc::new_cyclic(|this| Self {
            window,
            services,
            toasts,
            worker,
            spawn,
            phase: RefCell::default(),
            outcome: Cell::new(CheckOutcome::None),
            include_beta: Cell::new(include_beta),
            check_timer: slint::Timer::default(),
            progress_timer: slint::Timer::default(),
            progress: Arc::new(AtomicU8::new(0)),
            cancel: RefCell::default(),
            relaunch: Cell::new(false),
            this: this.clone(),
        })
    }

    /// Offers an update downloaded in an earlier session, then checks
    /// after `first_delay` and every `interval`.
    pub(crate) fn start(&self, first_delay: Duration, interval: Duration) {
        let load = self.services.load_pending.clone();
        let result = self.worker.run(move || load.execute());
        let this = self.this.clone();
        (self.spawn)(Box::pin(async move {
            let Some(this) = this.upgrade() else { return };
            if let Some(Some(pending)) = result.await {
                this.phase.borrow_mut().restore(pending);
                this.apply();
            }
        }));
        let weak = self.this.clone();
        self.check_timer
            .start(slint::TimerMode::SingleShot, first_delay, move || {
                let Some(this) = weak.upgrade() else { return };
                this.check(false);
                let again = this.this.clone();
                this.check_timer
                    .start(slint::TimerMode::Repeated, interval, move || {
                        if let Some(this) = again.upgrade() {
                            this.check(false);
                        }
                    });
            });
    }

    /// Whether update checks also offer prerelease versions (the user's
    /// setting). Turning it on checks again quietly.
    pub(crate) fn set_include_beta(&self, include_beta: bool) {
        let turned_on = include_beta && !self.include_beta.get();
        self.include_beta.set(include_beta);
        if turned_on {
            self.check(false);
        }
    }

    /// Looks for a newer release. A `manual` check shows its progress and
    /// tells the user when there is nothing new or the check failed.
    pub(crate) fn check(&self, manual: bool) {
        if !self.phase.borrow_mut().start_check(manual) {
            return;
        }
        self.outcome.set(CheckOutcome::None);
        self.apply();
        let check = self.services.check.clone();
        let include_beta = self.include_beta.get();
        let result = self.worker.run(move || check.execute(include_beta));
        let this = self.this.clone();
        (self.spawn)(Box::pin(async move {
            let Some(this) = this.upgrade() else { return };
            let result = result
                .await
                .unwrap_or_else(|| Err(UpdateError::Io("the update worker stopped".to_owned())));
            this.check_finished(manual, result);
        }));
    }

    fn check_finished(
        &self,
        manual: bool,
        result: Result<Option<cherry_git_domain::UpdateCandidate>, UpdateError>,
    ) {
        match result {
            Ok(update) => {
                let found = update.is_some();
                if !found {
                    self.outcome.set(CheckOutcome::UpToDate);
                }
                self.phase.borrow_mut().finish_check(update);
                if manual && !found {
                    self.toasts
                        .show(up_to_date_toast(&self.services.current_version), None);
                }
            }
            Err(error) => {
                tracing::info!(%error, manual, "update check failed");
                self.phase.borrow_mut().fail_check();
                self.outcome.set(if error == UpdateError::Unsupported {
                    CheckOutcome::Unsupported
                } else {
                    CheckOutcome::Failed
                });
                if manual {
                    self.toasts.show(check_failed_toast(&error), None);
                }
            }
        }
        self.apply();
    }

    /// Downloads the available update (the Update button).
    pub(crate) fn download(&self) {
        let Some(candidate) = self.phase.borrow_mut().start_download() else {
            return;
        };
        self.apply();
        let cancel = CancellationToken::new();
        *self.cancel.borrow_mut() = Some(cancel.clone());
        self.progress.store(0, Ordering::Relaxed);
        let progress = Arc::clone(&self.progress);
        let download = self.services.download.clone();
        let result = self.worker.run(move || {
            download.execute(
                &candidate,
                &|step| {
                    if let Some(percent) = step.percent() {
                        progress.store(percent, Ordering::Relaxed);
                    }
                },
                &cancel,
            )
        });
        let weak = self.this.clone();
        self.progress_timer
            .start(slint::TimerMode::Repeated, PROGRESS_INTERVAL, move || {
                if let Some(this) = weak.upgrade() {
                    this.show_progress();
                }
            });
        let this = self.this.clone();
        (self.spawn)(Box::pin(async move {
            let Some(this) = this.upgrade() else { return };
            let result = result.await.unwrap_or(Err(UpdateError::Cancelled));
            this.download_finished(result);
        }));
    }

    fn show_progress(&self) {
        let percent = self.progress.load(Ordering::Relaxed);
        if self.phase.borrow_mut().set_progress(percent) {
            self.apply();
        }
    }

    fn download_finished(&self, result: Result<cherry_git_domain::PendingUpdate, UpdateError>) {
        self.progress_timer.stop();
        self.cancel.borrow_mut().take();
        match result {
            Ok(pending) => self.phase.borrow_mut().finish_download(pending),
            Err(error) => {
                tracing::warn!(%error, "update download failed");
                self.phase.borrow_mut().fail_download();
                if let Some(toast) = download_failed_toast(&error) {
                    self.toasts.show(toast, None);
                }
            }
        }
        self.apply();
    }

    /// Installs the downloaded update and closes the window; the app
    /// restarts once it has shut down (the Update Now button).
    pub(crate) fn install(&self) {
        let Some(pending) = self.phase.borrow_mut().start_install() else {
            return;
        };
        self.apply();
        let install = self.services.install.clone();
        let result = self.worker.run(move || install.execute(&pending));
        let this = self.this.clone();
        (self.spawn)(Box::pin(async move {
            let Some(this) = this.upgrade() else { return };
            let result = result
                .await
                .unwrap_or_else(|| Err(UpdateError::Io("the update worker stopped".to_owned())));
            this.install_finished(&result);
        }));
    }

    fn install_finished(&self, result: &Result<(), UpdateError>) {
        match result {
            Ok(()) => {
                self.relaunch.set(true);
                if let Some(window) = self.window.upgrade() {
                    // Through the window's close request, so busy agents
                    // are asked about first.
                    window.invoke_close_requested();
                }
                return;
            }
            Err(UpdateError::ChecksumMismatch) => {
                tracing::warn!("downloaded update changed on disk; discarding it");
                self.phase.borrow_mut().discard_install();
                self.toasts
                    .show(install_failed_toast(&UpdateError::ChecksumMismatch), None);
            }
            Err(error) => {
                tracing::warn!(%error, "update install failed");
                self.phase.borrow_mut().fail_install();
                self.toasts.show(install_failed_toast(error), None);
            }
        }
        self.apply();
    }

    /// Whether an update was installed, so the app must start the new
    /// version once it has shut down.
    pub(crate) fn relaunch_requested(&self) -> bool {
        self.relaunch.get()
    }

    /// Stops the timers and a running download (the window closed). A
    /// partial download is deleted by the worker.
    pub(crate) fn finish(&self) {
        self.check_timer.stop();
        self.progress_timer.stop();
        if let Some(cancel) = self.cancel.borrow_mut().take() {
            cancel.cancel();
        }
    }

    #[cfg(test)]
    pub(crate) fn phase(&self) -> UpdatePhase {
        self.phase.borrow().clone()
    }

    fn apply(&self) {
        if let Some(window) = self.window.upgrade() {
            let phase = self.phase.borrow();
            apply_update_status(&window, &present_update_status(&phase));
            apply_about_update(&window, &present_about_update(&phase, self.outcome.get()));
        }
    }
}

#[cfg(test)]
mod tests;
