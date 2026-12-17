//! Tests of the embedded code editor's controller with a fake surface.

use std::path::Path;
use std::sync::Arc;

use cherry_git_application::{
    CancellationToken, CaptureListener, CodeDocument, CodeSurfaceListener, DiffSides,
    FileHistorySource, FileVersions, GitError,
};
use cherry_git_domain::{BlameLine, FileHistoryEntry, is_media_path};

use super::*;
use crate::repository_controller::tests::{NoFiles, immediate_spawner};

/// Records what it is asked and answers as told.
#[derive(Default)]
pub(crate) struct FakeSurface {
    listener: RefCell<Option<CodeSurfaceListener>>,
    pub sent: RefCell<Vec<CodeSurfaceCommand>>,
    pub bounds: Cell<SurfaceBounds>,
    pub visible: Cell<bool>,
    pub focused: Cell<bool>,
    captures: RefCell<Vec<CaptureListener>>,
}

impl FakeSurface {
    pub(crate) fn report(&self, event: CodeSurfaceEvent) {
        let listener = self.listener.borrow().clone().expect("a listener");
        listener(event);
    }

    /// Answers the picture asked for last.
    fn picture(&self, image: Option<SurfaceImage>) {
        let done = self.captures.borrow_mut().pop().expect("a capture");
        done(image);
    }

    /// The content shown last.
    pub(crate) fn content(&self) -> Option<CodeContent> {
        self.sent
            .borrow()
            .iter()
            .rev()
            .find_map(|command| match command {
                CodeSurfaceCommand::Show(content) => Some(content.as_ref().clone()),
                _ => None,
            })
    }

    fn shows(&self) -> usize {
        self.sent
            .borrow()
            .iter()
            .filter(|command| matches!(command, CodeSurfaceCommand::Show(_)))
            .count()
    }
}

impl CodeSurface for FakeSurface {
    fn listen(&self, listener: CodeSurfaceListener) {
        *self.listener.borrow_mut() = Some(listener);
    }
    fn send(&self, command: CodeSurfaceCommand) {
        self.sent.borrow_mut().push(command);
    }
    fn set_bounds(&self, bounds: SurfaceBounds) {
        self.bounds.set(bounds);
    }
    fn set_visible(&self, visible: bool) {
        self.visible.set(visible);
    }
    fn set_focused(&self, focused: bool) {
        self.focused.set(focused);
    }
    fn capture(&self, done: CaptureListener) {
        self.captures.borrow_mut().push(done);
    }
}

/// An image.
pub(crate) const PICTURE: &[u8] = b"GIF89a\0\xff";

/// Every file reads "old" before and "new" after, except `*.bin` and
/// images (`added*` did not exist before).
struct Sides;

fn versions(path: &str) -> FileVersions {
    if is_media_path(path) {
        return FileVersions {
            old: (!path.starts_with("added")).then(|| PICTURE.to_vec()),
            new: Some(PICTURE.to_vec()),
        };
    }
    let new = if path.ends_with(".bin") {
        b"\0\xff".to_vec()
    } else {
        b"new\n".to_vec()
    };
    FileVersions {
        old: Some(b"old\n".to_vec()),
        new: Some(new),
    }
}

impl DiffSides for Sides {
    fn changed(&self, _: &Path, _: &ChangeTarget, path: &str) -> Result<FileVersions, GitError> {
        Ok(versions(path))
    }
    fn uncommitted(&self, _: &Path, _: ChangeSide, path: &str) -> Result<FileVersions, GitError> {
        Ok(versions(path))
    }
    fn conflicted(&self, _: &Path, path: &str) -> Result<FileVersions, GitError> {
        Ok(versions(path))
    }
}

/// Every version of a file is its revision's name.
struct NoHistory;

