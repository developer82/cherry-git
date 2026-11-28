//! Tests of the [`DashboardController`] with a fake insights source, an
//! inline worker, and the headless Slint backend.

use std::cell::RefCell;
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cherry_git_application::{
    CancellationToken, GitError, LocalClock, RepositoryInsightsSource, WallClock,
};
use cherry_git_domain::{
    BlameRecord, BlobRecord, BranchRecord, CommitRecord, FileStat, Head, Identity, LatestTag,
    LocalTime, ObjectStats, SignatureState, TagRecord, TrackedFile, WorkingTreeStatus,
};
use slint::{ComponentHandle, Model};

use super::*;
use crate::bindings::habit_choice_count;
use crate::repository_controller::tests::immediate_spawner;
use crate::ui::{DashboardBridge, DashboardLoad as SlintLoad, OwnershipStateKind};

const DAY: i64 = 86_400;
/// 2026-11-27 12:00 UTC.
const NOW: i64 = 20_784 * DAY + 12 * 3_600;

/// Fake source with a fixed history, counting reads and blames.
#[derive(Default)]
struct FakeSource {
    commits: Mutex<Vec<CommitRecord>>,
    fail: Mutex<bool>,
    reads: Mutex<Vec<String>>,
    blames: Mutex<usize>,
}

impl FakeSource {
    fn reads(&self) -> Vec<String> {
        self.reads.lock().unwrap().clone()
    }
}

fn commit(email: &str, days_ago: i64, subject: &str) -> CommitRecord {
    CommitRecord {
        id: format!("{days_ago:040}"),
        parent_count: 1,
        author: Identity::new(email.split('@').next().unwrap_or(email), email),
        committer_email: email.to_owned(),
        authored: LocalTime::new(NOW - days_ago * DAY, 0),
        subject: subject.to_owned(),
        co_authors: Vec::new(),
        files: vec![FileStat {
            path: "src/a.rs".to_owned(),
            added: Some(3),
            deleted: Some(1),
        }],
    }
}

impl RepositoryInsightsSource for FakeSource {
    fn history(
        &self,
        root: &Path,
        _: usize,
        _: &CancellationToken,
    ) -> Result<Vec<CommitRecord>, GitError> {
        self.reads.lock().unwrap().push(root.display().to_string());
        if *self.fail.lock().unwrap() {
            return Err(GitError::GitNotFound);
        }
        Ok(self.commits.lock().unwrap().clone())
    }
    fn commit_count(&self, _: &Path) -> Result<u64, GitError> {
        Ok(self.commits.lock().unwrap().len() as u64)
    }
    fn signatures(
        &self,
        _: &Path,
        _: usize,
        _: &CancellationToken,
    ) -> Result<Vec<SignatureState>, GitError> {
        Ok(vec![SignatureState::Unsigned])
    }
    fn tracked_files(&self, _: &Path, _: &CancellationToken) -> Result<Vec<TrackedFile>, GitError> {
        Ok(vec![
            TrackedFile {
                path: "src/a.rs".to_owned(),
                size: 100,
                lfs: false,
            },
            TrackedFile {
                path: "src/b.rs".to_owned(),
                size: 50,
                lfs: false,
            },
        ])
    }
    fn largest_blobs(
        &self,
        _: &Path,
        _: usize,
        _: &CancellationToken,
    ) -> Result<Vec<BlobRecord>, GitError> {
        Ok(Vec::new())
    }
    fn default_branch(&self, _: &Path) -> Result<Option<String>, GitError> {
        Ok(Some("main".to_owned()))
    }
    fn branches(
        &self,
        _: &Path,
        _: Option<&str>,
        _: &CancellationToken,
    ) -> Result<Vec<BranchRecord>, GitError> {
        Ok(Vec::new())
    }
    fn tags(&self, _: &Path) -> Result<Vec<TagRecord>, GitError> {
        Ok(Vec::new())
    }
    fn latest_tag(&self, _: &Path) -> Result<Option<LatestTag>, GitError> {
        Ok(None)
    }
    fn object_stats(&self, _: &Path) -> Result<ObjectStats, GitError> {
        Ok(ObjectStats::default())
    }
    fn blame(&self, _: &Path, path: &str, _: &CancellationToken) -> Result<BlameRecord, GitError> {
        *self.blames.lock().unwrap() += 1;
        Ok(BlameRecord {
            path: path.to_owned(),
            authors: vec![(Identity::new("Ada", "ada@x"), 10)],
        })
    }
}

