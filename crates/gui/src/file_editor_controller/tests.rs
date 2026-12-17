//! Tests for the quick editor controller.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use cherry_git_application::{
    CancellationToken, HeadFile, OpenFile, RepositoryFileError, RepositoryFiles, SaveFile,
    SyntaxHighlighter,
};
use cherry_git_domain::{HighlightedLine, RecentRepositories, SyntaxStyle};
use slint::{ComponentHandle, Model};

use super::*;
use crate::presenters::edit_window::WINDOW_MARGIN;
use crate::presenters::fixtures::fixture_snapshot;
use crate::repository_controller::tests::{FakePicker, FixtureGit, controller, immediate_spawner};
use crate::ui::{
    EditorLoad as SlintLoad, EditorPrompt as SlintPrompt, EditorSaveProblem, LineChangeKind,
    SyntaxStyleKind,
};

/// Files by path; writes fail while `fail_writes` is set.
#[derive(Default)]
struct Files {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
    fail_writes: Mutex<bool>,
}

impl Files {
    fn set(&self, path: &str, bytes: &[u8]) {
        self.files
            .lock()
            .unwrap()
            .insert(path.to_owned(), bytes.to_vec());
    }

    fn get(&self, path: &str) -> Option<Vec<u8>> {
        self.files.lock().unwrap().get(path).cloned()
    }
}

impl RepositoryFiles for Files {
    fn read_text(&self, _: &Path, _: &str) -> Result<Option<String>, RepositoryFileError> {
        Ok(None)
    }
    fn write_text(&self, root: &Path, path: &str, text: &str) -> Result<(), RepositoryFileError> {
        self.write_bytes(root, path, text.as_bytes())
    }
    fn read_bytes(&self, _: &Path, path: &str) -> Result<Option<Vec<u8>>, RepositoryFileError> {
        Ok(self.get(path))
    }
    fn write_bytes(&self, _: &Path, path: &str, bytes: &[u8]) -> Result<(), RepositoryFileError> {
        if *self.fail_writes.lock().unwrap() {
            return Err(RepositoryFileError::OutsideRepository(path.to_owned()));
        }
        self.set(path, bytes);
        Ok(())
    }
    fn find_root_file(&self, _: &Path, _: &[&str]) -> Result<Option<String>, RepositoryFileError> {
        Ok(None)
    }
    fn remove(&self, _: &Path, _: &str) -> Result<(), RepositoryFileError> {
        Ok(())
    }
}

/// Marks the word `fn` as a keyword; records the length of each text.
#[derive(Default)]
struct Highlighter(Arc<Mutex<Vec<usize>>>);

impl SyntaxHighlighter for Highlighter {
    fn highlight(
        &self,
        _: &str,
        text: &str,
        _: &CancellationToken,
    ) -> Option<Vec<HighlightedLine>> {
        self.0.lock().unwrap().push(text.len());
        Some(
            text.split('\n')
                .map(|line| {
                    let mut highlighted = HighlightedLine::default();
                    if let Some(start) = line.find("fn") {
                        highlighted.push(start, start + 2, SyntaxStyle::Keyword);
                    }
                    highlighted
                })
                .collect(),
        )
    }
}

struct Setup {
    window: MainWindow,
    files: Arc<Files>,
    repository: Rc<RepositoryController>,
    editor: Rc<FileEditorController>,
    /// Length of each text highlighted.
    highlighted: Arc<Mutex<Vec<usize>>>,
    /// The files in `HEAD`, for change markers.
    git: Arc<FixtureGit>,
}

impl Setup {
    fn bridge(&self) -> FileEditorBridge<'_> {
        self.window.global::<FileEditorBridge>()
    }

    fn type_text(&self, text: &str) {
        self.bridge().set_text(text.into());
        self.bridge().invoke_edited();
    }

    fn titles(&self) -> Vec<(String, bool)> {
        self.bridge()
            .get_tabs()
            .iter()
            .map(|tab| (tab.title.to_string(), tab.dirty))
            .collect()
    }

    /// The run of `style` on line `line`, or "" when it has none.
    fn run(&self, line: i32, style: SyntaxStyleKind) -> String {
        self.bridge()
            .get_lines()
            .iter()
            .find(|slot| slot.line == line)
            .and_then(|slot| slot.runs.iter().find(|run| run.style == style))
            .map(|run| run.text.to_string())
            .unwrap_or_default()
    }

    /// The change markers of the lines drawn, in order: line, kind,
    /// deleted above, deleted below.
    fn marks(&self) -> Vec<(i32, LineChangeKind, bool, bool)> {
        let mut marks: Vec<_> = self
            .bridge()
            .get_lines()
            .iter()
            .filter(|slot| slot.line >= 0)
            .map(|slot| {
                (
                    slot.line,
                    slot.change,
                    slot.deleted_above,
                    slot.deleted_below,
                )
            })
            .collect();
        marks.sort_unstable_by_key(|mark| mark.0);
        marks
    }

    /// Sets the contents of `path` in `HEAD`.
    fn commit(&self, path: &str, bytes: &[u8]) {
        self.git
            .head_files
            .lock()
            .unwrap()
            .insert(path.to_owned(), bytes.to_vec());
    }

    /// The lines drawn, in order.
    fn drawn(&self) -> Vec<i32> {
        let mut lines: Vec<i32> = self
            .bridge()
            .get_lines()
            .iter()
            .map(|slot| slot.line)
            .filter(|line| *line >= 0)
            .collect();
        lines.sort_unstable();
        lines
    }
}

