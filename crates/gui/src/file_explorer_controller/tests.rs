//! Tests for the sidebar's file tree controller.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cherry_git_application::{
    ClipboardError, CommitOptions, FileEntries, FolderOpenError, FolderOpener, GitError,
    LoadFileTree, RemoteLocator, RepositoryFileError, RepositoryListing, WorkingCopy,
};
use cherry_git_domain::{
    ChangeSide, CommitMessage, HunkAction, HunkId, RecentRepositories, WorkingDiff,
    WorkingTreeChanges, WorkingTreeEntry,
};
use slint::{ComponentHandle, Model};

use super::*;
use crate::presenters::fixtures::fixture_snapshot;
use crate::repository_controller::tests::{FakePicker, controller, immediate_spawner};
use crate::ui::{
    ChangesBridge, FileEditorBridge, FileExplorerBridge, FileTreeChangeKind,
    FileTreeLoad as SlintLoad,
};

/// Files listed by git; fails while `fail` is set.
#[derive(Default)]
struct Listing {
    files: Mutex<Vec<String>>,
    fail: Mutex<bool>,
    calls: Mutex<usize>,
}

impl RepositoryListing for Listing {
    fn list_files(&self, _: &Path) -> Result<Vec<String>, GitError> {
        *self.calls.lock().unwrap() += 1;
        if *self.fail.lock().unwrap() {
            return Err(GitError::GitNotFound);
        }
        Ok(self.files.lock().unwrap().clone())
    }
}

/// Fixed uncommitted changes.
#[derive(Default)]
struct Changes(Mutex<Vec<WorkingTreeEntry>>);

impl WorkingCopy for Changes {
    fn changes(&self, _: &Path) -> Result<WorkingTreeChanges, GitError> {
        Ok(WorkingTreeChanges::new(self.0.lock().unwrap().clone()))
    }
    fn diff(
        &self,
        _: &Path,
        _: ChangeSide,
        _: &str,
        _: cherry_git_domain::DiffContext,
    ) -> Result<WorkingDiff, GitError> {
        Ok(WorkingDiff::default())
    }
    fn stage(&self, _: &Path, _: &[String]) -> Result<(), GitError> {
        Ok(())
    }
    fn unstage(&self, _: &Path, _: &[String]) -> Result<(), GitError> {
        Ok(())
    }
    fn discard(&self, _: &Path, _: &[String]) -> Result<(), GitError> {
        Ok(())
    }
    fn apply_hunk(&self, _: &Path, _: &str, _: HunkAction, _: &HunkId) -> Result<(), GitError> {
        Ok(())
    }
    fn commit(&self, _: &Path, _: &CommitMessage, _: CommitOptions) -> Result<String, GitError> {
        Ok(String::new())
    }
    fn head_message(&self, _: &Path) -> Result<Option<String>, GitError> {
        Ok(None)
    }
    fn recent_messages(&self, _: &Path, _: usize) -> Result<Vec<String>, GitError> {
        Ok(Vec::new())
    }
}

/// File changes applied to the listed files; fails while `fail` is set.
struct Disk {
    listing: Arc<Listing>,
    fail: Mutex<bool>,
    trashed: Mutex<Vec<String>>,
}

impl Disk {
    fn files(&self) -> Vec<String> {
        self.listing.files.lock().unwrap().clone()
    }

    fn broken(&self, path: &str) -> Result<(), RepositoryFileError> {
        if *self.fail.lock().unwrap() {
            return Err(RepositoryFileError::Io {
                path: path.to_owned(),
                source: std::io::Error::other("read-only"),
            });
        }
        Ok(())
    }

    fn relocate(&self, from: &str, to: &str, keep: bool) {
        let mut files = self.listing.files.lock().unwrap();
        let moved: Vec<String> = files
            .iter()
            .filter(|file| is_same_or_inside(file, from))
            .map(|file| format!("{to}{}", &file[from.len()..]))
            .collect();
        if !keep {
            files.retain(|file| !is_same_or_inside(file, from));
        }
        files.extend(moved);
        files.sort();
    }
}

impl FileEntries for Disk {
    fn exists(&self, _: &Path, relative: &str) -> Result<bool, RepositoryFileError> {
        Ok(self
            .files()
            .iter()
            .any(|file| is_same_or_inside(file, relative)))
    }
    fn copy(&self, _: &Path, from: &str, to: &str) -> Result<(), RepositoryFileError> {
        self.broken(from)?;
        self.relocate(from, to, true);
        Ok(())
    }
    fn rename(&self, _: &Path, from: &str, to: &str) -> Result<(), RepositoryFileError> {
        self.broken(from)?;
        self.relocate(from, to, false);
        Ok(())
    }
    fn trash(&self, _: &Path, paths: &[String]) -> Result<(), RepositoryFileError> {
        self.broken(&paths[0])?;
        for path in paths {
            self.listing
                .files
                .lock()
                .unwrap()
                .retain(|file| !is_same_or_inside(file, path));
            self.trashed.lock().unwrap().push(path.clone());
        }
        Ok(())
    }
}