impl FileHistorySource for NoHistory {
    fn file_history(
        &self,
        _: &Path,
        _: &str,
        _: bool,
        _: usize,
        _: usize,
        _: &CancellationToken,
    ) -> Result<Vec<FileHistoryEntry>, GitError> {
        Ok(Vec::new())
    }
    fn file_at(&self, _: &Path, revision: &str, path: &str) -> Result<Option<Vec<u8>>, GitError> {
        if is_media_path(path) {
            return Ok(Some(PICTURE.to_vec()));
        }
        Ok(Some(revision.as_bytes().to_vec()))
    }
    fn blame(
        &self,
        _: &Path,
        _: Option<&str>,
        _: &str,
        _: &CancellationToken,
    ) -> Result<Vec<BlameLine>, GitError> {
        Ok(Vec::new())
    }
}

pub(crate) struct Setup {
    pub surface: Rc<FakeSurface>,
    pub code: Rc<CodeSurfaceController>,
}

/// A controller for `window` whose surface is already loaded once code is
/// shown ([`Setup::ready`]).
pub(crate) fn setup(window: &MainWindow) -> Setup {
    let surface = Rc::new(FakeSurface::default());
    let created = Rc::clone(&surface);
    setup_with(
        window,
        surface,
        Box::new(move |_| Some(Rc::clone(&created) as _)),
    )
}

fn setup_with(window: &MainWindow, surface: Rc<FakeSurface>, create: CodeSurfaceSource) -> Setup {
    let code = CodeSurfaceController::new(
        window,
        CodeServices {
            create,
            texts: LoadDiffTexts::new(Arc::new(Sides), Arc::new(NoHistory), Arc::new(NoFiles)),
        },
        Rc::new(RepositoryWorker::inline()),
        immediate_spawner(),
    );
    Setup { surface, code }
}

impl Setup {
    /// `pane` comes on screen, the page loads, and the surface shows.
    pub(crate) fn ready(&self, window: &MainWindow, pane: CodePane) {
        place(window, pane);
        self.surface.report(CodeSurfaceEvent::Ready);
        wait(REVEAL_DELAY);
    }
}

/// Lets the surface draw what it was given and show.
pub(crate) fn settle() {
    wait(REVEAL_DELAY);
}

/// The roles of the preview shown.
pub(crate) fn roles(setup: &Setup) -> Vec<MediaRole> {
    match setup.surface.content() {
        Some(CodeContent::Media(media)) => {
            assert!(media.sides.iter().all(|side| side.file.is_some()));
            media.sides.into_iter().map(|side| side.role).collect()
        }
        other => panic!("not a preview: {other:?}"),
    }
}

pub(crate) fn place(window: &MainWindow, pane: CodePane) {
    let bridge = window.global::<CodeBridge>();
    bridge.invoke_placed(pane, 10.0, 20.0, 300.0, 200.0);
    bridge.invoke_pane_shown(pane, true);
}

fn wait(time: Duration) {
    i_slint_backend_testing::mock_elapsed_time(time);
}

fn window() -> MainWindow {
    i_slint_backend_testing::init_no_event_loop();
    MainWindow::new().unwrap()
}

fn document(text: &str) -> CodeContent {
    CodeContent::Document(CodeDocument {
        key: "k".into(),
        revision: 1,
        path: "a.rs".into(),
        text: text.into(),
        read_only: true,
    })
}

fn spec(path: &str, version: u64) -> DiffSpec {
    DiffSpec {
        root: "/repo".into(),
        origin: DiffOrigin::Uncommitted(ChangeSide::Unstaged),
        path: path.into(),
        version,
        has_lines: true,
        view: DiffViewPreference::default(),
        hunks: vec![SurfaceHunk { index: 0, line: 1 }],
        actions: vec![HunkAction::Stage],
        guide_column: None,
        trailing_whitespace: Vec::new(),
    }
}

fn set_overlays(window: &MainWindow, count: i32) {
    let bridge = window.global::<CodeBridge>();
    bridge.set_overlays(count);
    bridge.invoke_overlaps_changed();
}

fn dot() -> SurfaceImage {
    SurfaceImage {
        width: 1,
        height: 1,
        rgba: vec![9, 9, 9, 255],
    }
}