fn setup() -> Setup {
    setup_with(immediate_spawner())
}

/// Futures held back until [`run_held`] (results that arrive later).
type Held = Rc<RefCell<Vec<std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>>>>;

fn holding_spawner() -> (LocalSpawner, Held) {
    let held: Held = Rc::default();
    let queue = Rc::clone(&held);
    (Rc::new(move |future| queue.borrow_mut().push(future)), held)
}

/// Runs the held futures (their inline jobs are done, so one poll each).
fn run_held(held: &Held) {
    let futures = std::mem::take(&mut *held.borrow_mut());
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    for mut future in futures {
        assert!(future.as_mut().poll(&mut context).is_ready());
    }
}

fn setup_with(spawn: LocalSpawner) -> Setup {
    i_slint_backend_testing::init_no_event_loop();
    let window = MainWindow::new().unwrap();
    let files = Arc::new(Files::default());
    files.set("src/main.rs", b"fn main() {}\n");
    files.set("src/lib.rs", b"pub fn lib() {}\r\n");
    files.set("image.png", b"\x89PNG\0\0");
    let repository = controller(
        &window,
        Rc::new(FakePicker::default()),
        RecentRepositories::default(),
    );
    let highlighted = Arc::new(Mutex::new(Vec::new()));
    let git = Arc::new(FixtureGit::default());
    // Committed as they are on disk (no changes) unless a test says
    // otherwise.
    git.head_files.lock().unwrap().extend([
        ("src/main.rs".to_owned(), b"fn main() {}\n".to_vec()),
        ("src/lib.rs".to_owned(), b"pub fn lib() {}\r\n".to_vec()),
    ]);
    let editor = FileEditorController::new(FileEditorParts {
        window: window.as_weak(),
        services: FileEditorServices {
            open: OpenFile::new(Arc::clone(&files) as _),
            save: SaveFile::new(Arc::clone(&files) as _),
            head: HeadFile::new(Arc::clone(&git) as _),
            highlighter: Arc::new(Highlighter(Arc::clone(&highlighted))),
        },
        worker: Rc::new(RepositoryWorker::inline()),
        highlight_worker: Rc::new(RepositoryWorker::inline()),
        spawn,
        repository: Rc::clone(&repository),
        highlight_delay: Duration::ZERO,
    });
    wire_file_editor(&window, &editor, &repository);
    repository.open(fixture_snapshot().root);
    Setup {
        window,
        files,
        repository,
        editor,
        highlighted,
        git,
    }
}

#[test]
fn opening_a_file_shows_it_highlighted() {
    let setup = setup();
    setup.bridge().invoke_open_path("src/main.rs".into());
    let bridge = setup.bridge();
    assert!(bridge.get_open());
    assert_eq!(bridge.get_load(), SlintLoad::Ready);
    assert_eq!(bridge.get_text(), "fn main() {}\n");
    assert_eq!(bridge.get_language(), "Rust");
    assert_eq!(bridge.get_line_ending(), "LF");
    assert_eq!(setup.run(0, SyntaxStyleKind::Keyword), "fn");
    assert_eq!(setup.run(0, SyntaxStyleKind::Plain), "   main() {}");
    assert_eq!(setup.drawn(), [0, 1]);
    assert_eq!(setup.titles(), vec![("main.rs".to_owned(), false)]);
}

#[test]
fn empty_paths_are_ignored() {
    let setup = setup();
    setup.editor.open("");
    assert!(!setup.bridge().get_open());
}

#[test]
fn opening_an_open_file_shows_its_tab() {
    let setup = setup();
    setup.editor.open("src/main.rs");
    setup.editor.open("src/lib.rs");
    assert_eq!(setup.bridge().get_active_tab(), 1);
    assert_eq!(setup.bridge().get_line_ending(), "CRLF");
    setup.editor.open("src/main.rs");
    assert_eq!(setup.bridge().get_active_tab(), 0);
    assert_eq!(setup.titles().len(), 2);
    setup.bridge().invoke_cycle_tab(true);
    assert_eq!(setup.bridge().get_active_tab(), 1);
    setup.bridge().invoke_cycle_tab(false);
    assert_eq!(setup.bridge().get_active_tab(), 0);
}

#[test]
fn files_that_cannot_be_edited_say_why() {
    let setup = setup();
    setup.editor.open("image.png");
    assert_eq!(setup.bridge().get_load(), SlintLoad::Binary);
    setup.editor.open("missing.txt");
    assert_eq!(setup.bridge().get_load(), SlintLoad::Missing);
    // It appears on disk: Try again reads it.
    setup.files.set("missing.txt", b"now here");
    setup.bridge().invoke_retry();
    assert_eq!(setup.bridge().get_load(), SlintLoad::Ready);
    assert_eq!(setup.bridge().get_text(), "now here");
}

#[test]
fn edits_mark_the_tab_and_saving_writes_the_file() {
    let setup = setup();
    setup.editor.open("src/lib.rs");
    setup.type_text("pub fn lib() { 1 }\n");
    assert_eq!(setup.titles(), vec![("lib.rs".to_owned(), true)]);
    setup.bridge().invoke_save();
    assert_eq!(
        setup.files.get("src/lib.rs").unwrap(),
        b"pub fn lib() { 1 }\r\n"
    );
    assert_eq!(setup.titles(), vec![("lib.rs".to_owned(), false)]);
    // Typing it back to the saved text is not a change.
    setup.type_text("pub fn lib() { 2 }\n");
    setup.type_text("pub fn lib() { 1 }\n");
    assert!(!setup.titles()[0].1);
}

