//! Tests for the file view controller.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use cherry_git_application::{
    FileHistorySource, GitError, LoadChangeDetails, LoadFileDiff, RemoteLocator,
    RepositoryFileError, RepositoryFiles, UrlOpenError, UrlOpener,
};
use cherry_git_domain::{DiffContext, Identity, LocalTime, RecentRepositories, TimelineRange};
use slint::{ComponentHandle, Model};

use super::*;
use crate::presenters::fixtures::fixture_snapshot;
use crate::repository_controller::tests::{FakePicker, FixtureGit, controller, immediate_spawner};
use crate::ui::{
    DiffLineKind as SlintDiffKind, FilePickerKind, FileSideKind, FileViewLoad as SlintLoad,
    FileViewMode as SlintMode, FileViewProblem as SlintProblem, ToastMessage as SlintToast,
};

/// The time the timeline ends at.
const NOW: i64 = 1_800_000_000;

fn id(n: u32) -> String {
    format!("{n:040x}")
}

fn entry(n: u32, path: &str, change: ChangeKind) -> FileHistoryEntry {
    FileHistoryEntry {
        id: id(n),
        short_id: id(n)[..7].to_owned(),
        subject: format!("change {n}"),
        author: Identity::new("Ann", "ann@example.com"),
        authored: LocalTime::new(NOW - i64::from(n) * 86_400, 0),
        path: path.to_owned(),
        old_path: None,
        change,
        additions: 1,
        deletions: 0,
    }
}

/// git's past of files, keyed by path.
#[derive(Default)]
struct Source {
    history: Mutex<HashMap<String, Vec<FileHistoryEntry>>>,
    versions: Mutex<HashMap<(String, String), Vec<u8>>>,
    blame: Mutex<Vec<BlameLine>>,
    blamed: Mutex<Vec<Option<String>>>,
    fail: AtomicBool,
}

impl Source {
    fn set_history(&self, path: &str, entries: Vec<FileHistoryEntry>) {
        self.history
            .lock()
            .unwrap()
            .insert(path.to_owned(), entries);
    }

    fn set_version(&self, revision: &str, path: &str, text: &[u8]) {
        self.versions
            .lock()
            .unwrap()
            .insert((revision.to_owned(), path.to_owned()), text.to_vec());
    }
}

impl FileHistorySource for Source {
    fn file_history(
        &self,
        _: &Path,
        path: &str,
        _: bool,
        skip: usize,
        limit: usize,
        _: &CancellationToken,
    ) -> Result<Vec<FileHistoryEntry>, GitError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(GitError::GitNotFound);
        }
        let history = self.history.lock().unwrap();
        Ok(history
            .get(path)
            .map(|entries| entries.iter().skip(skip).take(limit).cloned().collect())
            .unwrap_or_default())
    }

    fn file_at(&self, _: &Path, revision: &str, path: &str) -> Result<Option<Vec<u8>>, GitError> {
        Ok(self
            .versions
            .lock()
            .unwrap()
            .get(&(revision.to_owned(), path.to_owned()))
            .cloned())
    }

    fn blame(
        &self,
        _: &Path,
        revision: Option<&str>,
        _: &str,
        _: &CancellationToken,
    ) -> Result<Vec<BlameLine>, GitError> {
        self.blamed
            .lock()
            .unwrap()
            .push(revision.map(str::to_owned));
        Ok(self.blame.lock().unwrap().clone())
    }
}

/// Files on disk.
#[derive(Default)]
struct Disk(Mutex<HashMap<String, Vec<u8>>>);

impl RepositoryFiles for Disk {
    fn read_text(&self, _: &Path, _: &str) -> Result<Option<String>, RepositoryFileError> {
        Ok(None)
    }

    fn write_text(&self, _: &Path, _: &str, _: &str) -> Result<(), RepositoryFileError> {
        Ok(())
    }

