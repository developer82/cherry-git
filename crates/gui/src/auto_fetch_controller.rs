//! Fetches the open repository's remotes on its own, so the ahead / behind
//! counts of local branches stay current: every interval (the user's
//! setting), when the window gains focus, and when a repository opens.
//!
//! Fetches run through [`OperationController::background_fetch`]: on the
//! operation worker (never overlapping another operation, skipped while
//! one runs), without asking for credentials and without toasts. The first
//! failure after a success shows one toast; later failures stay quiet
//! until a fetch succeeds again. [`AutoFetchSchedule`] holds the rules.
//!
//! Thread ownership: the controller, its timer, and its state live on the
//! UI thread; no borrow is held while a fetch starts or a toast shows.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use cherry_git_application::{ApplicationError, CancellationToken, GitError};
use cherry_git_domain::AutoFetchInterval;

use crate::operation_controller::OperationController;
use crate::repository_controller::RepositoryController;
use crate::state::auto_fetch::{AutoFetchSchedule, FetchOutcome, FetchTrigger};
use crate::toast_controller::ToastController;
use crate::view_models::{ToastActionKind, ToastIcon, ToastMessage, ToastViewModel, ToolbarAction};

/// Time since an arbitrary start; injected so tests control it.
pub(crate) type FetchClock = Rc<dyn Fn() -> Duration>;

/// UI-thread owner of automatic fetching; see the module documentation.
pub(crate) struct AutoFetchController {
    operations: Rc<OperationController>,
    repository: Rc<RepositoryController>,
    toasts: Rc<ToastController>,
    clock: FetchClock,
    schedule: RefCell<AutoFetchSchedule>,
    timer: slint::Timer,
    /// The repository the schedule is about.
    root: RefCell<Option<PathBuf>>,
    /// Stops the fetch under way (when another repository opens).
    cancel: RefCell<Option<CancellationToken>>,
    /// Counts fetches started, so a result arriving after a reset (another
    /// repository) is ignored.
    generation: Cell<u64>,
    this: Weak<Self>,
}

impl AutoFetchController {
    pub(crate) fn new(
        operations: Rc<OperationController>,
        repository: Rc<RepositoryController>,
        toasts: Rc<ToastController>,
        clock: FetchClock,
        enabled: bool,
        interval: AutoFetchInterval,
    ) -> Rc<Self> {
        let controller = Rc::new_cyclic(|this| Self {
            operations,
            repository,
            toasts,
            clock,
            schedule: RefCell::new(AutoFetchSchedule::new(enabled, interval)),
            timer: slint::Timer::default(),
            root: RefCell::default(),
            cancel: RefCell::default(),
            generation: Cell::new(0),
            this: this.clone(),
        });
        let weak = Rc::downgrade(&controller);
        controller
            .operations
            .set_fetch_listener(Rc::new(move || {
                if let Some(this) = weak.upgrade() {
                    this.schedule.borrow_mut().fetched_by_user();
                }
            }));
        controller.restart_timer();
        controller
    }

    /// A repository finished opening or reloading: another repository
    /// starts a fresh schedule and fetches at once.
    pub(crate) fn repository_opened(&self) {
        let root = self.repository.repository_root();
        if *self.root.borrow() == root {
            return;
        }
        if let Some(cancel) = self.cancel.borrow_mut().take() {
            cancel.cancel();
        }
        self.generation.set(self.generation.get() + 1);
        self.schedule.borrow_mut().reset();
        *self.root.borrow_mut() = root;
        self.restart_timer();
        self.trigger(FetchTrigger::Opened);
    }

    /// The window gained focus.
    pub(crate) fn window_focused(&self) {
        self.trigger(FetchTrigger::Focus);
    }

    /// Turns automatic fetching on or off and sets its interval (the
    /// user's settings).
    pub(crate) fn apply_settings(&self, enabled: bool, interval: AutoFetchInterval) {
        let changed = {
            let mut schedule = self.schedule.borrow_mut();
            let changed = schedule.enabled() != enabled || schedule.interval() != interval;
            schedule.set_enabled(enabled);
            schedule.set_interval(interval);
            changed
        };
        if changed {
            self.restart_timer();
        }
    }

    #[cfg(test)]
    pub(crate) fn timer_running(&self) -> bool {
        self.timer.running()
    }

    /// Runs the timer while fetching is on and a repository is open.
    fn restart_timer(&self) {
        let (enabled, interval) = {
            let schedule = self.schedule.borrow();
            (schedule.enabled(), schedule.interval())
        };
        if !enabled || self.root.borrow().is_none() {
            self.timer.stop();
            return;
        }
        let weak = self.this.clone();
        self.timer
            .start(slint::TimerMode::Repeated, interval.duration(), move || {
                if let Some(this) = weak.upgrade() {
                    this.trigger(FetchTrigger::Timer);
                }
            });
    }

    /// Starts a fetch if `trigger` makes one due and the repository has a
    /// remote.
    fn trigger(&self, trigger: FetchTrigger) {
        let Some(root) = self.root.borrow().clone() else {
            return;
        };
        let now = (self.clock)();
        if !self.schedule.borrow().is_due(trigger, now) {
            return;
        }
        let has_remote = self
            .repository
            .with_snapshot(|snapshot| snapshot.is_some_and(|s| s.remote_url.is_some()));
        if !has_remote {
            return;
        }
        let cancel = CancellationToken::new();
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        let weak = self.this.clone();
        self.schedule.borrow_mut().begin(now);
        *self.cancel.borrow_mut() = Some(cancel.clone());
        let started = self.operations.background_fetch(
            root,
            cancel,
            Box::new(move |result| {
                if let Some(this) = weak.upgrade() {
                    this.finished(generation, outcome_of(result));
                }
            }),
        );
        if !started {
            // An operation is running; try again at the next trigger.
            tracing::debug!("automatic fetch skipped while an operation runs");
            let _ = self.schedule.borrow_mut().finish(FetchOutcome::Cancelled);
            self.cancel.borrow_mut().take();
        }
    }

    /// Fetch number `generation` ended with `outcome`.
    fn finished(&self, generation: u64, outcome: FetchOutcome) {
        if generation != self.generation.get() {
            return;
        }
        self.cancel.borrow_mut().take();
        if outcome == FetchOutcome::Failed {
            tracing::warn!("automatic fetch failed");
        }
        let notify = self.schedule.borrow_mut().finish(outcome);
        if notify {
            let operations = Rc::downgrade(&self.operations);
            self.toasts.show(
                ToastViewModel::new(ToastMessage::AutoFetchFailed, "", ToastIcon::Warning)
                    .with_actions(vec![ToastActionKind::Retry, ToastActionKind::Dismiss]),
                Some(Box::new(move |action| {
                    if action == ToastActionKind::Retry
                        && let Some(operations) = operations.upgrade()
                    {
                        // An ordinary fetch: it may ask for credentials.
                        operations.action(ToolbarAction::Fetch);
                    }
                })),
            );
        }
    }
}

/// How a background fetch ended; `None` when the worker never ran it.
fn outcome_of(result: Option<Result<(), ApplicationError>>) -> FetchOutcome {
    match result {
        Some(Ok(())) => FetchOutcome::Succeeded,
        Some(Err(error)) if matches!(error.git_error(), Some(GitError::Cancelled)) => {
            FetchOutcome::Cancelled
        }
        Some(Err(_)) => FetchOutcome::Failed,
        None => FetchOutcome::Cancelled,
    }
}