#[test]
fn edits_are_highlighted_again() {
    let setup = setup();
    setup.editor.open("src/main.rs");
    setup.type_text("let x;\nfn b() {}\n");
    assert_eq!(setup.run(0, SyntaxStyleKind::Keyword), "");
    assert_eq!(setup.run(1, SyntaxStyleKind::Keyword), "fn");
}

#[test]
fn saving_a_file_changed_on_disk_asks_first() {
    let setup = setup();
    setup.editor.open("src/main.rs");
    setup.type_text("fn mine() {}\n");
    setup.files.set("src/main.rs", b"fn theirs() {}\n");
    setup.bridge().invoke_save();
    assert_eq!(setup.bridge().get_prompt(), SlintPrompt::ChangedOnDisk);
    assert_eq!(setup.bridge().get_prompt_file(), "main.rs");
    assert_eq!(setup.files.get("src/main.rs").unwrap(), b"fn theirs() {}\n");
    setup.bridge().invoke_prompt_confirmed();
    assert_eq!(setup.bridge().get_prompt(), SlintPrompt::None);
    assert_eq!(setup.files.get("src/main.rs").unwrap(), b"fn mine() {}\n");
}

#[test]
fn reloading_a_file_changed_on_disk_drops_the_edits() {
    let setup = setup();
    setup.editor.open("src/main.rs");
    setup.type_text("fn mine() {}\n");
    setup.files.set("src/main.rs", b"fn theirs() {}\n");
    setup.bridge().invoke_save();
    setup.bridge().invoke_prompt_reload();
    assert_eq!(setup.bridge().get_text(), "fn theirs() {}\n");
    assert!(!setup.titles()[0].1);
}

#[test]
fn failed_saves_are_reported() {
    let setup = setup();
    setup.editor.open("src/main.rs");
    setup.type_text("x");
    *setup.files.fail_writes.lock().unwrap() = true;
    setup.bridge().invoke_save();
    assert_eq!(setup.bridge().get_save_problem(), EditorSaveProblem::Failed);
    assert!(!setup.bridge().get_saving());
    // The next edit clears the message.
    setup.type_text("xy");
    assert_eq!(setup.bridge().get_save_problem(), EditorSaveProblem::None);
}

#[test]
fn closing_a_changed_tab_asks_first() {
    let setup = setup();
    setup.editor.open("src/main.rs");
    setup.editor.open("src/lib.rs");
    setup.type_text("changed");
    setup.bridge().invoke_tab_closed(1);
    assert_eq!(setup.bridge().get_prompt(), SlintPrompt::DiscardTab);
    setup.bridge().invoke_prompt_cancelled();
    assert_eq!(setup.titles().len(), 2);
    setup.bridge().invoke_tab_closed(1);
    setup.bridge().invoke_prompt_confirmed();
    assert_eq!(setup.titles(), vec![("main.rs".to_owned(), false)]);
    assert_eq!(setup.bridge().get_active_tab(), 0);
    // An unchanged tab closes at once; the last one closes the editor.
    setup.bridge().invoke_tab_closed(0);
    assert!(!setup.bridge().get_open());
}

#[test]
fn discarding_changes_asks_then_restores_the_file() {
    let setup = setup();
    setup.editor.open("src/main.rs");
    // Nothing to discard yet.
    setup.bridge().invoke_discard_requested();
    assert_eq!(setup.bridge().get_prompt(), SlintPrompt::None);
    setup.type_text("changed");
    setup.bridge().invoke_discard_requested();
    assert_eq!(setup.bridge().get_prompt(), SlintPrompt::DiscardEdits);
    assert_eq!(setup.bridge().get_prompt_file(), "main.rs");
    setup.bridge().invoke_prompt_cancelled();
    assert_eq!(setup.bridge().get_text(), "changed");
    setup.bridge().invoke_discard_requested();
    setup.bridge().invoke_prompt_confirmed();
    assert_eq!(setup.bridge().get_text(), "fn main() {}\n");
    assert_eq!(setup.titles(), vec![("main.rs".to_owned(), false)]);
    assert_eq!(setup.bridge().get_prompt(), SlintPrompt::None);
    // The file itself was not touched.
    assert_eq!(setup.files.get("src/main.rs").unwrap(), b"fn main() {}\n");
}

#[test]
fn closing_the_editor_keeps_its_tabs_for_the_next_file() {
    let setup = setup();
    setup.editor.open("src/main.rs");
    setup.type_text("changed");
    setup.bridge().invoke_close_requested();
    assert!(!setup.bridge().get_open());
    // The next file opens in a new tab next to the kept one, edits and all.
    setup.editor.open("src/lib.rs");
    assert!(setup.bridge().get_open());
    assert_eq!(
        setup.titles(),
        vec![("main.rs".to_owned(), true), ("lib.rs".to_owned(), false)]
    );
    assert_eq!(setup.bridge().get_active_tab(), 1);
    setup.bridge().invoke_tab_selected(0);
    assert_eq!(setup.bridge().get_text(), "changed");
    // With a question showing, Escape answers Cancel and the editor stays.
    setup.bridge().invoke_tab_closed(0);
    assert_eq!(setup.bridge().get_prompt(), SlintPrompt::DiscardTab);
    setup.bridge().invoke_close_requested();
    assert_eq!(setup.bridge().get_prompt(), SlintPrompt::None);
    assert!(setup.bridge().get_open());
}