    fn read_bytes(&self, _: &Path, path: &str) -> Result<Option<Vec<u8>>, RepositoryFileError> {
        Ok(self.0.lock().unwrap().get(path).cloned())
    }

    fn write_bytes(&self, _: &Path, _: &str, _: &[u8]) -> Result<(), RepositoryFileError> {
        Ok(())
    }

    fn find_root_file(&self, _: &Path, _: &[&str]) -> Result<Option<String>, RepositoryFileError> {
        Ok(None)
    }

    fn remove(&self, _: &Path, _: &str) -> Result<(), RepositoryFileError> {
        Ok(())
    }
}

/// A GitHub remote; the upstream is settable.
#[derive(Default)]
struct Locator {
    upstream: Mutex<Option<String>>,
    unknown_host: AtomicBool,
}

impl RemoteLocator for Locator {
    fn remotes(&self, _: &Path) -> Result<Vec<String>, GitError> {
        Ok(vec!["origin".to_owned()])
    }

    fn remote_url(&self, _: &Path, _: &str) -> Result<Option<String>, GitError> {
        Ok(Some(if self.unknown_host.load(Ordering::SeqCst) {
            "/srv/repo.git".to_owned()
        } else {
            "git@github.com:octo/repo.git".to_owned()
        }))
    }

    fn head_upstream(&self, _: &Path) -> Result<Option<String>, GitError> {
        Ok(self.upstream.lock().unwrap().clone())
    }
}

#[derive(Default)]
struct Opener {
    opened: Mutex<Vec<String>>,
    fail: AtomicBool,
}

impl UrlOpener for Opener {
    fn open(&self, url: &str) -> Result<(), UrlOpenError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(UrlOpenError(std::io::Error::other("no browser")));
        }
        self.opened.lock().unwrap().push(url.to_owned());
        Ok(())
    }
}

struct Clock;

impl WallClock for Clock {
    fn now(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(u64::try_from(NOW).unwrap())
    }
}

struct Setup {
    window: MainWindow,
    source: Arc<Source>,
    disk: Arc<Disk>,
    git: Arc<FixtureGit>,
    locator: Arc<Locator>,
    opener: Arc<Opener>,
    view: Rc<FileViewController>,
    saved: Rc<RefCell<Vec<FileHistoryPreference>>>,
}

impl Setup {
    fn bridge(&self) -> FileViewBridge<'_> {
        self.window.global::<FileViewBridge>()
    }

    fn ask(&self, action: FileTreeAction, path: &str, folder: bool) {
        self.view.request(FileViewRequest {
            action,
            path: path.to_owned(),
            folder,
            dirty: false,
        });
    }

    /// The diff shown, as `+text`, `-text`, and ` text` lines (no hunks).
    fn diff(&self) -> Vec<String> {
        self.bridge()
            .get_diff()
            .iter()
            .filter_map(|line| match line.kind {
                SlintDiffKind::Added => Some(format!("+{}", line.text)),
                SlintDiffKind::Deleted => Some(format!("-{}", line.text)),
                SlintDiffKind::Context => Some(format!(" {}", line.text)),
                SlintDiffKind::Hunk => None,
            })
            .collect()
    }

    fn picker_labels(&self) -> Vec<String> {
        self.bridge()
            .get_picker_items()
            .iter()
            .map(|item| {
                if item.heading {
                    "#".to_owned()
                } else {
                    item.label.to_string()
                }
            })
            .collect()
    }

    fn toasts(&self) -> Vec<SlintToast> {
        let toasts = self.window.get_toasts();
        toasts.iter().map(|toast| toast.message).collect()
    }
}

