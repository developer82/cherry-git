//! Tests for the sidebar's file tree controller.

use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, Mutex};

use cherry_git_application::{
    CommitOptions, GitError, LoadFileTree, RepositoryListing, WorkingCopy,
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
    fn diff(&self, _: &Path, _: ChangeSide, _: &str) -> Result<WorkingDiff, GitError> {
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

struct Setup {
    window: MainWindow,
    listing: Arc<Listing>,
    changes: Arc<Changes>,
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
    let explorer = FileExplorerController::new(FileExplorerParts {
        window: window.as_weak(),
        load: LoadFileTree::new(Arc::clone(&listing) as _, Arc::clone(&changes) as _),
        worker: Rc::new(RepositoryWorker::inline()),
        spawn: immediate_spawner(),
        repository: Rc::clone(&repository),
        open_in_editor: Rc::new(move |path| sink.borrow_mut().push(path.to_owned())),
        collapse_delay: Duration::ZERO,
    });
    wire_file_explorer(&window, &explorer, &repository);
    let picked = Rc::clone(&explorer);
    window
        .global::<ChangesBridge>()
        .on_view_selected(move |_| picked.set_shown(false));
    Setup {
        window,
        listing,
        changes,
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
fn picking_a_screen_shows_the_sections_again() {
    let setup = opened(&["a"]);
    setup.show();
    setup
        .window
        .global::<ChangesBridge>()
        .invoke_view_selected(crate::ui::ActiveView::Changes);
    assert!(!setup.bridge().get_shown());
}