#[test]
fn tab_inserts_the_files_indent() {
    let setup = setup();
    setup.files.set("tabs.c", b"int a;\n\tint b;\n");
    setup.editor.open("tabs.c");
    setup.bridge().invoke_indent(0, 0);
    assert_eq!(setup.bridge().get_text(), "\tint a;\n\tint b;\n");
    assert_eq!(setup.bridge().get_selection_focus(), 1);
    assert!(setup.titles()[0].1);
}

#[test]
fn only_lines_near_the_view_are_drawn() {
    let setup = setup();
    let text: String = (0..500).map(|line| format!("line {line}\n")).collect();
    setup.files.set("long.txt", text.as_bytes());
    setup.editor.open("long.txt");
    setup.bridge().invoke_visible_lines(300, 20, 0, 0);
    let first = i32::try_from(300 - LINE_MARGIN).unwrap();
    let last = i32::try_from(320 + LINE_MARGIN).unwrap();
    assert_eq!(setup.drawn(), (first..last).collect::<Vec<_>>());
    assert_eq!(setup.run(300, SyntaxStyleKind::Plain), "line 300");
    assert_eq!(setup.bridge().get_line_count(), 501);
}

#[test]
fn edits_and_scrolling_redraw_only_changed_lines() {
    let setup = setup();
    let text: String = (0..500).map(|line| format!("line {line}\n")).collect();
    setup.files.set("long.txt", text.as_bytes());
    setup.editor.open("long.txt");
    setup.bridge().invoke_visible_lines(100, 20, 0, 0);
    let lines = setup.bridge().get_lines();
    let slot = |line: i32| lines.iter().position(|slot| slot.line == line).unwrap();
    let kept = lines.row_data(slot(110)).unwrap().runs;
    // Scrolled past the drawn lines: line 110 keeps its slot and runs.
    setup.bridge().invoke_visible_lines(130, 20, 0, 0);
    let after = lines.row_data(slot(110)).unwrap().runs;
    assert!(kept == after, "line 110 was drawn again");
    assert_eq!(setup.drawn().first(), Some(&110));
    // An edit on line 112 redraws that line only.
    let edited = setup
        .bridge()
        .get_text()
        .replacen("line 112", "line 112!", 1);
    setup.type_text(&edited);
    let after = lines.row_data(slot(110)).unwrap().runs;
    assert!(kept == after, "line 110 was drawn again");
    assert_eq!(setup.run(112, SyntaxStyleKind::Plain), "line 112!");
}

/// Another repository's root (the fake files are the same everywhere).
fn elsewhere() -> PathBuf {
    let mut other = fixture_snapshot().root;
    other.push("elsewhere");
    other
}

#[test]
fn opening_another_repository_hides_the_editor_and_keeps_its_tabs() {
    let setup = setup();
    setup.editor.open("src/main.rs");
    let mut other = fixture_snapshot().root;
    other.push("elsewhere");
    // The tabs belong to `other`; reloading opens the fixture repository.
    setup.editor.state.borrow_mut().root = Some(other.clone());
    setup.repository.reload();
    assert!(!setup.bridge().get_open());
    assert_eq!(setup.bridge().get_tabs().row_count(), 0);
    assert_eq!(setup.editor.state.borrow().kept[&other].tabs.len(), 1);
}

#[test]
fn each_repository_keeps_its_tabs() {
    let setup = setup();
    let home = fixture_snapshot().root;
    setup.editor.open("src/main.rs");
    setup.editor.open("src/lib.rs");
    setup.type_text("changed");
    setup.editor.switch_root(Some(elsewhere()));
    assert!(!setup.bridge().get_open());
    assert!(setup.titles().is_empty());
    assert_eq!(setup.bridge().get_text(), "");
    // Back: the tabs return, unsaved changes and all, and the next file
    // opened joins them.
    setup.editor.switch_root(Some(home));
    setup.editor.open("src/main.rs");
    assert_eq!(
        setup.titles(),
        vec![("main.rs".to_owned(), false), ("lib.rs".to_owned(), true)]
    );
    setup.bridge().invoke_tab_selected(1);
    assert_eq!(setup.bridge().get_text(), "changed");
    assert!(setup.editor.state.borrow().kept.is_empty());
}

#[test]
fn a_read_finishing_after_a_switch_fills_the_kept_tab() {
    let (spawn, held) = holding_spawner();
    let setup = setup_with(spawn);
    let home = fixture_snapshot().root;
    setup.editor.open("src/main.rs");
    setup.editor.switch_root(Some(elsewhere()));
    // The same path is open in the other repository, still loading.
    setup.editor.state.borrow_mut().tabs.push(Tab {
        path: "src/main.rs".to_owned(),
        ..Tab::default()
    });
    run_held(&held);
    {
        let state = setup.editor.state.borrow();
        assert_eq!(state.tabs[0].load, EditorLoad::Loading, "wrong repository");
        let kept = &state.kept[&home].tabs[0];
        assert_eq!(kept.load, EditorLoad::Ready);
        assert_eq!(kept.text, "fn main() {}\n");
    }
    setup.editor.state.borrow_mut().tabs.clear();
    setup.editor.switch_root(Some(home));
    setup.editor.open("src/main.rs");
    assert_eq!(setup.bridge().get_text(), "fn main() {}\n");
}