fn setup() -> Setup {
    i_slint_backend_testing::init_no_event_loop();
    let window = MainWindow::new().unwrap();
    let source = Arc::new(Source::default());
    let disk = Arc::new(Disk::default());
    let git = Arc::new(FixtureGit::default());
    let locator = Arc::new(Locator::default());
    let opener = Arc::new(Opener::default());
    let repository = controller(
        &window,
        Rc::new(FakePicker::default()),
        RecentRepositories::default(),
    );
    let saved: Rc<RefCell<Vec<FileHistoryPreference>>> = Rc::default();
    let record = Rc::clone(&saved);
    let view = FileViewController::new(FileViewParts {
        window: window.as_weak(),
        services: FileViewServices {
            history: LoadFileHistory::new(Arc::clone(&source) as _),
            compare: CompareFile::new(Arc::clone(&source) as _, Arc::clone(&disk) as _),
            read: ReadFileVersion::new(Arc::clone(&source) as _, Arc::clone(&disk) as _),
            blame: LoadFileBlame::new(Arc::clone(&source) as _),
            details: LoadChangeDetails::new(Arc::clone(&git) as _),
            diff: LoadFileDiff::new(Arc::clone(&git) as _),
            remote_file: LocateRemoteFile::new(Arc::clone(&locator) as _),
            open_link: OpenLink::new(Arc::clone(&opener) as _),
            clock: Arc::new(Clock),
        },
        worker: Rc::new(RepositoryWorker::inline()),
        spawn: immediate_spawner(),
        repository: Rc::clone(&repository),
        toasts: ToastController::new(&window),
        preference: FileHistoryPreference::default(),
        preference_changed: Rc::new(move |preference| record.borrow_mut().push(preference)),
    });
    wire_file_view(&window, &view, &repository);
    repository.open(fixture_snapshot().root);
    Setup {
        window,
        source,
        disk,
        git,
        locator,
        opener,
        view,
        saved,
    }
}

/// `src/a.rs`, added in commit 2 and changed in commit 1 (newest first);
/// clean (the fixture's working tree changes other files).
fn two_commits(setup: &Setup) {
    setup.source.set_history(
        "src/a.rs",
        vec![
            entry(1, "src/a.rs", ChangeKind::Modified),
            entry(2, "src/a.rs", ChangeKind::Added),
        ],
    );
    setup.source.set_version(&id(2), "src/a.rs", b"one\n");
    setup
        .source
        .set_version(&format!("{}^", id(1)), "src/a.rs", b"one\n");
    setup.source.set_version(&id(1), "src/a.rs", b"one\ntwo\n");
    setup
        .disk
        .0
        .lock()
        .unwrap()
        .insert("src/a.rs".to_owned(), b"one\ntwo\n".to_vec());
}

/// `Cargo.toml`, which the fixture's working tree changed, with one commit.
fn dirty_file(setup: &Setup) {
    setup.source.set_history(
        "Cargo.toml",
        vec![entry(3, "Cargo.toml", ChangeKind::Added)],
    );
    setup
        .source
        .set_version(&id(3), "Cargo.toml", b"[package]\n");
    setup.disk.0.lock().unwrap().insert(
        "Cargo.toml".to_owned(),
        b"[package]\nname = \"x\"\n".to_vec(),
    );
}

#[test]
fn previous_revision_of_a_clean_file_compares_its_last_two_commits() {
    let setup = setup();
    two_commits(&setup);
    setup.ask(FileTreeAction::OpenChangesPrevious, "src/a.rs", false);
    let bridge = setup.bridge();
    assert!(bridge.get_open());
    assert_eq!(bridge.get_mode(), SlintMode::Compare);
    assert_eq!(bridge.get_load(), SlintLoad::Ready);
    assert_eq!(bridge.get_left_kind(), FileSideKind::Commit);
    assert_eq!(
        bridge.get_left_title(),
        format!("{} · change 2", &id(2)[..7])
    );
    assert_eq!(bridge.get_right_kind(), FileSideKind::Commit);
    assert_eq!(setup.diff(), [" one", "+two"]);
    assert!(bridge.get_can_swap());
    bridge.invoke_swap();
    assert_eq!(setup.diff(), [" one", "-two"]);
    assert_eq!(
        bridge.get_left_title(),
        format!("{} · change 1", &id(1)[..7])
    );
    bridge.invoke_close();
    assert!(!bridge.get_open());
}