#[derive(Default)]
struct FakeClipboard(Mutex<Vec<String>>);

impl Clipboard for FakeClipboard {
    fn read_text(&self) -> Result<Option<String>, ClipboardError> {
        Ok(None)
    }
    fn write_text(&self, text: &str) -> Result<(), ClipboardError> {
        self.0.lock().unwrap().push(text.to_owned());
        Ok(())
    }
}

/// Records revealed paths; fails while `fail` is set.
#[derive(Default)]
struct Revealer {
    revealed: Mutex<Vec<PathBuf>>,
    fail: Mutex<bool>,
}

impl FolderOpener for Revealer {
    fn open(&self, _: &Path) -> Result<(), FolderOpenError> {
        Ok(())
    }
    fn reveal(&self, path: &Path) -> Result<(), FolderOpenError> {
        if *self.fail.lock().unwrap() {
            return Err(FolderOpenError(std::io::Error::other("no file manager")));
        }
        self.revealed.lock().unwrap().push(path.to_owned());
        Ok(())
    }
}

/// Remotes for web links: `origin` on GitHub, `local` a plain path.
#[derive(Default)]
struct Locator {
    upstream: Mutex<Option<String>>,
}

impl RemoteLocator for Locator {
    fn remotes(&self, _: &Path) -> Result<Vec<String>, GitError> {
        Ok(vec!["origin".to_owned(), "local".to_owned()])
    }
    fn remote_url(&self, _: &Path, remote: &str) -> Result<Option<String>, GitError> {
        Ok(Some(match remote {
            "origin" => "git@github.com:octo/repo.git".to_owned(),
            _ => "/srv/repo.git".to_owned(),
        }))
    }
    fn head_upstream(&self, _: &Path) -> Result<Option<String>, GitError> {
        Ok(self.upstream.lock().unwrap().clone())
    }
}

/// What the tree asked of its neighbours.
#[derive(Default)]
struct Asked {
    moved: Vec<(String, String)>,
    removed: Vec<String>,
    discarded: Vec<String>,
    agent: Vec<FileAgentRequest>,
}

struct Setup {
    window: MainWindow,
    listing: Arc<Listing>,
    changes: Arc<Changes>,
    disk: Arc<Disk>,
    clipboard: Arc<FakeClipboard>,
    revealer: Arc<Revealer>,
    locator: Arc<Locator>,
    confirmations: Rc<Confirmations>,
    asked: Rc<RefCell<Asked>>,
    repository: Rc<RepositoryController>,
    explorer: Rc<FileExplorerController>,
    opened: Rc<RefCell<Vec<String>>>,
}

impl Setup {
    fn bridge(&self) -> FileExplorerBridge<'_> {
        self.window.global::<FileExplorerBridge>()
    }

    fn rows(&self) -> Vec<String> {
        let rows = self.bridge().get_rows();
        rows.iter()
            .filter(|row| !row.hidden)
            .map(|row| {
                format!(
                    "{}{}{}",
                    "  ".repeat(usize::try_from(row.depth).unwrap()),
                    row.name,
                    if row.folder { "/" } else { "" }
                )
            })
            .collect()
    }

    fn index_of(&self, path: &str) -> i32 {
        let rows = self.bridge().get_rows();
        i32::try_from(rows.iter().position(|row| row.path == path).unwrap()).unwrap()
    }

    fn show(&self) {
        self.bridge().invoke_show_requested(true);
    }

    fn listings(&self) -> usize {
        *self.listing.calls.lock().unwrap()
    }
}