#[test]
fn a_save_finishing_after_a_switch_updates_the_kept_tab() {
    let (spawn, held) = holding_spawner();
    let setup = setup_with(spawn);
    let home = fixture_snapshot().root;
    setup.editor.open("src/main.rs");
    run_held(&held);
    setup.type_text("saved");
    run_held(&held);
    setup.bridge().invoke_save();
    assert!(setup.bridge().get_saving());
    setup.editor.switch_root(Some(elsewhere()));
    assert!(!setup.bridge().get_saving());
    run_held(&held);
    assert_eq!(setup.files.get("src/main.rs").unwrap(), b"saved");
    setup.editor.switch_root(Some(home));
    setup.editor.open("src/main.rs");
    run_held(&held);
    // Saved, so no longer marked as changed, and saving again works.
    assert_eq!(setup.titles(), vec![("main.rs".to_owned(), false)]);
    setup.type_text("again");
    setup.bridge().invoke_save();
    run_held(&held);
    assert_eq!(setup.files.get("src/main.rs").unwrap(), b"again");
    assert_eq!(setup.bridge().get_prompt(), SlintPrompt::None);
}

fn press(window: &MainWindow, text: &str) {
    use slint::platform::WindowEvent;
    let text: slint::SharedString = text.into();
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text });
}

#[test]
fn typing_after_opening_edits_the_file() {
    let setup = setup();
    setup
        .window
        .window()
        .set_size(slint::LogicalSize::new(1200.0, 900.0));
    setup.window.show().unwrap();
    setup.editor.open("src/main.rs");
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(500));
    press(&setup.window, "z");
    assert_eq!(setup.bridge().get_text(), "zfn main() {}\n");
    assert!(setup.titles()[0].1);
}

/// The toolbar button named `label` (the first one, above the prompt).
fn toolbar_button(window: &MainWindow, label: &str) -> i_slint_backend_testing::ElementHandle {
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
        .next()
        .unwrap_or_else(|| panic!("no {label} button"))
}

#[test]
fn the_toolbar_saves_undoes_and_discards() {
    let setup = setup();
    setup
        .window
        .window()
        .set_size(slint::LogicalSize::new(1200.0, 900.0));
    setup.window.show().unwrap();
    setup.editor.open("src/main.rs");
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(500));
    // Nothing to save or discard yet, and nothing selected to copy.
    let save = toolbar_button(&setup.window, "Save");
    assert_eq!(save.accessible_enabled(), Some(false));
    assert_eq!(
        toolbar_button(&setup.window, "Discard changes").accessible_enabled(),
        Some(false)
    );
    assert_eq!(
        toolbar_button(&setup.window, "Copy").accessible_enabled(),
        Some(false)
    );
    assert_eq!(
        toolbar_button(&setup.window, "Paste").accessible_enabled(),
        Some(true)
    );
    press(&setup.window, "z");
    assert_eq!(save.accessible_enabled(), Some(true));
    // Undo and redo the typing (and the tab's unsaved mark with it).
    toolbar_button(&setup.window, "Undo").invoke_accessible_default_action();
    assert_eq!(setup.bridge().get_text(), "fn main() {}\n");
    assert!(!setup.titles()[0].1);
    toolbar_button(&setup.window, "Redo").invoke_accessible_default_action();
    assert_eq!(setup.bridge().get_text(), "zfn main() {}\n");
    assert!(setup.titles()[0].1);
    save.invoke_accessible_default_action();
    assert_eq!(setup.files.get("src/main.rs").unwrap(), b"zfn main() {}\n");
    press(&setup.window, "y");
    toolbar_button(&setup.window, "Discard changes").invoke_accessible_default_action();
    assert_eq!(setup.bridge().get_prompt(), SlintPrompt::DiscardEdits);
    setup.bridge().invoke_prompt_confirmed();
    assert_eq!(setup.bridge().get_text(), "zfn main() {}\n");
    assert!(!setup.titles()[0].1);
}

/// A file of `lines` lines "line 0" to "line {lines - 1}".
fn long_file(setup: &Setup, lines: usize) -> String {
    let text: String = (0..lines).map(|line| format!("line {line}\n")).collect();
    setup.files.set("long.txt", text.as_bytes());
    setup.editor.open("long.txt");
    text
}

#[test]
fn the_text_input_holds_only_the_lines_around_the_view() {
    let setup = setup();
    long_file(&setup, 5000);
    let text = setup.bridge().get_text();
    assert!(text.starts_with("line 0\n"));
    assert_eq!(text.lines().count(), 80 + WINDOW_MARGIN);
    assert_eq!(setup.bridge().get_window_first_line(), 0);
    assert_eq!(setup.bridge().get_line_count(), 5001);
    assert_eq!(setup.bridge().get_content_columns(), 9);
}

#[test]
fn edits_in_the_window_go_into_the_file() {
    let setup = setup();
    let text = long_file(&setup, 5000);
    let window = setup.bridge().get_text();
    setup.type_text(&window.replacen("line 3\n", "line 3\nadded\n", 1));
    assert!(setup.titles()[0].1);
    setup.bridge().invoke_save();
    let saved = String::from_utf8(setup.files.get("long.txt").unwrap()).unwrap();
    assert_eq!(saved, text.replacen("line 3\n", "line 3\nadded\n", 1));
    assert_eq!(setup.bridge().get_line_count(), 5002);
}