#[test]
fn the_surface_appears_over_the_pane_once_loaded() {
    let window = window();
    let setup = setup(&window);
    setup.code.show(CodePane::File, Some(document("a")));
    assert!(setup.surface.listener.borrow().is_none(), "not needed yet");
    place(&window, CodePane::File);
    assert!(!setup.code.is_embedded(CodePane::File), "the page loads");
    setup.surface.report(CodeSurfaceEvent::Ready);
    assert!(setup.code.is_embedded(CodePane::File));
    assert!(window.global::<CodeBridge>().get_embedded().file);
    assert_eq!(setup.surface.content(), Some(document("a")));
    assert!(!setup.surface.visible.get(), "it draws the content first");
    wait(REVEAL_DELAY);
    assert!(setup.surface.visible.get());
    assert_eq!(setup.surface.bounds.get().width, 300.0);
    // It follows the pane, and leaves with it.
    window
        .global::<CodeBridge>()
        .invoke_placed(CodePane::File, 10.0, 20.0, 400.0, 200.0);
    assert_eq!(setup.surface.bounds.get().width, 400.0);
    assert_eq!(setup.surface.shows(), 1, "the content did not change");
    window
        .global::<CodeBridge>()
        .invoke_pane_shown(CodePane::File, false);
    assert!(!setup.surface.visible.get());
}

#[test]
fn the_surface_is_created_ahead_of_time_once() {
    let window = window();
    let surface = Rc::new(FakeSurface::default());
    let count = Rc::new(Cell::new(0));
    let (created, counter) = (Rc::clone(&surface), Rc::clone(&count));
    let setup = setup_with(
        &window,
        surface,
        Box::new(move |_| {
            counter.set(counter.get() + 1);
            Some(Rc::clone(&created) as _)
        }),
    );
    setup.code.prepare();
    assert_eq!(count.get(), 0, "the first screen is drawn first");
    wait(PREPARE_DELAY);
    assert_eq!(count.get(), 1);
    setup.surface.report(CodeSurfaceEvent::Ready);
    assert!(!setup.surface.visible.get(), "nothing to show yet");
    setup.code.prepare();
    wait(PREPARE_DELAY);
    setup.code.show(CodePane::File, Some(document("a")));
    place(&window, CodePane::File);
    assert!(
        setup.code.is_embedded(CodePane::File),
        "no page to wait for"
    );
    wait(REVEAL_DELAY);
    assert!(setup.surface.visible.get());
    assert_eq!(count.get(), 1);
}

#[test]
fn code_shown_first_creates_the_surface_at_once() {
    let window = window();
    let setup = setup(&window);
    setup.code.prepare();
    setup.code.show(CodePane::File, Some(document("a")));
    setup.ready(&window, CodePane::File);
    let sent = setup.surface.sent.borrow().len();
    wait(PREPARE_DELAY);
    assert_eq!(setup.surface.sent.borrow().len(), sent, "not started again");
}

#[test]
fn theme_and_labels_are_sent_first_and_when_they_change() {
    let window = window();
    let setup = setup(&window);
    setup.code.show(CodePane::File, Some(document("a")));
    place(&window, CodePane::File);
    let sent = |index: usize| setup.surface.sent.borrow()[index].clone();
    let CodeSurfaceCommand::Theme(theme) = sent(0) else {
        panic!("the theme comes first");
    };
    assert!(theme.colors.iter().all(|(_, color)| color.len() == 9));
    let CodeSurfaceCommand::Labels(labels) = sent(1) else {
        panic!("then the labels");
    };
    assert!(labels.contains(&("conflict".into(), "Conflict {}".into())));
    let bridge = window.global::<CodeBridge>();
    bridge.invoke_theme_changed();
    bridge.invoke_labels_changed();
    assert_eq!(setup.surface.sent.borrow().len(), 2, "nothing changed");
    window
        .global::<crate::ui::Theme>()
        .set_font_family_mono("Other".into());
    bridge.invoke_theme_changed();
    assert!(
        matches!(sent(2), CodeSurfaceCommand::Theme(changed) if changed.font_family == "Other")
    );
}