fn setup(files: &[&str]) -> Setup {
    i_slint_backend_testing::init_no_event_loop();
    let window = MainWindow::new().unwrap();
    let listing = Arc::new(Listing::default());
    *listing.files.lock().unwrap() = files.iter().map(|file| (*file).to_owned()).collect();
    let changes = Arc::new(Changes::default());
    let repository = controller(
        &window,
        Rc::new(FakePicker::default()),
        RecentRepositories::default(),
    );
    let opened = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&opened);
    let disk = Arc::new(Disk {
        listing: Arc::clone(&listing),
        fail: Mutex::new(false),
        trashed: Mutex::default(),
    });
    let clipboard = Arc::new(FakeClipboard::default());
    let revealer = Arc::new(Revealer::default());
    let locator = Arc::new(Locator::default());
    let confirmations = Confirmations::new(window.as_weak());
    let asked = Rc::new(RefCell::new(Asked::default()));
    let (moved, removed, discarded, agent) = (
        Rc::clone(&asked),
        Rc::clone(&asked),
        Rc::clone(&asked),
        Rc::clone(&asked),
    );
    let explorer = FileExplorerController::new(FileExplorerParts {
        window: window.as_weak(),
        load: LoadFileTree::new(Arc::clone(&listing) as _, Arc::clone(&changes) as _),
        worker: Rc::new(RepositoryWorker::inline()),
        spawn: immediate_spawner(),
        repository: Rc::clone(&repository),
        entries: ManageFileEntries::new(Arc::clone(&disk) as _),
        clipboard: Arc::clone(&clipboard) as _,
        reveal: OpenFolder::new(Arc::clone(&revealer) as _),
        remote_file: LocateRemoteFile::new(Arc::clone(&locator) as _),
        toasts: ToastController::new(&window),
        confirmations: Rc::clone(&confirmations),
        links: FileTreeLinks {
            open_in_editor: Rc::new(move |path| sink.borrow_mut().push(path.to_owned())),
            moved: Rc::new(move |from, to| {
                moved
                    .borrow_mut()
                    .moved
                    .push((from.to_owned(), to.to_owned()));
            }),
            removed: Rc::new(move |path| removed.borrow_mut().removed.push(path.to_owned())),
            discard: Rc::new(move |path| discarded.borrow_mut().discarded.push(path.to_owned())),
        },
        collapse_delay: Duration::ZERO,
    });
    explorer.set_agent(Rc::new(move |request| {
        agent.borrow_mut().agent.push(request)
    }));
    wire_file_explorer(&window, &explorer, &repository);
    let picked = Rc::clone(&explorer);
    window
        .global::<ChangesBridge>()
        .on_view_selected(move |_| picked.set_shown(false));
    Setup {
        window,
        listing,
        changes,
        disk,
        clipboard,
        revealer,
        locator,
        confirmations,
        asked,
        repository,
        explorer,
        opened,
    }
}

fn opened(files: &[&str]) -> Setup {
    let setup = setup(files);
    setup.repository.open(fixture_snapshot().root);
    setup
}

#[test]
fn files_are_listed_only_when_the_screen_is_shown() {
    let setup = opened(&["src/main.rs", "README.md"]);
    assert_eq!(setup.listings(), 0);
    setup.show();
    assert_eq!(setup.listings(), 1);
    assert_eq!(setup.bridge().get_load(), SlintLoad::Ready);
    assert_eq!(setup.rows(), vec!["src/", "README.md"]);
    assert_eq!(setup.bridge().get_file_count(), 2);
}

#[test]
fn the_tree_shows_in_the_sidebar_without_changing_the_screen() {
    let setup = opened(&["a"]);
    let screen = setup.window.global::<ChangesBridge>().get_active_view();
    assert!(!setup.bridge().get_shown());
    setup.show();
    assert!(setup.bridge().get_shown());
    assert_eq!(
        setup.window.global::<ChangesBridge>().get_active_view(),
        screen
    );
    setup.bridge().invoke_show_requested(false);
    assert!(!setup.bridge().get_shown());
    // Hidden, file changes are not listed.
    setup.explorer.files_changed();
    assert_eq!(setup.listings(), 1);
}

#[test]
fn the_tree_stays_shown_for_another_repository() {
    let setup = opened(&["a"]);
    setup.show();
    let mut other = fixture_snapshot().root;
    other.push("other");
    setup.repository.open(other);
    assert!(setup.bridge().get_shown());
}

#[test]
fn clicking_a_folder_opens_and_closes_it() {
    let setup = opened(&["src/main.rs", "src/lib.rs", "top.txt"]);
    setup.show();
    setup.bridge().invoke_row_clicked(setup.index_of("src"));
    assert_eq!(
        setup.rows(),
        vec!["src/", "  lib.rs", "  main.rs", "top.txt"]
    );
    let rows = setup.bridge().get_rows();
    assert!(rows.row_data(0).unwrap().expanded);
    assert!(rows.row_data(0).unwrap().selected);
    setup.bridge().invoke_row_clicked(0);
    assert_eq!(setup.rows(), vec!["src/", "top.txt"]);
    // Removed once closed (no delay in tests), not just hidden.
    assert_eq!(setup.bridge().get_rows().row_count(), 2);
}

#[test]
fn activating_a_file_opens_it_in_the_editor() {
    let setup = opened(&["notes.md", "src/a.rs"]);
    setup.show();
    setup
        .bridge()
        .invoke_row_activated(setup.index_of("notes.md"));
    assert_eq!(*setup.opened.borrow(), vec!["notes.md".to_owned()]);
    // A folder opens instead.
    setup.bridge().invoke_row_activated(setup.index_of("src"));
    assert_eq!(setup.rows(), vec!["src/", "  a.rs", "notes.md"]);
    assert_eq!(setup.opened.borrow().len(), 1);
}

#[test]
fn changed_files_are_marked() {
    let setup = opened(&["src/a.rs", "b.rs"]);
    *setup.changes.0.lock().unwrap() = vec![
        WorkingTreeEntry::untracked("src/a.rs"),
        WorkingTreeEntry::conflict("b.rs"),
    ];
    setup.show();
    let rows = setup.bridge().get_rows();
    let folder = rows.row_data(0).unwrap();
    assert_eq!(folder.changed_inside, 1);
    let file = rows.row_data(1).unwrap();
    assert_eq!(file.change, FileTreeChangeKind::Conflicted);
    assert_eq!(setup.bridge().get_changed_count(), 2);
}