#[test]
fn scrolling_far_moves_the_window_and_parks_the_cursor() {
    let setup = setup();
    let text = long_file(&setup, 5000);
    setup.bridge().invoke_visible_lines(3000, 40, 0, 0);
    assert_eq!(
        setup.bridge().get_window_first_line(),
        i32::try_from(3000 - WINDOW_MARGIN).unwrap()
    );
    let window = setup.bridge().get_text();
    assert!(window.starts_with("line 2800\n"), "{window}");
    // The view stays where scrolling put it.
    assert!(!setup.bridge().get_follow_cursor());
    // The cursor was at line 0, out of view: it moves to the first whole
    // line in view.
    let parked = usize::try_from(setup.bridge().get_selection_focus()).unwrap();
    assert!(window[parked..].starts_with("line 3001"));
    // Editing there changes the right line of the file.
    setup.type_text(&window.replacen("line 3001\n", "line 3001!\n", 1));
    setup.bridge().invoke_save();
    let saved = String::from_utf8(setup.files.get("long.txt").unwrap()).unwrap();
    assert_eq!(saved, text.replacen("line 3001\n", "line 3001!\n", 1));
    // Scrolling a little keeps the window.
    setup.bridge().invoke_visible_lines(3010, 40, 0, 0);
    assert_eq!(setup.bridge().get_window_first_line(), 2800);
}

#[test]
fn a_selection_ending_in_view_stays_when_the_window_moves() {
    let setup = setup();
    long_file(&setup, 5000);
    let window = setup.bridge().get_text();
    let anchor = i32::try_from(window.find("line 100\n").unwrap()).unwrap();
    let cursor = i32::try_from(window.find("line 260\n").unwrap()).unwrap();
    setup.bridge().invoke_visible_lines(250, 40, anchor, cursor);
    assert_eq!(setup.bridge().get_window_first_line(), 50);
    let moved = setup.bridge().get_text();
    let anchor = usize::try_from(setup.bridge().get_selection_anchor()).unwrap();
    let focus = usize::try_from(setup.bridge().get_selection_focus()).unwrap();
    assert!(moved[anchor..].starts_with("line 100\n"));
    assert!(moved[focus..].starts_with("line 260\n"));
}

#[test]
fn a_cursor_out_of_view_moves_into_it_when_the_window_moves() {
    // The text input scrolls to its cursor when the cursor is set; a
    // cursor left out of view would pull the view back (regression).
    let setup = setup();
    long_file(&setup, 5000);
    let window = setup.bridge().get_text();
    let cursor = i32::try_from(window.find("line 270\n").unwrap()).unwrap();
    setup.bridge().invoke_visible_lines(300, 40, cursor, cursor);
    let moved = setup.bridge().get_text();
    let anchor = usize::try_from(setup.bridge().get_selection_anchor()).unwrap();
    let focus = usize::try_from(setup.bridge().get_selection_focus()).unwrap();
    assert_eq!(anchor, focus);
    assert!(moved[focus..].starts_with("line 301\n"));
}

#[test]
fn large_files_are_colored_up_to_the_view_first() {
    let setup = setup();
    let text: String = (0..3000).map(|_| "fn x\n").collect();
    setup.files.set("big.rs", text.as_bytes());
    let calls = Arc::clone(&setup.highlighted);
    setup.editor.open("big.rs");
    let lengths = calls.lock().unwrap().clone();
    assert_eq!(lengths.len(), 2, "{lengths:?}");
    assert!(lengths[0] < lengths[1]);
    assert_eq!(lengths[1], text.len());
    assert_eq!(setup.run(10, SyntaxStyleKind::Keyword), "fn");
}

#[test]
fn tabs_follow_entries_renamed_or_moved_in_the_file_tree() {
    let setup = setup();
    setup.editor.open("src/main.rs");
    setup.type_text("changed");
    setup.editor.open("src/lib.rs");
    setup.editor.paths_moved("src", "core");
    setup.editor.paths_moved("core/lib.rs", "core/api.rs");
    // Unrelated paths are left alone.
    setup.editor.paths_moved("srcs", "x");
    assert_eq!(
        setup.titles(),
        vec![("main.rs".to_owned(), true), ("api.rs".to_owned(), false)]
    );
    // Saving writes the file where it is now.
    setup.files.set("core/main.rs", b"fn main() {}\n");
    setup.bridge().invoke_tab_selected(0);
    setup.bridge().invoke_save();
    assert_eq!(setup.files.get("core/main.rs").unwrap(), b"changed");
}

#[test]
fn trashed_entries_close_their_tabs_unless_they_have_unsaved_changes() {
    let setup = setup();
    setup.editor.open("src/main.rs");
    setup.type_text("changed");
    setup.editor.open("src/lib.rs");
    setup.editor.open("README.md");
    setup.editor.paths_removed("src");
    assert_eq!(
        setup.titles(),
        vec![
            ("main.rs".to_owned(), true),
            ("README.md".to_owned(), false)
        ]
    );
    setup.editor.paths_removed("README.md");
    assert_eq!(setup.titles(), vec![("main.rs".to_owned(), true)]);
}