#[test]
fn previous_revision_of_a_changed_file_compares_the_disk_with_its_last_commit() {
    let setup = setup();
    dirty_file(&setup);
    setup.ask(FileTreeAction::OpenChangesPrevious, "Cargo.toml", false);
    let bridge = setup.bridge();
    assert_eq!(bridge.get_left_kind(), FileSideKind::Commit);
    assert_eq!(bridge.get_right_kind(), FileSideKind::Working);
    assert_eq!(setup.diff(), [" [package]", "+name = \"x\""]);
}

#[test]
fn a_file_never_committed_has_nothing_to_compare() {
    let setup = setup();
    setup.ask(FileTreeAction::OpenChangesPrevious, "new.rs", false);
    assert_eq!(setup.bridge().get_load(), SlintLoad::Empty);
    // Folders have no "Open Changes".
    setup.view.close();
    setup.ask(FileTreeAction::OpenChangesPrevious, "src", true);
    assert!(!setup.bridge().get_open());
}

#[test]
fn unreadable_versions_and_failures_are_shown_and_retried() {
    let setup = setup();
    two_commits(&setup);
    setup
        .source
        .set_version(&id(1), "src/a.rs", b"\0\x01binary");
    setup.ask(FileTreeAction::OpenChangesPrevious, "src/a.rs", false);
    assert_eq!(setup.bridge().get_load(), SlintLoad::Failed);
    assert_eq!(setup.bridge().get_problem(), SlintProblem::NotText);

    setup.source.fail.store(true, Ordering::SeqCst);
    setup.ask(FileTreeAction::FileHistory, "src/a.rs", false);
    assert_eq!(setup.bridge().get_load(), SlintLoad::Failed);
    assert_eq!(setup.bridge().get_problem(), SlintProblem::Failed);
    setup.source.fail.store(false, Ordering::SeqCst);
    setup.bridge().invoke_retry();
    assert_eq!(setup.bridge().get_load(), SlintLoad::Ready);
    assert_eq!(setup.bridge().get_history().row_count(), 2);
}

#[test]
fn the_revision_picker_lists_the_files_commits_and_compares_with_the_disk() {
    let setup = setup();
    two_commits(&setup);
    setup
        .disk
        .0
        .lock()
        .unwrap()
        .insert("src/a.rs".to_owned(), b"one\ntwo\nthree\n".to_vec());
    setup.ask(FileTreeAction::OpenChangesRevision, "src/a.rs", false);
    let bridge = setup.bridge();
    assert!(bridge.get_picker_open());
    assert_eq!(bridge.get_picker_kind(), FilePickerKind::Commits);
    assert!(!bridge.get_picker_loading());
    assert_eq!(setup.picker_labels(), [&id(1)[..7], &id(2)[..7]]);
    assert_eq!(bridge.get_picker_selected(), 0);
    bridge.invoke_picker_filter("change 2".into());
    assert_eq!(setup.picker_labels(), [&id(2)[..7]]);
    bridge.invoke_picker_confirmed(1);
    assert!(!bridge.get_picker_open());
    assert_eq!(bridge.get_mode(), SlintMode::Compare);
    assert_eq!(
        bridge.get_left_title(),
        format!("{} · change 2", &id(2)[..7])
    );
    assert_eq!(bridge.get_right_kind(), FileSideKind::Working);
    assert_eq!(setup.diff(), [" one", "+two", "+three"]);
}

