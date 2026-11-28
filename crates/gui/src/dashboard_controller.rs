//! The Dashboard screen: reading a repository's insights and summarizing
//! them per range.
//!
//! Thread ownership: the [`DashboardController`] lives on the UI thread.
//! Reading the repository (many git commands, possibly seconds), building
//! reports, and measuring code ownership run on a dedicated worker thread,
//! so they never delay other git work or the UI. Results come back as
//! futures run with the injected local spawner.
//!
//! The raw [`InsightData`] is kept per repository and `HEAD`: changing the
//! range or the working-hours filter only summarizes it again. A new `HEAD`
//! marks it stale; it is read again when the dashboard is shown. Every run
//! carries a generation number, and a run made stale (new repository,
//! refresh) is cancelled through its [`CancellationToken`] and its late
//! result ignored. Ownership progress is shared with the worker through
//! atomics and shown by a UI timer.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use cherry_git_application::{
    BuildDashboard, CancellationToken, GitError, LoadCodeOwnership, LoadInsightData,
};
use cherry_git_domain::services::insights::Ownership;
use cherry_git_domain::{DashboardReport, InsightData, InsightRange, RepositorySnapshot};

use crate::bindings::apply_dashboard;
use crate::presenters::dashboard::{
    DashboardInput, OwnershipProgress, present_dashboard, working_copy_facts,
};
use crate::repository_controller::LocalSpawner;
use crate::repository_worker::RepositoryWorker;
use crate::ui::MainWindow;
use crate::view_models::{DashboardLoad, OwnershipState, WorkingCopyFacts, WorkspaceKind};

/// How often ownership progress is shown while it is measured.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

/// Use cases behind the dashboard (run on its worker thread).
#[derive(Clone)]
pub struct DashboardServices {
    /// Reads a repository's insights.
    pub load: LoadInsightData,
    /// Summarizes them for a range.
    pub build: BuildDashboard,
    /// Measures code ownership.
    pub ownership: LoadCodeOwnership,
}

/// The repository and commit the shown data belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    root: PathBuf,
    head: Option<String>,
}

/// Ownership measurement shared with the worker.
#[derive(Default)]
struct Progress {
    done: AtomicUsize,
    total: AtomicUsize,
}

/// What is shown. UI thread only.
struct State {
    /// The open repository, if any.
    key: Option<Key>,
    working_copy: WorkingCopyFacts,
    /// Whether the Dashboard screen is shown.
    shown: bool,
    range: InsightRange,
    /// Working-hours filter: 0 = everyone, then `habit_keys`.
    habits_author: usize,
    /// Identity keys of the authors offered as working-hours filters.
    habit_keys: Vec<String>,
    load: DashboardLoad,
    /// Raw data and the repository state it was read at.
    data: Option<(Key, Arc<InsightData>)>,
    report: Option<Arc<DashboardReport>>,
    /// The repository state that could not be read (not retried until
    /// it changes or the user refreshes).
    failed: Option<Key>,
    /// Cancels the running read or summary.
    running: Option<CancellationToken>,
    generation: u64,
    ownership: OwnershipState,
    ownership_result: Option<Arc<Ownership>>,
    ownership_cancel: Option<CancellationToken>,
    ownership_generation: u64,
    progress: Arc<Progress>,
}

impl State {
    fn cancel_running(&mut self) {
        if let Some(token) = self.running.take() {
            token.cancel();
        }
        self.generation += 1;
    }

    fn cancel_ownership(&mut self) {
        if let Some(token) = self.ownership_cancel.take() {
            token.cancel();
        }
        self.ownership_generation += 1;
    }

    /// Whether the loaded data belongs to the open repository and commit.
    fn data_is_current(&self) -> bool {
        matches!((&self.data, &self.key), (Some((data, _)), Some(key)) if data == key)
    }

    fn habits_author_key(&self) -> Option<String> {
        self.habits_author
            .checked_sub(1)
            .and_then(|index| self.habit_keys.get(index).cloned())
    }
}

/// UI-thread handle of the Dashboard screen; see the module documentation.
pub(crate) struct DashboardController {
    window: slint::Weak<MainWindow>,
    services: DashboardServices,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    state: RefCell<State>,
    /// Shows ownership progress while it is measured.
    timer: slint::Timer,
}

impl DashboardController {
    /// Creates the controller; nothing is read until the dashboard is
    /// shown with a repository open.
    pub(crate) fn new(
        window: slint::Weak<MainWindow>,
        services: DashboardServices,
        worker: Rc<RepositoryWorker>,
        spawn: LocalSpawner,
    ) -> Rc<Self> {
        Rc::new(Self {
            window,
            services,
            worker,
            spawn,
            state: RefCell::new(State {
                key: None,
                working_copy: WorkingCopyFacts::default(),
                shown: false,
                range: InsightRange::default(),
                habits_author: 0,
                habit_keys: Vec::new(),
                load: DashboardLoad::Idle,
                data: None,
                report: None,
                failed: None,
                running: None,
                generation: 0,
                ownership: OwnershipState::NotStarted,
                ownership_result: None,
                ownership_cancel: None,
                ownership_generation: 0,
                progress: Arc::default(),
            }),
            timer: slint::Timer::default(),
        })
    }