#[test]
fn a_folders_change_count_sits_at_the_row_end() {
    use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};

    let setup = opened(&["src/a.rs", "b.rs"]);
    *setup.changes.0.lock().unwrap() = vec![WorkingTreeEntry::untracked("src/a.rs")];
    setup.window.show().unwrap();
    setup.show();
    mock_elapsed_time(Duration::from_millis(400));
    let row = ElementHandle::find_by_element_type_name(&setup.window, "FileTreeRow")
        .find(|row| {
            row.accessible_label()
                .is_some_and(|label| label.starts_with("Folder src"))
        })
        .expect("src row");
    let count: Vec<_> =
        ElementHandle::find_by_element_id(&setup.window, "FileTreeRow::changed-inside-count")
            .collect();
    assert_eq!(count.len(), 1);
    let row_end = row.absolute_position().x + row.size().width;
    let count_end = count[0].absolute_position().x + count[0].size().width;
    // Only the row's end padding lies after the count, not the free space.
    assert!(
        row_end - count_end < 12.0,
        "count ends at {count_end}, row at {row_end}"
    );
}

#[test]
fn keyboard_moves_the_selection_and_opens_folders() {
    let setup = opened(&["src/a.rs", "z.txt"]);
    setup.show();
    let bridge = setup.bridge();
    bridge.invoke_move_selection(1);
    assert_eq!(bridge.get_selected_index(), 0);
    bridge.invoke_expand_selected(true);
    assert_eq!(setup.rows(), vec!["src/", "  a.rs", "z.txt"]);
    bridge.invoke_move_selection(1);
    assert_eq!(bridge.get_selected_index(), 1);
    // Left on a file selects its folder; Left again closes it.
    bridge.invoke_expand_selected(false);
    assert_eq!(bridge.get_selected_index(), 0);
    bridge.invoke_expand_selected(false);
    assert_eq!(setup.rows(), vec!["src/", "z.txt"]);
    bridge.invoke_move_selection(5);
    assert_eq!(bridge.get_selected_index(), 1);
    bridge.invoke_move_selection(-9);
    assert_eq!(bridge.get_selected_index(), 0);
}

#[test]
fn closing_the_editor_returns_the_keyboard_to_the_tree() {
    use i_slint_backend_testing::mock_elapsed_time;
    use slint::platform::WindowEvent;

    let setup = opened(&["a.md", "b.md", "c.md"]);
    setup.window.show().unwrap();
    setup.show();
    mock_elapsed_time(Duration::from_millis(400));
    let press = |key: slint::SharedString| {
        let window = setup.window.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text: key });
    };
    press(slint::platform::Key::DownArrow.into());
    assert_eq!(setup.bridge().get_selected_index(), 0);
    press(slint::platform::Key::Return.into());
    assert_eq!(*setup.opened.borrow(), vec!["a.md".to_owned()]);

    // The editor opens over the tree, takes the keyboard, then Escape
    // closes it.
    let editor = setup.window.global::<FileEditorBridge>();
    editor.set_open(true);
    mock_elapsed_time(Duration::from_millis(400));
    editor.set_open(false);
    mock_elapsed_time(Duration::from_millis(400));

    press(slint::platform::Key::DownArrow.into());
    assert_eq!(setup.bridge().get_selected_index(), 1);
}

#[test]
fn listing_failures_offer_a_retry() {
    let setup = opened(&["a"]);
    *setup.listing.fail.lock().unwrap() = true;
    setup.show();
    assert_eq!(setup.bridge().get_load(), SlintLoad::Failed);
    *setup.listing.fail.lock().unwrap() = false;
    setup.bridge().invoke_refresh();
    assert_eq!(setup.bridge().get_load(), SlintLoad::Ready);
}

#[test]
fn an_empty_repository_says_so() {
    let setup = opened(&[]);
    setup.show();
    assert_eq!(setup.bridge().get_load(), SlintLoad::Empty);
}

#[test]
fn file_changes_relist_only_while_shown() {
    let setup = opened(&["a"]);
    setup.explorer.files_changed();
    assert_eq!(setup.listings(), 0);
    setup.show();
    setup.listing.files.lock().unwrap().push("b".to_owned());
    setup.explorer.files_changed();
    assert_eq!(setup.listings(), 2);
    assert_eq!(setup.rows(), vec!["a", "b"]);
}

#[test]
fn reloading_the_repository_keeps_open_folders() {
    let setup = opened(&["src/a.rs"]);
    setup.show();
    setup.bridge().invoke_row_clicked(0);
    setup.repository.reload();
    assert_eq!(setup.rows(), vec!["src/", "  a.rs"]);
}