#[test]
fn without_a_surface_the_app_keeps_its_own_views() {
    let window = window();
    let setup = setup_with(&window, Rc::default(), Box::new(|_| None));
    setup.code.show(CodePane::File, Some(document("a")));
    place(&window, CodePane::File);
    assert!(!setup.code.is_embedded(CodePane::File));
    setup
        .code
        .show_diff(CodePane::File, ShownDiff::Ready(Box::new(spec("a", 1))));
    assert!(!setup.code.is_embedded(CodePane::File));
}

#[test]
fn a_page_that_fails_or_never_loads_gives_the_panes_back() {
    i_slint_backend_testing::init_no_event_loop();
    for fail in [true, false] {
        let window = MainWindow::new().unwrap();
        let setup = setup(&window);
        setup.code.show(CodePane::File, Some(document("a")));
        place(&window, CodePane::File);
        if fail {
            setup.surface.report(CodeSurfaceEvent::Failed("x".into()));
        } else {
            wait(READY_TIMEOUT);
        }
        assert_eq!(setup.code.state.borrow().phase, Phase::Unavailable);
        assert!(setup.code.surface.borrow().is_none());
    }
}

#[test]
fn a_dialog_swaps_the_surface_for_a_picture() {
    let window = window();
    let setup = setup(&window);
    setup.code.show(CodePane::Commit, Some(document("a")));
    setup.ready(&window, CodePane::Commit);
    assert!(setup.surface.visible.get());
    let bridge = window.global::<CodeBridge>();

    set_overlays(&window, 1);
    assert!(setup.surface.visible.get(), "until the picture is there");
    setup.surface.picture(Some(dot()));
    assert_eq!(bridge.get_still_pane(), CodePane::Commit);
    wait(STILL_DELAY);
    assert!(!setup.surface.visible.get());
    assert!(!setup.surface.focused.get());

    set_overlays(&window, 0);
    assert!(setup.surface.visible.get(), "nothing to draw anew");
    assert_eq!(bridge.get_still_pane(), CodePane::None);
}

#[test]
fn a_picture_that_never_comes_does_not_keep_the_surface() {
    let window = window();
    let setup = setup(&window);
    setup.code.show(CodePane::Commit, Some(document("a")));
    setup.ready(&window, CodePane::Commit);
    window.global::<CodeBridge>().set_popup_open(true);
    window.global::<CodeBridge>().invoke_overlaps_changed();
    wait(CAPTURE_TIMEOUT);
    assert!(!setup.surface.visible.get());
    // Arriving late, it changes nothing.
    setup.surface.picture(Some(dot()));
    assert_eq!(
        window.global::<CodeBridge>().get_still_pane(),
        CodePane::None
    );
}

#[test]
fn an_overlap_that_ends_before_the_picture_changes_nothing() {
    let window = window();
    let setup = setup(&window);
    setup.code.show(CodePane::Commit, Some(document("a")));
    setup.ready(&window, CodePane::Commit);
    set_overlays(&window, 1);
    set_overlays(&window, 0);
    setup.surface.picture(Some(dot()));
    wait(CAPTURE_TIMEOUT);
    assert!(setup.surface.visible.get());
}

#[test]
fn the_file_editor_takes_the_surface_and_gives_it_back() {
    let window = window();
    let setup = setup(&window);
    setup.code.show(CodePane::Commit, Some(document("diff")));
    setup.ready(&window, CodePane::Commit);
    // The dialog fades in.
    set_overlays(&window, 1);
    setup.surface.picture(Some(dot()));
    wait(STILL_DELAY);
    setup.code.show(CodePane::Editor, Some(document("file")));
    window.global::<CodeBridge>().invoke_focus_requested();
    place(&window, CodePane::Editor);
    wait(REVEAL_DELAY);
    assert!(setup.surface.visible.get());
    assert!(setup.surface.focused.get());
    assert_eq!(setup.surface.content(), Some(document("file")));
    let bridge = window.global::<CodeBridge>();
    assert_eq!(
        bridge.get_still_pane(),
        CodePane::Commit,
        "its picture stays behind the dialog"
    );
    // A dialog above the editor has a picture of its own below it.
    set_overlays(&window, 2);
    setup.surface.picture(Some(dot()));
    wait(STILL_DELAY);
    assert!(bridge.get_has_editor_still());
    assert!(!setup.surface.visible.get());
    // Both close.
    bridge.invoke_pane_shown(CodePane::Editor, false);
    set_overlays(&window, 0);
    wait(REVEAL_DELAY);
    assert!(setup.surface.visible.get());
    assert!(!bridge.get_has_editor_still());
    assert_eq!(setup.surface.content(), Some(document("diff")));
}