#[test]
fn the_branch_picker_lists_branches_and_tags_under_headings() {
    let setup = setup();
    two_commits(&setup);
    setup
        .source
        .set_version("refs/tags/v2.4.0", "src/a.rs", b"zero\n");
    setup.ask(FileTreeAction::OpenChangesRef, "src/a.rs", false);
    let bridge = setup.bridge();
    assert_eq!(bridge.get_picker_kind(), FilePickerKind::Refs);
    let labels = setup.picker_labels();
    assert_eq!(labels[0], "#");
    assert!(labels.contains(&"origin/main".to_owned()));
    assert_eq!(labels.iter().filter(|label| *label == "#").count(), 3);
    bridge.invoke_picker_filter("v2.4".into());
    let items = bridge.get_picker_items();
    assert_eq!(setup.picker_labels(), ["#", "v2.4.0"]);
    let item = items.row_data(1).unwrap().item;
    bridge.invoke_picker_confirmed(item);
    assert_eq!(bridge.get_left_kind(), FileSideKind::Reference);
    assert_eq!(bridge.get_left_title(), "v2.4.0");
    assert_eq!(setup.diff(), ["-zero", "+one", "+two"]);

    setup.ask(FileTreeAction::OpenChangesRef, "src/a.rs", false);
    bridge.invoke_picker_cancelled();
    assert!(!bridge.get_picker_open());
}

#[test]
fn history_shows_uncommitted_changes_first_and_each_commits_versions() {
    let setup = setup();
    dirty_file(&setup);
    setup.source.set_history(
        "Cargo.toml",
        vec![
            entry(1, "Cargo.toml", ChangeKind::Modified),
            entry(3, "Cargo.toml", ChangeKind::Added),
        ],
    );
    setup
        .source
        .set_version(&id(1), "Cargo.toml", b"[package]\n");
    setup
        .source
        .set_version(&format!("{}^", id(1)), "Cargo.toml", b"[pkg]\n");
    setup.ask(FileTreeAction::FileHistory, "Cargo.toml", false);
    let bridge = setup.bridge();
    assert_eq!(bridge.get_mode(), SlintMode::History);
    let rows = bridge.get_history();
    assert_eq!(rows.row_count(), 3);
    assert!(rows.row_data(0).unwrap().uncommitted);
    assert!(rows.row_data(0).unwrap().selected);
    assert_eq!(bridge.get_history_selected(), 0);
    assert_eq!(setup.diff(), [" [package]", "+name = \"x\""]);

    bridge.invoke_history_row_selected(1);
    assert_eq!(setup.diff(), ["-[pkg]", "+[package]"]);
    // The added file's first commit compares with nothing.
    bridge.invoke_history_row_selected(2);
    assert_eq!(setup.diff(), ["+[package]"]);

    bridge.invoke_history_view_selected(crate::ui::FileHistoryViewChoice::File);
    assert_eq!(bridge.get_detail_load(), SlintLoad::Ready);
    let lines = bridge.get_file_lines();
    assert_eq!(lines.row_count(), 1);
    assert_eq!(lines.row_data(0).unwrap().text, "[package]");
    assert_eq!(
        setup.saved.borrow().last().unwrap().view,
        FileHistoryView::File
    );

    *setup.source.blame.lock().unwrap() = vec![BlameLine {
        line: 1,
        commit_id: Some(id(1)),
        author: Identity::new("Ann", "ann@example.com"),
        authored: LocalTime::new(NOW, 0),
        summary: "change 1".to_owned(),
        text: "[package]".to_owned(),
    }];
    bridge.invoke_history_view_selected(crate::ui::FileHistoryViewChoice::Blame);
    assert_eq!(*setup.source.blamed.lock().unwrap(), [Some(id(3))]);
    let blame = bridge.get_blame_lines();
    assert_eq!(blame.row_data(0).unwrap().row, 1);
    bridge.invoke_blame_row_selected(1);
    assert_eq!(bridge.get_history_selected(), 1);
    assert_eq!(
        setup
            .source
            .blamed
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .as_deref(),
        Some(id(1).as_str())
    );
    // The uncommitted row blames the file on disk.
    bridge.invoke_history_row_selected(0);
    assert_eq!(*setup.source.blamed.lock().unwrap().last().unwrap(), None);
    // Out of range: nothing changes.
    bridge.invoke_history_row_selected(9);
    assert_eq!(bridge.get_history_selected(), 0);
}