struct Clocks;

impl WallClock for Clocks {
    fn now(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(u64::try_from(NOW).unwrap())
    }
}

impl LocalClock for Clocks {
    fn local_hour(&self) -> u8 {
        12
    }
}

fn window() -> MainWindow {
    i_slint_backend_testing::init_no_event_loop();
    MainWindow::new().unwrap()
}

fn services(source: &Arc<FakeSource>) -> DashboardServices {
    let clocks = Arc::new(Clocks);
    DashboardServices {
        load: LoadInsightData::new(Arc::clone(source) as _),
        build: BuildDashboard::new(clocks.clone(), clocks),
        ownership: LoadCodeOwnership::new(Arc::clone(source) as _),
    }
}

fn controller_with(
    window: &MainWindow,
    source: &Arc<FakeSource>,
    spawn: LocalSpawner,
) -> Rc<DashboardController> {
    DashboardController::new(
        window.as_weak(),
        services(source),
        Rc::new(RepositoryWorker::inline()),
        spawn,
    )
}

fn controller(window: &MainWindow, source: &Arc<FakeSource>) -> Rc<DashboardController> {
    controller_with(window, source, immediate_spawner())
}

fn source() -> Arc<FakeSource> {
    let source = FakeSource::default();
    *source.commits.lock().unwrap() = vec![
        commit("ada@x", 0, "feat: a"),
        commit("bob@x", 1, "fix: b"),
        commit("ada@x", 100, "feat: old"),
    ];
    Arc::new(source)
}

fn snapshot(root: &str, head: &str) -> RepositorySnapshot {
    RepositorySnapshot {
        root: root.into(),
        head: Head::Branch("main".to_owned()),
        head_commit: Some(head.to_owned()),
        upstream: None,
        unpublished_commits: None,
        unpushed_commit_ids: Vec::new(),
        local_branches: vec![],
        remote_branches: vec![],
        tags: vec![],
        stashes: vec![],
        submodules: vec![],
        worktrees: vec![],
        commits: vec![],
        working_tree: WorkingTreeStatus {
            changed: 2,
            ..WorkingTreeStatus::default()
        },
        last_fetch: None,
        remote_url: None,
        remotes: vec![],
        operation: None,
    }
}

fn bridge(window: &MainWindow) -> DashboardBridge<'_> {
    window.global::<DashboardBridge>()
}

type PendingFuture = Pin<Box<dyn Future<Output = ()>>>;

/// A spawner keeping futures to be polled later by the test.
fn deferred_spawner() -> (LocalSpawner, Rc<RefCell<Vec<PendingFuture>>>) {
    let pending = Rc::new(RefCell::new(Vec::new()));
    let kept = Rc::clone(&pending);
    let spawn: LocalSpawner = Rc::new(move |future| kept.borrow_mut().push(future));
    (spawn, pending)
}

fn run_pending(pending: &Rc<RefCell<Vec<PendingFuture>>>) {
    let futures: Vec<PendingFuture> = pending.borrow_mut().drain(..).collect();
    for mut future in futures {
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(future.as_mut().poll(&mut context).is_ready());
    }
}

#[test]
fn nothing_is_read_until_the_dashboard_is_shown() {
    let window = window();
    let source = source();
    let dashboard = controller(&window, &source);
    dashboard.repository_changed(Some(&snapshot("/repo", "a")));
    assert!(source.reads().is_empty());
    dashboard.view_shown(WorkspaceKind::Dashboard);
    assert_eq!(source.reads(), ["/repo"]);
    assert_eq!(dashboard.load_state(), DashboardLoad::Ready);
    let data = bridge(&window).get_data();
    assert_eq!(data.load, SlintLoad::Ready);
    assert_eq!(data.total_commits, "3");
    assert_eq!(data.branch, "main");
    assert_eq!(data.changed, 2);
    // Weekly points over a year: 53 partial or whole weeks.
    assert_eq!(bridge(&window).get_points().row_count(), 53);
    assert_eq!(bridge(&window).get_contributors().row_count(), 2);
    // "Everyone" and the two authors.
    assert_eq!(habit_choice_count(&window), 3);
}