#[test]
fn the_sidebar_swaps_its_sections_for_the_tree() {
    use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};

    let setup = opened(&["notes.md"]);
    setup.window.show().unwrap();
    let refresh =
        || ElementHandle::find_by_accessible_label(&setup.window, "Refresh files").count();
    assert_eq!(refresh(), 0);
    setup.show();
    mock_elapsed_time(Duration::from_millis(400));
    assert_eq!(refresh(), 1);
    // The close button shows the sections again, once faded out.
    let close: Vec<_> =
        ElementHandle::find_by_accessible_label(&setup.window, "Close files").collect();
    assert_eq!(close.len(), 1);
    close[0].invoke_accessible_default_action();
    assert!(!setup.bridge().get_shown());
    mock_elapsed_time(Duration::from_millis(400));
    assert_eq!(refresh(), 0);
}

#[test]
fn only_files_is_highlighted_while_the_tree_is_shown() {
    use i_slint_backend_testing::{ElementHandle, mock_elapsed_time};

    let setup = opened(&["notes.md"]);
    setup.window.show().unwrap();
    let selected = |label: &str| {
        ElementHandle::find_by_accessible_label(&setup.window, label)
            .find_map(|element| element.accessible_item_selected())
            .unwrap_or(false)
    };
    assert!(selected("History"));
    assert!(!selected("Files"));
    setup.show();
    mock_elapsed_time(Duration::from_millis(400));
    assert!(selected("Files"));
    assert!(!selected("History"));
}

#[test]
fn hidden_entries_leave_the_sidebar() {
    use i_slint_backend_testing::ElementHandle;

    let setup = opened(&["notes.md"]);
    setup.window.show().unwrap();
    let rows = |label: &str| {
        ElementHandle::find_by_accessible_label(&setup.window, label)
            .filter(|element| element.accessible_item_selected().is_some())
            .count()
    };
    assert_eq!(rows("Files"), 1);
    assert_eq!(rows("Dashboard"), 1);
    setup.repository.set_files_offered(false);
    setup.repository.set_dashboard_offered(false);
    assert_eq!(rows("Files"), 0);
    assert_eq!(rows("Dashboard"), 0);
    assert_eq!(rows("History"), 1);
    setup.repository.set_files_offered(true);
    setup.repository.set_dashboard_offered(true);
    assert_eq!(rows("Files"), 1);
    assert_eq!(rows("Dashboard"), 1);
}

#[test]
fn picking_a_screen_shows_the_sections_again() {
    let setup = opened(&["a"]);
    setup.show();
    setup
        .window
        .global::<ChangesBridge>()
        .invoke_view_selected(crate::ui::ActiveView::Changes);
    assert!(!setup.bridge().get_shown());
}

// ── Context menu ─────────────────────────────────────────────────────────

impl Setup {
    fn act(&self, action: crate::ui::FileTreeAction, path: &str) {
        self.bridge().invoke_row_action(action, self.index_of(path));
    }

    fn row_data(&self, path: &str) -> crate::ui::FileTreeRowData {
        let rows = self.bridge().get_rows();
        rows.iter().find(|row| row.path == path).unwrap()
    }

    fn toasts(&self) -> Vec<crate::ui::ToastMessage> {
        let toasts = self.window.get_toasts();
        (0..toasts.row_count())
            .filter_map(|row| toasts.row_data(row))
            .map(|toast| toast.message)
            .collect()
    }
}

fn shown(files: &[&str]) -> Setup {
    let setup = opened(files);
    setup.show();
    setup
}

use crate::ui::{FileNameProblem, FileTreeAction as Action, ToastMessage as SlintToast};

#[test]
fn rename_edits_the_name_in_place_and_renames() {
    let setup = shown(&["a.md", "b.md"]);
    setup.act(Action::Rename, "a.md");
    assert!(setup.bridge().get_renaming());
    assert!(setup.row_data("a.md").renaming);
    assert!(setup.row_data("a.md").selected);
    setup.bridge().invoke_rename_edited("".into());
    assert_eq!(setup.bridge().get_rename_problem(), FileNameProblem::Empty);
    setup.bridge().invoke_rename_edited("c/d".into());
    assert_eq!(
        setup.bridge().get_rename_problem(),
        FileNameProblem::InvalidCharacter
    );
    // A refused name keeps the field open.
    setup.bridge().invoke_rename_finished("..".into(), true);
    assert_eq!(
        setup.bridge().get_rename_problem(),
        FileNameProblem::Reserved
    );
    assert!(setup.bridge().get_renaming());

    setup.bridge().invoke_rename_finished("c.md".into(), true);
    assert!(!setup.bridge().get_renaming());
    assert_eq!(setup.disk.files(), ["b.md", "c.md"]);
    assert_eq!(setup.rows(), ["b.md", "c.md"]);
    assert!(setup.row_data("c.md").selected);
    assert_eq!(
        setup.asked.borrow().moved,
        [("a.md".to_owned(), "c.md".to_owned())]
    );
}