#[test]
fn a_deleted_version_is_reported_missing_in_the_file_view() {
    let setup = setup();
    setup
        .source
        .set_history("gone.rs", vec![entry(1, "gone.rs", ChangeKind::Deleted)]);
    setup.view.set_history_view(FileHistoryView::File);
    setup.ask(FileTreeAction::FileHistory, "gone.rs", false);
    assert_eq!(setup.bridge().get_detail_load(), SlintLoad::Failed);
    assert_eq!(setup.bridge().get_detail_problem(), SlintProblem::Missing);
}

#[test]
fn folder_history_lists_the_files_changed_inside_it() {
    let setup = setup();
    setup
        .source
        .set_history("src", vec![entry(1, "src", ChangeKind::Modified)]);
    setup.ask(FileTreeAction::FileHistory, "src", true);
    let bridge = setup.bridge();
    assert!(bridge.get_folder());
    // The fixture's working tree changes files in `src`: uncommitted first.
    assert!(bridge.get_history().row_data(0).unwrap().uncommitted);
    let files = bridge.get_folder_files();
    let names: Vec<String> = files.iter().map(|file| file.name.to_string()).collect();
    assert_eq!(names, ["oldLog.tsx", "Diff.tsx"]);
    assert!(files.row_data(0).unwrap().selected);
    assert!(!setup.diff().is_empty());
    bridge.invoke_folder_file_selected(1);
    assert!(bridge.get_folder_files().row_data(1).unwrap().selected);
    assert_eq!(
        setup.git.diffs_requested.lock().unwrap().last().unwrap(),
        "src/ui/Diff.tsx"
    );
    // The folder's commit.
    bridge.invoke_history_row_selected(1);
    assert_eq!(bridge.get_folder_files().row_count(), 2);
}

#[test]
fn the_timeline_charts_commits_and_opens_them_in_the_history() {
    let setup = setup();
    two_commits(&setup);
    setup.ask(FileTreeAction::Timeline, "src/a.rs", false);
    let bridge = setup.bridge();
    assert_eq!(bridge.get_mode(), SlintMode::Timeline);
    assert_eq!(bridge.get_load(), SlintLoad::Ready);
    assert_eq!(bridge.get_lanes().row_count(), 1);
    let points = bridge.get_points();
    assert_eq!(points.row_count(), 2);
    assert!(!bridge.get_timeline_dirty());
    bridge.invoke_timeline_range_selected(crate::ui::TimelineRangeChoice::Month);
    assert_eq!(
        setup.saved.borrow().last().unwrap().timeline_range,
        TimelineRange::Month
    );
    let newest = points.row_data(1).unwrap();
    bridge.invoke_timeline_point_activated(newest.row);
    assert_eq!(bridge.get_mode(), SlintMode::History);
    assert_eq!(bridge.get_history_selected(), newest.row);
    bridge.invoke_show_timeline();
    assert_eq!(bridge.get_mode(), SlintMode::Timeline);
    bridge.invoke_show_history();
    assert_eq!(bridge.get_mode(), SlintMode::History);
    assert_eq!(bridge.get_history_selected(), 0);
}

#[test]
fn history_from_a_comparison_selects_the_compared_commit() {
    let setup = setup();
    two_commits(&setup);
    setup.ask(FileTreeAction::OpenChangesPrevious, "src/a.rs", false);
    setup.bridge().invoke_show_history();
    assert_eq!(setup.bridge().get_mode(), SlintMode::History);
    assert_eq!(setup.bridge().get_history_selected(), 1);
}

#[test]
fn long_histories_load_more_pages() {
    let setup = setup();
    let entries = (1..=u32::try_from(FILE_HISTORY_PAGE).unwrap() + 1)
        .map(|n| entry(n, "big.rs", ChangeKind::Modified))
        .collect();
    setup.source.set_history("big.rs", entries);
    setup.ask(FileTreeAction::FileHistory, "big.rs", false);
    let bridge = setup.bridge();
    assert!(bridge.get_has_more());
    assert_eq!(bridge.get_history().row_count(), FILE_HISTORY_PAGE);
    bridge.invoke_load_more();
    assert!(!bridge.get_has_more());
    assert!(!bridge.get_loading_more());
    assert_eq!(bridge.get_history().row_count(), FILE_HISTORY_PAGE + 1);
}