#[test]
fn without_a_repository_the_dashboard_is_idle() {
    let window = window();
    let source = source();
    let dashboard = controller(&window, &source);
    dashboard.view_shown(WorkspaceKind::Dashboard);
    assert_eq!(dashboard.load_state(), DashboardLoad::Idle);
    assert_eq!(bridge(&window).get_data().load, SlintLoad::Idle);
    assert!(source.reads().is_empty());
}

#[test]
fn ranges_and_filters_summarize_again_without_reading() {
    let window = window();
    let source = source();
    let dashboard = controller(&window, &source);
    dashboard.repository_changed(Some(&snapshot("/repo", "a")));
    dashboard.view_shown(WorkspaceKind::Dashboard);
    dashboard.set_range(InsightRange::Days30);
    assert_eq!(bridge(&window).get_points().row_count(), 30);
    assert_eq!(bridge(&window).get_data().kpi_commits.value, "2");
    dashboard.set_range(InsightRange::All);
    assert_eq!(bridge(&window).get_data().kpi_commits.value, "3");
    dashboard.set_habits_author(2);
    assert_eq!(bridge(&window).get_data().habits_author_index, 2);
    // An unknown filter is ignored.
    dashboard.set_habits_author(9);
    assert_eq!(bridge(&window).get_data().habits_author_index, 2);
    assert_eq!(source.reads().len(), 1);
}

#[test]
fn a_new_head_is_read_again_only_when_shown() {
    let window = window();
    let source = source();
    let dashboard = controller(&window, &source);
    dashboard.repository_changed(Some(&snapshot("/repo", "a")));
    dashboard.view_shown(WorkspaceKind::Dashboard);
    dashboard.view_shown(WorkspaceKind::History);
    dashboard.repository_changed(Some(&snapshot("/repo", "b")));
    assert_eq!(source.reads().len(), 1);
    dashboard.view_shown(WorkspaceKind::Dashboard);
    assert_eq!(source.reads().len(), 2);
    // The same HEAD is not read again.
    dashboard.repository_changed(Some(&snapshot("/repo", "b")));
    assert_eq!(source.reads().len(), 2);
}

#[test]
fn another_repository_resets_and_closing_goes_idle() {
    let window = window();
    let source = source();
    let dashboard = controller(&window, &source);
    dashboard.view_shown(WorkspaceKind::Dashboard);
    dashboard.repository_changed(Some(&snapshot("/one", "a")));
    dashboard.repository_changed(Some(&snapshot("/two", "a")));
    assert_eq!(source.reads(), ["/one", "/two"]);
    dashboard.repository_changed(None);
    assert_eq!(dashboard.load_state(), DashboardLoad::Idle);
}

#[test]
fn refresh_reads_again_and_failures_are_shown() {
    let window = window();
    let source = source();
    let dashboard = controller(&window, &source);
    dashboard.repository_changed(Some(&snapshot("/repo", "a")));
    dashboard.view_shown(WorkspaceKind::Dashboard);
    *source.fail.lock().unwrap() = true;
    dashboard.refresh();
    assert_eq!(source.reads().len(), 2);
    assert_eq!(dashboard.load_state(), DashboardLoad::Failed);
    assert_eq!(bridge(&window).get_data().load, SlintLoad::Failed);
    *source.fail.lock().unwrap() = false;
    dashboard.refresh();
    assert_eq!(dashboard.load_state(), DashboardLoad::Ready);
}

#[test]
fn a_stale_read_is_ignored() {
    let window = window();
    let source = source();
    let (spawn, pending) = deferred_spawner();
    let dashboard = controller_with(&window, &source, spawn);
    dashboard.repository_changed(Some(&snapshot("/one", "a")));
    dashboard.view_shown(WorkspaceKind::Dashboard);
    assert_eq!(bridge(&window).get_data().load, SlintLoad::Loading);
    // Another repository is opened before the first read finishes.
    dashboard.repository_changed(Some(&snapshot("/two", "a")));
    run_pending(&pending);
    assert_eq!(source.reads(), ["/one", "/two"]);
    assert_eq!(dashboard.load_state(), DashboardLoad::Ready);
}