#[test]
fn rename_to_a_taken_name_keeps_editing_and_cancel_stops() {
    let setup = shown(&["a.md", "b.md"]);
    setup.act(Action::Rename, "a.md");
    setup.bridge().invoke_rename_finished("b.md".into(), true);
    assert!(setup.bridge().get_renaming());
    assert_eq!(setup.bridge().get_rename_problem(), FileNameProblem::Taken);
    setup
        .bridge()
        .invoke_rename_finished("whatever".into(), false);
    assert!(!setup.bridge().get_renaming());
    assert_eq!(setup.bridge().get_rename_problem(), FileNameProblem::None);
    assert_eq!(setup.disk.files(), ["a.md", "b.md"]);
    // Finishing again does nothing.
    setup.bridge().invoke_rename_finished("c.md".into(), true);
    setup.bridge().invoke_rename_edited("c.md".into());
    assert_eq!(setup.disk.files(), ["a.md", "b.md"]);
}

#[test]
fn renaming_a_folder_keeps_it_open_and_failures_show_a_toast() {
    let setup = shown(&["src/a.rs", "z.md"]);
    setup.act(Action::Open, "src");
    setup.act(Action::Rename, "src");
    setup.bridge().invoke_rename_finished("lib".into(), true);
    assert_eq!(setup.rows(), ["lib/", "  a.rs", "z.md"]);

    *setup.disk.fail.lock().unwrap() = true;
    setup.act(Action::Rename, "z.md");
    setup.bridge().invoke_rename_finished("y.md".into(), true);
    assert!(!setup.bridge().get_renaming());
    assert_eq!(setup.toasts(), [SlintToast::RenameFailed]);
}

#[test]
fn cut_and_paste_moves_into_the_folder() {
    let setup = shown(&["a.md", "docs/b.md", "src/x.rs"]);
    assert!(!setup.bridge().get_can_paste());
    setup.act(Action::Cut, "a.md");
    assert!(setup.bridge().get_can_paste());
    assert!(setup.row_data("a.md").cut);
    assert!(!setup.row_data("docs").cut);
    setup.act(Action::Paste, "docs");
    assert_eq!(setup.disk.files(), ["docs/a.md", "docs/b.md", "src/x.rs"]);
    // The folder opens to show the moved file, which is selected.
    assert_eq!(setup.rows(), ["docs/", "  a.md", "  b.md", "src/"]);
    assert!(setup.row_data("docs/a.md").selected);
    assert!(!setup.bridge().get_can_paste());
    assert_eq!(
        setup.asked.borrow().moved,
        [("a.md".to_owned(), "docs/a.md".to_owned())]
    );
}

#[test]
fn copy_and_paste_on_a_file_copies_next_to_it_and_can_repeat() {
    let setup = shown(&["a.md", "b.md"]);
    setup.act(Action::Copy, "a.md");
    assert!(!setup.row_data("a.md").cut);
    setup.act(Action::Paste, "b.md");
    setup.act(Action::Paste, "b.md");
    assert_eq!(
        setup.disk.files(),
        ["a copy 2.md", "a copy.md", "a.md", "b.md"]
    );
    assert!(setup.bridge().get_can_paste());
    assert!(setup.asked.borrow().moved.is_empty());
}

#[test]
fn pasting_a_folder_into_itself_or_failing_shows_a_toast() {
    let setup = shown(&["src/a/x.rs", "z.md"]);
    setup.act(Action::Open, "src");
    setup.act(Action::Cut, "src");
    setup.act(Action::Paste, "src/a");
    assert_eq!(setup.toasts(), [SlintToast::PasteIntoItself]);
    assert_eq!(setup.disk.files(), ["src/a/x.rs", "z.md"]);

    setup.act(Action::Copy, "z.md");
    *setup.disk.fail.lock().unwrap() = true;
    setup.act(Action::Paste, "src");
    assert_eq!(
        setup.toasts(),
        [SlintToast::PasteIntoItself, SlintToast::PasteFailed]
    );
}

#[test]
fn delete_asks_then_moves_to_the_trash() {
    use crate::ui::ConfirmKind as SlintConfirm;

    let setup = shown(&["a.md", "src/x.rs"]);
    setup.act(Action::Cut, "src");
    setup.act(Action::Delete, "src");
    assert!(setup.window.get_confirm_open());
    assert_eq!(setup.window.get_confirm().kind, SlintConfirm::TrashFolder);
    assert_eq!(setup.window.get_confirm().arg, "src");
    setup.confirmations.cancel();
    assert!(setup.disk.trashed.lock().unwrap().is_empty());

    setup.act(Action::Delete, "src");
    setup.confirmations.accept(false);
    assert_eq!(*setup.disk.trashed.lock().unwrap(), ["src"]);
    assert_eq!(setup.rows(), ["a.md"]);
    assert_eq!(setup.asked.borrow().removed, ["src"]);
    // The cut folder is gone, so there is nothing to paste.
    assert!(!setup.bridge().get_can_paste());

    setup.act(Action::Delete, "a.md");
    assert_eq!(setup.window.get_confirm().kind, SlintConfirm::TrashFile);
    *setup.disk.fail.lock().unwrap() = true;
    setup.confirmations.accept(false);
    assert_eq!(setup.toasts(), [SlintToast::TrashFailed]);
}