#[test]
fn side_by_side_and_full_file_options_apply_to_the_view() {
    let setup = setup();
    two_commits(&setup);
    setup.ask(FileTreeAction::OpenChangesPrevious, "src/a.rs", false);
    assert_eq!(setup.bridge().get_split_diff().row_count(), 0);
    setup.view.set_diff_view(DiffViewPreference {
        context: DiffContext::FullFile,
        layout: DiffLayout::SideBySide,
    });
    assert!(setup.bridge().get_split_diff().row_count() > 0);
    assert_eq!(setup.diff(), [" one", "+two"]);
}

#[test]
fn open_remotely_opens_the_file_on_the_upstream_a_tag_or_the_commit() {
    let setup = setup();
    *setup.locator.upstream.lock().unwrap() = Some("origin/main".to_owned());
    setup.ask(FileTreeAction::OpenRemote, "src/a.rs", false);
    setup.ask(FileTreeAction::OpenRemote, "src", true);
    setup.ask(FileTreeAction::OpenRemoteCommit, "src/a.rs", false);
    assert_eq!(
        *setup.opener.opened.lock().unwrap(),
        [
            "https://github.com/octo/repo/blob/main/src/a.rs",
            "https://github.com/octo/repo/tree/main/src",
            "https://github.com/octo/repo/blob/5d02e7a/src/a.rs",
        ]
    );

    // Without an upstream it asks for a branch or tag.
    *setup.locator.upstream.lock().unwrap() = None;
    setup.ask(FileTreeAction::OpenRemote, "src/a.rs", false);
    let bridge = setup.bridge();
    assert!(bridge.get_picker_open());
    assert_eq!(bridge.get_picker_kind(), FilePickerKind::Remote);
    bridge.invoke_picker_filter("v2.3.1".into());
    let item = bridge.get_picker_items().row_data(1).unwrap().item;
    bridge.invoke_picker_confirmed(item);
    assert_eq!(
        setup.opener.opened.lock().unwrap().last().unwrap(),
        "https://github.com/octo/repo/blob/v2.3.1/src/a.rs"
    );
    // The view itself stays closed.
    assert!(!bridge.get_open());
}

#[test]
fn open_remotely_failures_are_reported() {
    let setup = setup();
    *setup.locator.upstream.lock().unwrap() = Some("origin/main".to_owned());
    setup.opener.fail.store(true, Ordering::SeqCst);
    setup.ask(FileTreeAction::OpenRemote, "src/a.rs", false);
    setup.locator.unknown_host.store(true, Ordering::SeqCst);
    setup.ask(FileTreeAction::OpenRemote, "src/a.rs", false);
    assert_eq!(
        setup.toasts(),
        [SlintToast::LinkOpenFailed, SlintToast::RemoteOpenFailed]
    );
}

#[test]
fn reloading_the_repository_keeps_the_view_and_its_selection() {
    let setup = setup();
    two_commits(&setup);
    setup.ask(FileTreeAction::FileHistory, "src/a.rs", false);
    setup.bridge().invoke_history_row_selected(1);
    setup.view.repository_opened();
    assert!(setup.bridge().get_open());
    assert_eq!(setup.bridge().get_history_selected(), 1);
}

fn file_view_exists(window: &MainWindow) -> bool {
    i_slint_backend_testing::ElementHandle::find_by_element_type_name(window, "FileView")
        .next()
        .is_some()
}