#[test]
fn ownership_is_measured_on_demand_and_can_be_stopped() {
    let window = window();
    let source = source();
    let dashboard = controller(&window, &source);
    dashboard.repository_changed(Some(&snapshot("/repo", "a")));
    dashboard.view_shown(WorkspaceKind::Dashboard);
    assert_eq!(
        bridge(&window).get_data().ownership,
        OwnershipStateKind::NotStarted
    );
    dashboard.compute_ownership();
    assert_eq!(*source.blames.lock().unwrap(), 2);
    let data = bridge(&window).get_data();
    assert_eq!(data.ownership, OwnershipStateKind::Ready);
    assert_eq!(data.bus_factor, 1);
    assert_eq!(data.ownership_total, 2);
    assert_eq!(bridge(&window).get_owners().row_count(), 1);
    // A new HEAD drops the result.
    dashboard.repository_changed(Some(&snapshot("/repo", "b")));
    assert_eq!(
        bridge(&window).get_data().ownership,
        OwnershipStateKind::NotStarted
    );

    let (spawn, pending) = deferred_spawner();
    let deferred = controller_with(&window, &source, spawn);
    deferred.repository_changed(Some(&snapshot("/repo", "a")));
    deferred.view_shown(WorkspaceKind::Dashboard);
    run_pending(&pending);
    deferred.compute_ownership();
    assert_eq!(
        bridge(&window).get_data().ownership,
        OwnershipStateKind::Running
    );
    deferred.cancel_ownership();
    run_pending(&pending);
    assert_eq!(
        bridge(&window).get_data().ownership,
        OwnershipStateKind::NotStarted
    );
    deferred.finish();
}

#[test]
fn hidden_dashboards_are_not_rendered() {
    let window = window();
    let source = source();
    let dashboard = controller(&window, &source);
    dashboard.repository_changed(Some(&snapshot("/repo", "a")));
    assert_eq!(bridge(&window).get_data().load, SlintLoad::Idle);
    assert!(Model::row_count(&bridge(&window).get_points()) == 0);
}

/// Advances Slint's mock clock and runs pending animations.
fn advance(window: &MainWindow, millis: u64) {
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(millis));
    slint::platform::update_timers_and_animations();
    window.window().request_redraw();
}

fn shown_dashboard(window: &MainWindow) -> Rc<DashboardController> {
    // The main screen (not the Welcome screen) shows with a repository.
    window.set_sidebar(crate::ui::SidebarData {
        has_repository: true,
        ..crate::ui::SidebarData::default()
    });
    window.show().unwrap();
    window
        .window()
        .set_size(slint::LogicalSize::new(1240.0, 760.0));
    let dashboard = controller(window, &source());
    dashboard.repository_changed(Some(&snapshot("/repo", "a")));
    window
        .global::<crate::ui::ChangesBridge>()
        .set_active_view(crate::ui::ActiveView::Dashboard);
    dashboard.view_shown(WorkspaceKind::Dashboard);
    dashboard
}

fn dashboard_screen(window: &MainWindow) -> Option<i_slint_backend_testing::ElementHandle> {
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, "Dashboard").find(
        |element| element.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Main),
    )
}

#[test]
fn the_dashboard_fades_in_over_the_history_and_out_again() {
    let window = window();
    let _dashboard = shown_dashboard(&window);
    advance(&window, 80);
    let fading = dashboard_screen(&window)
        .expect("created when shown")
        .computed_opacity();
    assert!(fading > 0.0 && fading < 1.0, "{fading}");
    advance(&window, 1000);
    assert_eq!(
        dashboard_screen(&window).map(|e| e.computed_opacity()),
        Some(1.0)
    );

    window
        .global::<crate::ui::ChangesBridge>()
        .set_active_view(crate::ui::ActiveView::History);
    advance(&window, 1000);
    // Removed once faded out, so it leaves the accessibility tree.
    assert!(dashboard_screen(&window).is_none());
}

#[test]
fn ranked_bars_grow_in_when_they_appear() {
    let window = window();
    let _dashboard = shown_dashboard(&window);
    // Tall enough for the contributor bars to be on screen (elements
    // scrolled out of view are not found).
    window
        .window()
        .set_size(slint::LogicalSize::new(1240.0, 3000.0));
    let widest = || {
        i_slint_backend_testing::ElementHandle::find_by_element_id(&window, "BarRow::share")
            .map(|bar| bar.size().width)
            .fold(0.0_f32, f32::max)
    };
    advance(&window, 1);
    let start = widest();
    // The appear timer fires, then the bars grow.
    advance(&window, 20);
    advance(&window, 150);
    let midway = widest();
    advance(&window, 1000);
    let end = widest();
    assert!(end > 0.0, "bars are drawn");
    assert!(start < midway && midway < end, "{start} < {midway} < {end}");
}