#[test]
fn copy_path_and_reveal_use_the_system() {
    let setup = shown(&["src/x.rs"]);
    setup.act(Action::Open, "src");
    let expected = fixture_snapshot().root.join("src").join("x.rs");
    setup.act(Action::CopyPath, "src/x.rs");
    setup.act(Action::CopyRelativePath, "src/x.rs");
    assert_eq!(
        *setup.clipboard.0.lock().unwrap(),
        [expected.display().to_string(), "src/x.rs".to_owned()]
    );
    setup.act(Action::Reveal, "src/x.rs");
    assert_eq!(*setup.revealer.revealed.lock().unwrap(), [expected]);
    *setup.revealer.fail.lock().unwrap() = true;
    setup.act(Action::Reveal, "src");
    assert_eq!(setup.toasts(), [SlintToast::FolderOpenFailed]);
}

#[test]
fn discard_is_offered_for_changed_files_that_are_not_conflicted() {
    let setup = opened(&["a.md", "b.md", "c.md", "src/d.rs"]);
    *setup.changes.0.lock().unwrap() = vec![
        WorkingTreeEntry::untracked("a.md"),
        WorkingTreeEntry::conflict("b.md"),
        WorkingTreeEntry::untracked("src/d.rs"),
    ];
    setup.show();
    for path in ["a.md", "b.md", "c.md", "src"] {
        setup.act(Action::Discard, path);
    }
    assert_eq!(setup.asked.borrow().discarded, ["a.md"]);
}

#[test]
fn ai_items_hand_files_to_the_agent_chat() {
    let setup = opened(&["a.md", "b.md", "src/d.rs"]);
    *setup.changes.0.lock().unwrap() = vec![WorkingTreeEntry::untracked("a.md")];
    setup.show();
    setup.act(Action::AddContext, "b.md");
    setup.act(Action::AddContext, "src");
    let ask = |path: &str| {
        setup
            .bridge()
            .invoke_ask_agent(setup.index_of(path), "Explain".into());
    };
    ask("a.md");
    // Unchanged files and folders have no changes to explain.
    ask("b.md");
    ask("src");
    assert_eq!(
        setup.asked.borrow().agent,
        [
            FileAgentRequest::AddContext("b.md".to_owned()),
            FileAgentRequest::Ask {
                path: "a.md".to_owned(),
                prompt: "Explain".to_owned(),
            },
        ]
    );
}

#[test]
fn menu_open_activates_the_row() {
    let setup = shown(&["a.md"]);
    setup.act(Action::Open, "a.md");
    assert_eq!(*setup.opened.borrow(), ["a.md"]);
}

#[test]
fn keyboard_shortcuts_rename_and_paste_the_selection() {
    use i_slint_backend_testing::mock_elapsed_time;
    use slint::platform::{Key, WindowEvent};

    let setup = shown(&["a.md", "b.md"]);
    setup.window.show().unwrap();
    mock_elapsed_time(Duration::from_millis(400));
    let window = setup.window.window();
    let press = |key: slint::SharedString| {
        window.dispatch_event(WindowEvent::KeyPressed { text: key.clone() });
        window.dispatch_event(WindowEvent::KeyReleased { text: key });
    };
    let with_control = |key: &str| {
        let control: slint::SharedString = Key::Control.into();
        window.dispatch_event(WindowEvent::KeyPressed {
            text: control.clone(),
        });
        press(key.into());
        window.dispatch_event(WindowEvent::KeyReleased { text: control });
    };
    press(Key::DownArrow.into());
    assert_eq!(setup.bridge().get_selected_index(), 0);

    // F2 opens the field; Escape closes it, and the tree keeps the keys.
    press(Key::F2.into());
    assert!(setup.bridge().get_renaming());
    mock_elapsed_time(Duration::from_millis(400));
    press(Key::Escape.into());
    assert!(!setup.bridge().get_renaming());
    press(Key::DownArrow.into());
    assert_eq!(setup.bridge().get_selected_index(), 1);

    // ⌘/Ctrl+C then ⌘/Ctrl+V copies the selected file.
    with_control("c");
    assert!(setup.bridge().get_can_paste());
    with_control("v");
    assert_eq!(setup.disk.files(), ["a.md", "b copy.md", "b.md"]);

    // Enter in the field renames (here to the same name: nothing changes).
    press(Key::F2.into());
    press(Key::Return.into());
    assert!(!setup.bridge().get_renaming());
    assert_eq!(setup.disk.files(), ["a.md", "b copy.md", "b.md"]);
}