    /// The workspace screen changed to `view`.
    pub(crate) fn view_shown(self: &Rc<Self>, view: WorkspaceKind) {
        let shown = view == WorkspaceKind::Dashboard;
        self.state.borrow_mut().shown = shown;
        if shown {
            self.ensure_current();
            self.render();
        }
    }

    /// The open repository was read again or replaced (`None`: closed).
    /// A different repository resets the dashboard; a new `HEAD` makes the
    /// data stale.
    pub(crate) fn repository_changed(self: &Rc<Self>, snapshot: Option<&RepositorySnapshot>) {
        let key = snapshot.map(|snapshot| Key {
            root: snapshot.root.clone(),
            head: snapshot.head_commit.clone(),
        });
        let shown = {
            let mut state = self.state.borrow_mut();
            state.working_copy = working_copy_facts(snapshot);
            let same_root =
                state.key.as_ref().map(|key| &key.root) == key.as_ref().map(|key| &key.root);
            let same_head = state.key == key;
            if !same_root {
                state.cancel_running();
                state.cancel_ownership();
                state.data = None;
                state.report = None;
                state.failed = None;
                state.habits_author = 0;
                state.habit_keys.clear();
                state.load = if key.is_some() {
                    DashboardLoad::Loading
                } else {
                    DashboardLoad::Idle
                };
                state.ownership = OwnershipState::NotStarted;
                state.ownership_result = None;
            } else if !same_head {
                // Ownership was measured at the old commit.
                state.cancel_ownership();
                state.ownership = OwnershipState::NotStarted;
                state.ownership_result = None;
            }
            state.key = key;
            state.shown
        };
        if shown {
            self.ensure_current();
            self.render();
        }
    }

    /// The user picked `range`.
    pub(crate) fn set_range(self: &Rc<Self>, range: InsightRange) {
        {
            let mut state = self.state.borrow_mut();
            if state.range == range {
                return;
            }
            state.range = range;
        }
        self.rebuild();
    }

    /// The user limited the working-hours chart to filter `index` (0 =
    /// everyone).
    pub(crate) fn set_habits_author(self: &Rc<Self>, index: usize) {
        {
            let mut state = self.state.borrow_mut();
            if state.habits_author == index || index > state.habit_keys.len() {
                return;
            }
            state.habits_author = index;
        }
        self.rebuild();
    }

    /// Reads the repository again (the Refresh button).
    pub(crate) fn refresh(self: &Rc<Self>) {
        {
            let mut state = self.state.borrow_mut();
            state.cancel_running();
            state.data = None;
            state.failed = None;
        }
        self.ensure_current();
        self.render();
    }