#[test]
fn diffs_read_their_texts_once_for_each_version() {
    let window = window();
    let setup = setup(&window);
    let show = |spec: DiffSpec| {
        setup
            .code
            .show_diff(CodePane::Changes, ShownDiff::Ready(Box::new(spec)));
    };
    show(spec("a.rs", 1));
    setup.ready(&window, CodePane::Changes);
    let Some(CodeContent::Diff(diff)) = setup.surface.content() else {
        panic!("a diff");
    };
    assert_eq!(
        (diff.original.as_str(), diff.modified.as_str()),
        ("old\n", "new\n")
    );
    show(spec("a.rs", 1));
    assert_eq!(setup.surface.shows(), 1);
    let mut split = spec("a.rs", 1);
    split.view.layout = DiffLayout::SideBySide;
    show(split);
    let Some(CodeContent::Diff(split)) = setup.surface.content() else {
        panic!("a diff");
    };
    assert!(split.side_by_side);
    assert_eq!(split.revision, diff.revision, "the same texts");
    setup.code.show_diff(CodePane::Changes, ShownDiff::Loading);
    assert!(setup.code.is_embedded(CodePane::Changes), "it stays");
    setup.code.show_diff(CodePane::Changes, ShownDiff::Nothing);
    assert!(!setup.code.is_embedded(CodePane::Changes));
    show(spec("a.bin", 2));
    assert!(!setup.code.is_embedded(CodePane::Changes), "not text");
}

#[test]
fn hunk_buttons_of_an_outdated_diff_do_nothing() {
    let window = window();
    let setup = setup(&window);
    let used: Rc<RefCell<Vec<usize>>> = Rc::default();
    let record = Rc::clone(&used);
    setup.code.listen(
        CodePane::Changes,
        Rc::new(move |event| {
            if let CodeSurfaceEvent::Hunk { index, .. } = event {
                record.borrow_mut().push(*index);
            }
        }),
    );
    let hunk = |revision, index| CodeSurfaceEvent::Hunk {
        revision,
        index,
        action: HunkAction::Discard,
    };
    setup
        .code
        .show_diff(CodePane::Changes, ShownDiff::Ready(Box::new(spec("a", 1))));
    setup.ready(&window, CodePane::Changes);
    setup.surface.report(hunk(1, 0));
    setup
        .code
        .show_diff(CodePane::Changes, ShownDiff::Ready(Box::new(spec("b", 2))));
    setup.surface.report(hunk(1, 1));
    setup.surface.report(hunk(2, 2));
    assert_eq!(*used.borrow(), [0, 2]);
}

#[test]
fn the_commit_pane_uses_the_apps_view_beside_other_code() {
    let window = window();
    let setup = setup(&window);
    setup.code.show(CodePane::Commit, Some(document("commit")));
    setup.ready(&window, CodePane::Commit);
    setup
        .code
        .show(CodePane::Changes, Some(document("changes")));
    place(&window, CodePane::Changes);
    wait(REVEAL_DELAY);
    assert!(setup.code.is_embedded(CodePane::Changes));
    assert!(!setup.code.is_embedded(CodePane::Commit));
    assert_eq!(setup.surface.content(), Some(document("changes")));
    // The floating agent lies over the changes: back to the app's view.
    window.global::<CodeBridge>().set_main_obstructed(true);
    window.global::<CodeBridge>().invoke_overlaps_changed();
    assert!(!setup.code.is_embedded(CodePane::Changes));
    assert!(setup.code.is_embedded(CodePane::Commit));
}