const NONE: LineChangeKind = LineChangeKind::None;
const ADDED: LineChangeKind = LineChangeKind::Added;
const MODIFIED: LineChangeKind = LineChangeKind::Modified;

#[test]
fn a_committed_file_has_no_change_markers() {
    let setup = setup();
    setup.bridge().invoke_open_path("src/main.rs".into());
    assert_eq!(
        setup.marks(),
        [(0, NONE, false, false), (1, NONE, false, false)]
    );
}

#[test]
fn change_markers_compare_with_the_committed_file() {
    let setup = setup();
    setup.commit("src/main.rs", b"// old\nfn main() {}\nlet a;\nlet b;\n");
    setup.bridge().invoke_open_path("src/main.rs".into());
    // Disk: "fn main() {}\n": the comment and two lines were deleted.
    assert_eq!(
        setup.marks(),
        [(0, NONE, true, false), (1, NONE, true, false)]
    );
}

#[test]
fn change_markers_follow_unsaved_edits() {
    let setup = setup();
    setup.bridge().invoke_open_path("src/main.rs".into());
    setup.type_text("fn main() { run(); }\nfn run() {}\n");
    assert_eq!(
        setup.marks(),
        [
            (0, MODIFIED, false, false),
            (1, ADDED, false, false),
            (2, NONE, false, false),
        ]
    );
    // Back as committed: no markers.
    setup.type_text("fn main() {}\n");
    assert_eq!(
        setup.marks(),
        [(0, NONE, false, false), (1, NONE, false, false)]
    );
}

#[test]
fn lines_deleted_at_the_end_are_marked_below_the_last_line() {
    let setup = setup();
    setup.commit("src/main.rs", b"fn main() {}\n");
    setup.bridge().invoke_open_path("src/main.rs".into());
    setup.type_text("fn main() {}");
    assert_eq!(setup.marks(), [(0, NONE, false, true)]);
}

#[test]
fn a_file_not_in_the_last_commit_is_all_added() {
    let setup = setup();
    setup.git.head_files.lock().unwrap().clear();
    setup.bridge().invoke_open_path("src/main.rs".into());
    assert_eq!(
        setup.marks(),
        [(0, ADDED, false, false), (1, ADDED, false, false)]
    );
}

#[test]
fn no_change_markers_when_the_committed_file_cannot_be_read() {
    let setup = setup();
    setup
        .git
        .head_fails
        .store(true, std::sync::atomic::Ordering::SeqCst);
    setup.bridge().invoke_open_path("src/main.rs".into());
    setup.type_text("changed\n");
    assert_eq!(setup.bridge().get_load(), SlintLoad::Ready);
    assert_eq!(
        setup.marks(),
        [(0, NONE, false, false), (1, NONE, false, false)]
    );
}

#[test]
fn change_markers_compare_again_after_the_repository_reloads() {
    let setup = setup();
    setup.bridge().invoke_open_path("src/main.rs".into());
    setup.type_text("fn main() {}\nfn more() {}\n");
    assert_eq!(setup.marks()[1], (1, ADDED, false, false));
    // Saved and committed: the reload reads the new `HEAD`.
    setup.bridge().invoke_save();
    setup.commit("src/main.rs", b"fn main() {}\nfn more() {}\n");
    setup.repository.reload();
    assert!(
        setup
            .marks()
            .iter()
            .all(|mark| *mark == (mark.0, NONE, false, false))
    );
}

#[test]
fn each_tab_compares_with_its_own_committed_file() {
    let setup = setup();
    setup.commit("src/lib.rs", b"pub fn old() {}\r\n");
    setup.bridge().invoke_open_path("src/main.rs".into());
    setup.bridge().invoke_open_path("src/lib.rs".into());
    assert_eq!(setup.marks()[0], (0, MODIFIED, false, false));
    setup.bridge().invoke_tab_selected(0);
    assert_eq!(setup.marks()[0], (0, NONE, false, false));
}

#[test]
fn a_comparison_finishing_after_another_edit_is_ignored() {
    let (spawn, held) = holding_spawner();
    let setup = setup_with(spawn);
    setup.bridge().invoke_open_path("src/main.rs".into());
    run_held(&held);
    run_held(&held);
    run_held(&held);
    setup.type_text("fn main() {}\nx\n");
    setup.type_text("fn main() {}\n");
    run_held(&held);
    assert_eq!(
        setup.marks(),
        [(0, NONE, false, false), (1, NONE, false, false)]
    );
}

/// The editor with the embedded code editor over it, and that one.
fn setup_code() -> (Setup, crate::code_surface_controller::tests::Setup) {
    let setup = setup();
    let code = crate::code_surface_controller::tests::setup(&setup.window);
    setup.editor.set_code(Rc::clone(&code.code));
    setup.bridge().invoke_open_path("src/main.rs".into());
    code.ready(&setup.window, CodePane::Editor);
    (setup, code)
}

fn shown(code: &crate::code_surface_controller::tests::Setup) -> CodeDocument {
    match code.surface.content() {
        Some(CodeContent::Document(document)) => document,
        other => panic!("not a document: {other:?}"),
    }
}

fn edited(document: &CodeDocument, edits: Vec<TextEdit>, length: usize) -> CodeSurfaceEvent {
    CodeSurfaceEvent::Edited {
        key: document.key.clone(),
        revision: document.revision,
        edits,
        length,
    }
}