#[test]
fn remote_url_links_to_the_upstream_branch() {
    let setup = shown(&["src/x.rs"]);
    assert!(setup.bridge().get_has_remote_branches());
    *setup.locator.upstream.lock().unwrap() = Some("origin/feature/x".to_owned());
    setup.act(Action::Open, "src");
    setup.act(Action::CopyRemoteUrl, "src/x.rs");
    setup.act(Action::CopyRemoteUrl, "src");
    assert_eq!(
        *setup.clipboard.0.lock().unwrap(),
        [
            "https://github.com/octo/repo/blob/feature/x/src/x.rs",
            "https://github.com/octo/repo/tree/feature/x/src",
        ]
    );
    assert_eq!(
        setup.toasts(),
        [SlintToast::RemoteUrlCopied, SlintToast::RemoteUrlCopied]
    );
    assert!(!setup.bridge().get_remote_url_open());
}

#[test]
fn without_an_upstream_the_branch_is_picked_in_a_dialog() {
    let setup = shown(&["a.md"]);
    setup.act(Action::CopyRemoteUrl, "a.md");
    assert!(setup.clipboard.0.lock().unwrap().is_empty());
    let bridge = setup.bridge();
    assert!(bridge.get_remote_url_open());
    assert_eq!(bridge.get_remote_url_file(), "a.md");
    let branches: Vec<String> = bridge
        .get_remote_url_branches()
        .iter()
        .map(|item| item.label.to_string())
        .collect();
    assert_eq!(
        branches,
        [
            "origin/develop",
            "origin/feature/agent-panel",
            "origin/main"
        ]
    );
    // The branch named like the checked-out one (`main`) comes first.
    assert_eq!(bridge.get_remote_url_branch_index(), 2);
    bridge.invoke_remote_url_confirmed(0);
    assert!(!bridge.get_remote_url_open());
    assert_eq!(
        *setup.clipboard.0.lock().unwrap(),
        ["https://github.com/octo/repo/blob/develop/a.md"]
    );
}

#[test]
fn copy_remote_url_from_asks_even_with_an_upstream_and_can_be_cancelled() {
    let setup = shown(&["a.md"]);
    *setup.locator.upstream.lock().unwrap() = Some("origin/main".to_owned());
    setup.act(Action::CopyRemoteUrlFrom, "a.md");
    assert!(setup.bridge().get_remote_url_open());
    setup.bridge().invoke_remote_url_cancelled();
    assert!(!setup.bridge().get_remote_url_open());
    // Answers after closing do nothing.
    setup.bridge().invoke_remote_url_confirmed(0);
    assert!(setup.clipboard.0.lock().unwrap().is_empty());
}

#[test]
fn remotes_without_web_pages_show_a_toast() {
    let setup = shown(&["a.md"]);
    *setup.locator.upstream.lock().unwrap() = Some("local/main".to_owned());
    setup.act(Action::CopyRemoteUrl, "a.md");
    assert_eq!(setup.toasts(), [SlintToast::RemoteUrlFailed]);
    assert!(setup.clipboard.0.lock().unwrap().is_empty());
}

#[test]
fn history_and_remote_items_go_to_the_file_view() {
    let setup = shown(&["src/x.rs"]);
    assert!(setup.bridge().get_has_remote());
    assert!(setup.bridge().get_has_commits());
    let requests: Rc<RefCell<Vec<FileViewRequest>>> = Rc::default();
    let recorded = Rc::clone(&requests);
    setup
        .explorer
        .set_file_view(Rc::new(move |request| recorded.borrow_mut().push(request)));
    setup.act(Action::FileHistory, "src");
    setup.act(Action::Open, "src");
    for action in [
        Action::OpenChangesPrevious,
        Action::OpenChangesRevision,
        Action::OpenChangesRef,
        Action::Timeline,
        Action::OpenRemote,
        Action::OpenRemoteFrom,
        Action::OpenRemoteCommit,
    ] {
        setup.act(action, "src/x.rs");
    }
    let requests = requests.borrow();
    assert_eq!(
        requests[0],
        FileViewRequest {
            action: FileTreeAction::FileHistory,
            path: "src".to_owned(),
            folder: true,
            dirty: false,
        }
    );
    let actions: Vec<_> = requests[1..].iter().map(|request| request.action).collect();
    assert_eq!(
        actions,
        [
            FileTreeAction::OpenChangesPrevious,
            FileTreeAction::OpenChangesRevision,
            FileTreeAction::OpenChangesRef,
            FileTreeAction::Timeline,
            FileTreeAction::OpenRemote,
            FileTreeAction::OpenRemoteFrom,
            FileTreeAction::OpenRemoteCommit,
        ]
    );
    assert!(
        requests[1..]
            .iter()
            .all(|request| request.path == "src/x.rs" && !request.folder)
    );
    // The tree selects the row the item was picked on.
    assert_eq!(
        setup.bridge().get_selected_index(),
        setup.index_of("src/x.rs")
    );
}