#[test]
fn shortcuts_reach_the_app_or_the_pane() {
    let window = window();
    let setup = setup(&window);
    let toggled = Rc::new(Cell::new(0));
    let count = Rc::clone(&toggled);
    window.on_toggle_terminal_requested(move || count.set(count.get() + 1));
    let passed: Rc<RefCell<Vec<CodeSurfaceEvent>>> = Rc::default();
    let record = Rc::clone(&passed);
    setup.code.listen(
        CodePane::Editor,
        Rc::new(move |event| record.borrow_mut().push(event.clone())),
    );
    set_overlays(&window, 1);
    setup.code.show(CodePane::Editor, Some(document("a")));
    setup.ready(&window, CodePane::Editor);
    setup
        .surface
        .report(CodeSurfaceEvent::Shortcut(SurfaceShortcut::Terminal));
    assert_eq!(toggled.get(), 1);
    let save = CodeSurfaceEvent::Shortcut(SurfaceShortcut::Save);
    setup.surface.report(save.clone());
    let escape = CodeSurfaceEvent::Shortcut(SurfaceShortcut::Escape);
    setup.surface.report(escape.clone());
    assert_eq!(*passed.borrow(), [save, escape]);
    setup.surface.report(CodeSurfaceEvent::Selection(true));
    assert!(window.global::<CodeBridge>().get_has_selection());
    window
        .global::<CodeBridge>()
        .invoke_edit(CodeEditKind::Undo);
    assert_eq!(
        setup.surface.sent.borrow().last(),
        Some(&CodeSurfaceCommand::Edit(EditCommand::Undo))
    );
}

fn picture(path: &str, version: u64) -> ShownDiff {
    ShownDiff::Ready(Box::new(DiffSpec {
        has_lines: false,
        hunks: Vec::new(),
        actions: Vec::new(),
        ..spec(path, version)
    }))
}

#[test]
fn images_are_previewed_and_read_again_without_a_restart() {
    let window = window();
    let setup = setup(&window);
    setup.code.show_diff(CodePane::Changes, picture("a.png", 1));
    setup.ready(&window, CodePane::Changes);
    assert!(setup.code.is_embedded(CodePane::Changes));
    assert_eq!(roles(&setup), [MediaRole::Before, MediaRole::After]);
    let shows = setup.surface.shows();
    setup.code.show_diff(CodePane::Changes, picture("a.png", 2));
    assert_eq!(setup.surface.shows(), shows, "nothing changed");
    setup
        .code
        .show_diff(CodePane::Changes, picture("added.png", 3));
    assert_eq!(roles(&setup), [MediaRole::After]);
    // Leaving frees the files.
    setup.code.show_diff(CodePane::Changes, ShownDiff::Nothing);
    assert!(!setup.code.is_embedded(CodePane::Changes));
    assert!(matches!(
        setup.surface.sent.borrow().last(),
        Some(CodeSurfaceCommand::Forget(key)) if key.ends_with("added.png")
    ));
}

#[test]
fn files_without_lines_or_preview_stay_with_the_apps_own_view() {
    let window = window();
    let setup = setup(&window);
    setup.code.show(CodePane::File, Some(document("a")));
    setup.ready(&window, CodePane::File);
    for path in ["mode-changed.sh", "data.bin"] {
        setup.code.show_diff(CodePane::File, picture(path, 1));
        assert!(!setup.code.is_embedded(CodePane::File), "{path}");
    }
}

#[test]
fn a_version_that_cannot_be_previewed_is_kept_without_a_file() {
    let file = cherry_git_domain::MediaFile::new(PICTURE.to_vec()).unwrap();
    let sides = media_sides(
        &DiffOrigin::Conflict {
            ours: "main".into(),
            theirs: "dev".into(),
        },
        MediaVersions {
            old: Some(MediaVersion::Other),
            new: Some(MediaVersion::File(file.clone())),
        },
    );
    assert_eq!(
        sides,
        [
            MediaSide {
                role: MediaRole::Current("main".into()),
                file: None,
            },
            MediaSide {
                role: MediaRole::Incoming("dev".into()),
                file: Some(file),
            },
        ]
    );
}