fn insert(text: &str) -> Vec<TextEdit> {
    vec![TextEdit {
        offset: 0,
        length: 0,
        text: text.into(),
    }]
}

#[test]
fn the_embedded_editor_edits_and_saves_the_file() {
    let (setup, code) = setup_code();
    let document = shown(&code);
    assert_eq!(document.text, "fn main() {}\n");
    assert!(!document.read_only);
    setup.highlighted.lock().unwrap().clear();
    code.surface.report(edited(&document, insert("pub "), 17));
    assert_eq!(setup.titles(), vec![("main.rs".to_owned(), true)]);
    assert!(
        setup.highlighted.lock().unwrap().is_empty(),
        "the embedded editor colors its text"
    );
    let marked = code.surface.sent.borrow().iter().any(|command| {
        matches!(command, CodeSurfaceCommand::MarkChanges { changes, .. }
            if *changes != LineChanges::default())
    });
    assert!(marked, "the edited line is marked");
    code.surface
        .report(CodeSurfaceEvent::Shortcut(SurfaceShortcut::Save));
    assert_eq!(
        setup.files.get("src/main.rs").unwrap(),
        b"pub fn main() {}\n"
    );
    assert_eq!(setup.titles(), vec![("main.rs".to_owned(), false)]);
}

#[test]
fn an_edit_that_does_not_fit_reads_the_whole_text_again() {
    let (setup, code) = setup_code();
    let document = shown(&code);
    code.surface.report(edited(&document, insert("x"), 99));
    assert_eq!(
        code.surface.sent.borrow().last(),
        Some(&CodeSurfaceCommand::SendText(document.key.clone()))
    );
    assert_eq!(setup.titles(), vec![("main.rs".to_owned(), false)]);
    code.surface.report(CodeSurfaceEvent::Text {
        key: document.key,
        revision: document.revision,
        text: "whole".into(),
    });
    setup.editor.save();
    assert_eq!(setup.files.get("src/main.rs").unwrap(), b"whole");
}

#[test]
fn discarding_replaces_the_text_and_ignores_late_edits() {
    let (setup, code) = setup_code();
    let document = shown(&code);
    code.surface.report(edited(&document, insert("x"), 14));
    setup.editor.discard_requested();
    setup.editor.prompt_confirmed();
    let restored = shown(&code);
    assert_eq!(restored.text, document.text);
    assert_eq!(restored.key, document.key, "it keeps its undo history");
    assert!(restored.revision > document.revision);
    code.surface.report(edited(&document, insert("late"), 17));
    assert_eq!(setup.titles(), vec![("main.rs".to_owned(), false)]);
}

#[test]
fn tabs_keep_their_documents_until_they_close() {
    let (setup, code) = setup_code();
    let first = shown(&code);
    setup.bridge().invoke_open_path("src/lib.rs".into());
    let second = shown(&code);
    assert_ne!(first.key, second.key);
    crate::code_surface_controller::tests::settle();
    // An edit that arrives after switching tabs is not lost.
    code.surface.report(edited(&first, insert("x"), 14));
    assert!(setup.titles()[0].1);
    code.surface
        .report(CodeSurfaceEvent::Shortcut(SurfaceShortcut::NextTab));
    assert_eq!(shown(&code).text, "xfn main() {}\n");
    code.surface
        .report(CodeSurfaceEvent::Shortcut(SurfaceShortcut::PreviousTab));
    code.surface
        .report(CodeSurfaceEvent::Shortcut(SurfaceShortcut::CloseTab));
    assert!(
        code.surface
            .sent
            .borrow()
            .contains(&CodeSurfaceCommand::Forget(second.key))
    );
    assert_eq!(setup.titles(), vec![("main.rs".to_owned(), true)]);
    code.surface
        .report(CodeSurfaceEvent::Shortcut(SurfaceShortcut::Escape));
    assert!(!setup.bridge().get_open());
}

#[test]
fn a_renamed_file_keeps_its_document_unless_the_language_changes() {
    let (setup, code) = setup_code();
    let first = shown(&code);
    setup.editor.paths_moved("src/main.rs", "src/other.rs");
    assert_eq!(shown(&code).key, first.key);
    setup.editor.paths_moved("src/other.rs", "src/other.py");
    assert_ne!(shown(&code).key, first.key);
    assert_eq!(shown(&code).path, "src/other.py");
}

#[test]
fn text_the_embedded_editor_would_change_stays_in_the_apps_editor() {
    let (setup, code) = setup_code();
    setup.files.set("cr.txt", b"a\rb\n");
    setup.bridge().invoke_open_path("cr.txt".into());
    assert!(!code.code.is_embedded(CodePane::Editor));
    assert!(!setup.drawn().is_empty(), "it is drawn by the app");
    setup.bridge().invoke_tab_selected(0);
    assert!(code.code.is_embedded(CodePane::Editor));
}

#[test]
fn an_image_is_previewed_and_the_next_text_tab_is_edited() {
    let (setup, code) = setup_code();
    setup.bridge().invoke_open_path("image.png".into());
    assert_eq!(setup.bridge().get_load(), SlintLoad::Binary);
    assert!(code.code.is_embedded(CodePane::Editor));
    assert_eq!(
        crate::code_surface_controller::tests::roles(&code),
        [cherry_git_application::MediaRole::Only]
    );
    setup.bridge().invoke_tab_selected(0);
    assert_eq!(shown(&code).path, "src/main.rs");
}