    /// Measures code ownership of the current files in the background.
    pub(crate) fn compute_ownership(self: &Rc<Self>) {
        let (root, data, cancel, generation, progress) = {
            let mut state = self.state.borrow_mut();
            if state.ownership == OwnershipState::Running || !state.data_is_current() {
                return;
            }
            let Some((key, data)) = state.data.clone() else {
                return;
            };
            state.cancel_ownership();
            let cancel = CancellationToken::new();
            state.ownership_cancel = Some(cancel.clone());
            state.ownership = OwnershipState::Running;
            state.ownership_result = None;
            state.progress = Arc::default();
            let total = LoadCodeOwnership::candidates(&data.files).len();
            state.progress.total.store(total, Ordering::Relaxed);
            (
                key.root,
                data,
                cancel,
                state.ownership_generation,
                Arc::clone(&state.progress),
            )
        };
        self.render();
        self.start_progress_timer();
        let query = self.services.ownership.clone();
        let reporter = Arc::clone(&progress);
        let result = self.worker.run(move || {
            query.execute(
                &root,
                &data.files,
                &|done, total| {
                    reporter.done.store(done, Ordering::Relaxed);
                    reporter.total.store(total, Ordering::Relaxed);
                },
                &cancel,
            )
        });
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await;
            {
                let mut state = this.state.borrow_mut();
                if state.ownership_generation != generation {
                    return;
                }
                state.ownership_cancel = None;
                match result {
                    Some(Ok(ownership)) => {
                        state.ownership = OwnershipState::Ready;
                        state.ownership_result = Some(Arc::new(ownership));
                    }
                    Some(Err(error)) if matches!(error.git_error(), Some(GitError::Cancelled)) => {
                        state.ownership = OwnershipState::NotStarted;
                    }
                    Some(Err(error)) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "could not measure code ownership"
                        );
                        state.ownership = OwnershipState::Failed;
                    }
                    None => state.ownership = OwnershipState::Failed,
                }
            }
            this.timer.stop();
            this.render();
        }));
    }

    /// Stops measuring code ownership.
    pub(crate) fn cancel_ownership(self: &Rc<Self>) {
        {
            let mut state = self.state.borrow_mut();
            if state.ownership != OwnershipState::Running {
                return;
            }
            state.cancel_ownership();
            state.ownership = OwnershipState::NotStarted;
        }
        self.timer.stop();
        self.render();
    }

    /// Cancels running work (at shutdown).
    pub(crate) fn finish(&self) {
        self.timer.stop();
        let mut state = self.state.borrow_mut();
        state.cancel_running();
        state.cancel_ownership();
    }

    fn start_progress_timer(self: &Rc<Self>) {
        let weak: Weak<Self> = Rc::downgrade(self);
        self.timer
            .start(slint::TimerMode::Repeated, PROGRESS_INTERVAL, move || {
                if let Some(this) = weak.upgrade() {
                    this.render();
                }
            });
    }

    /// Reads the repository if the dashboard is shown and its data is
    /// missing or stale; nothing while a read runs.
    fn ensure_current(self: &Rc<Self>) {
        let (key, cancel, generation, range, author) = {
            let mut state = self.state.borrow_mut();
            let Some(key) = state.key.clone() else {
                state.load = DashboardLoad::Idle;
                return;
            };
            if !state.shown
                || state.data_is_current()
                || state.running.is_some()
                || state.failed.as_ref() == Some(&key)
            {
                return;
            }
            state.generation += 1;
            let cancel = CancellationToken::new();
            state.running = Some(cancel.clone());
            // Keep showing an older report of the same repository meanwhile.
            if state.report.is_none() {
                state.load = DashboardLoad::Loading;
            }
            (
                key,
                cancel,
                state.generation,
                state.range,
                state.habits_author_key(),
            )
        };
        let load = self.services.load.clone();
        let build = self.services.build.clone();
        let root = key.root.clone();
        let read_key = key.clone();
        let used_author = author.clone();
        let result = self.worker.run(move || {
            let data = load.execute(&root, &cancel)?;
            let report = build.execute(&data, range, used_author.as_deref());
            Ok::<_, cherry_git_application::ApplicationError>((Arc::new(data), report))
        });
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await;
            let outdated = {
                let mut state = this.state.borrow_mut();
                if state.generation != generation {
                    return;
                }
                state.running = None;
                match result {
                    Some(Ok((data, report))) => {
                        state.data = Some((key, data));
                        state.habit_keys = report
                            .habits
                            .authors
                            .iter()
                            .map(cherry_git_domain::Identity::key)
                            .collect();
                        state.report = Some(Arc::new(report));
                        state.load = DashboardLoad::Ready;
                    }
                    Some(Err(error)) if matches!(error.git_error(), Some(GitError::Cancelled)) => {
                        return;
                    }
                    Some(Err(error)) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "could not read the repository for the dashboard"
                        );
                        state.report = None;
                        state.load = DashboardLoad::Failed;
                        state.failed = Some(read_key);
                    }
                    None => {
                        state.report = None;
                        state.load = DashboardLoad::Failed;
                        state.failed = Some(read_key);
                    }
                }
                // The range or filter may have changed while reading.
                state.load == DashboardLoad::Ready
                    && (state.range != range || state.habits_author_key() != author)
            };
            this.render();
            if outdated {
                this.rebuild();
            } else {
                // HEAD may have moved while reading (a failed read is not
                // retried by itself).
                this.ensure_current();
            }
        }));
    }

    /// Summarizes the loaded data again for the current range and filter
    /// (or reads it first).
    fn rebuild(self: &Rc<Self>) {
        let (data, range, author, generation) = {
            let mut state = self.state.borrow_mut();
            if !state.data_is_current() {
                drop(state);
                self.ensure_current();
                self.render();
                return;
            }
            let Some((_, data)) = state.data.clone() else {
                return;
            };
            state.cancel_running();
            (
                data,
                state.range,
                state.habits_author_key(),
                state.generation,
            )
        };
        let build = self.services.build.clone();
        let result = self
            .worker
            .run(move || build.execute(&data, range, author.as_deref()));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(report) = result.await else {
                return;
            };
            {
                let mut state = this.state.borrow_mut();
                if state.generation != generation {
                    return;
                }
                state.report = Some(Arc::new(report));
                state.load = DashboardLoad::Ready;
            }
            this.render();
        }));
    }

    /// Shows the current state, if the dashboard is shown.
    fn render(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let view = {
            let state = self.state.borrow();
            if !state.shown {
                return;
            }
            let progress = OwnershipProgress {
                state: state.ownership,
                done: state.progress.done.load(Ordering::Relaxed),
                total: state.progress.total.load(Ordering::Relaxed),
                result: state.ownership_result.as_deref(),
            };
            present_dashboard(&DashboardInput {
                load: state.load,
                range: state.range,
                report: state.report.as_deref(),
                working_copy: &state.working_copy,
                ownership: progress,
                habits_author_index: state.habits_author,
            })
        };
        apply_dashboard(&window, &view);
    }

    /// The shown load state (for tests).
    #[cfg(test)]
    pub(crate) fn load_state(&self) -> DashboardLoad {
        self.state.borrow().load
    }
}

#[cfg(test)]
mod tests;