#[test]
fn the_view_fades_in_over_the_history_and_is_removed_after_fading_out() {
    let setup = setup();
    two_commits(&setup);
    assert!(!file_view_exists(&setup.window));
    setup.ask(FileTreeAction::FileHistory, "src/a.rs", false);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(80));
    assert!(file_view_exists(&setup.window));
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(200));
    assert!(file_view_exists(&setup.window));
    setup.bridge().invoke_close();
    // Still fading out…
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(80));
    assert!(file_view_exists(&setup.window));
    // …then gone, so it leaves the accessibility tree.
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(200));
    assert!(!file_view_exists(&setup.window));
}

#[test]
fn the_embedded_editor_shows_comparisons_files_and_blames() {
    let setup = setup();
    let code = crate::code_surface_controller::tests::setup(&setup.window);
    setup.view.set_code(Rc::clone(&code.code));
    two_commits(&setup);
    let line = |line, commit: Option<&str>, text: &str| BlameLine {
        line,
        commit_id: commit.map(str::to_owned),
        author: Identity::new("Ann", "ann@example.com"),
        authored: LocalTime::new(NOW, 0),
        summary: String::new(),
        text: text.into(),
    };
    *setup.source.blame.lock().unwrap() = vec![line(1, Some(&id(2)), "one"), line(2, None, "two")];
    setup.ask(FileTreeAction::OpenChangesPrevious, "src/a.rs", false);
    code.ready(&setup.window, CodePane::File);
    assert!(matches!(
        code.surface.content(),
        Some(CodeContent::Diff(diff)) if diff.path == "src/a.rs" && diff.actions.is_empty()
    ));

    setup.ask(FileTreeAction::FileHistory, "src/a.rs", false);
    assert!(matches!(code.surface.content(), Some(CodeContent::Diff(_))));
    setup.view.set_history_view(FileHistoryView::File);
    let Some(CodeContent::Document(file)) = code.surface.content() else {
        panic!("a file");
    };
    assert_eq!(file.text, "one\ntwo\n");
    assert!(file.read_only);

    setup.view.set_history_view(FileHistoryView::Blame);
    let Some(CodeContent::Blame(file, lines)) = code.surface.content() else {
        panic!("a blame");
    };
    assert_eq!(file.text, "one\ntwo");
    assert!(lines[0].label.starts_with(&id(2)[..7]));
    assert_eq!(lines[1].label, "Not committed yet");
    crate::code_surface_controller::tests::settle();
    code.surface
        .report(CodeSurfaceEvent::BlameRow(lines[0].row.expect("a row")));
    assert_eq!(
        *setup.source.blamed.lock().unwrap().last().unwrap(),
        Some(id(2))
    );

    setup.view.close();
    assert!(!code.code.is_embedded(CodePane::File));
}

#[test]
fn images_are_previewed_instead_of_the_not_text_message() {
    use cherry_git_application::MediaRole;

    use crate::code_surface_controller::tests::{PICTURE, roles};

    let setup = setup();
    let code = crate::code_surface_controller::tests::setup(&setup.window);
    setup.view.set_code(Rc::clone(&code.code));
    two_commits(&setup);
    {
        let mut histories = setup.source.history.lock().unwrap();
        let mut entries = histories["src/a.rs"].clone();
        for entry in &mut entries {
            entry.path = "a.png".into();
        }
        histories.insert("a.png".into(), entries);
    }
    for commit in [id(1), id(2), format!("{}^", id(2)), format!("{}^", id(1))] {
        setup.source.set_version(&commit, "a.png", PICTURE);
    }
    setup.ask(FileTreeAction::FileHistory, "a.png", false);
    code.ready(&setup.window, CodePane::File);
    assert_eq!(setup.bridge().get_detail_problem(), SlintProblem::NotText);
    assert!(code.code.is_embedded(CodePane::File));
    assert_eq!(roles(&code), [MediaRole::Before, MediaRole::After]);

    setup.view.set_history_view(FileHistoryView::File);
    assert_eq!(roles(&code), [MediaRole::Only]);
    setup.view.close();
    assert!(!code.code.is_embedded(CodePane::File));
}
