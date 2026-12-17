//! The embedded code editor: puts the one [`CodeSurface`] over the code pane
//! on top, gives it that pane's content, and takes it away while the app
//! draws something over it.
//!
//! The surface is a native view above everything Slint draws. When a dialog,
//! menu, or drag overlaps it, a picture is taken, the pane shows the
//! picture, and the surface hides; it returns once nothing overlaps.
//!
//! Panes use it only once it has loaded and has their text. Until then, and
//! for good when it is missing or fails, they show the app's own code views
//! ([`CodePaneFlags`] tells Slint which), so the feature controllers keep
//! feeding both.
//!
//! Creating the surface blocks the UI thread for a moment, so it is created
//! ahead of time, once a repository has been open for [`PREPARE_DELAY`];
//! sooner if code comes on screen first.
//!
//! Everything here belongs to the UI thread; only reading the two versions
//! of a diff runs on the repository worker.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::time::Duration;

use cherry_git_application::{
    CodeContent, CodeDiff, CodeMedia, CodeSurface, CodeSurfaceCommand, CodeSurfaceEvent, DiffTexts,
    DiffTextsError, DiffVersions, EditCommand, LoadDiffTexts, MediaRole, MediaSide, MediaVersion,
    MediaVersions, SurfaceBounds, SurfaceHunk, SurfaceImage, SurfaceShortcut, SurfaceTheme,
};
use cherry_git_domain::{
    ChangeSide, ChangeTarget, DiffContext, DiffLayout, DiffViewPreference, FileComparison,
    FileSide, HunkAction,
};
use slint::{ComponentHandle, Rgba8Pixel, SharedPixelBuffer};

use crate::repository_controller::LocalSpawner;
use crate::repository_worker::RepositoryWorker;
use crate::ui::{
    CodeBridge, CodeEditKind, CodeLabels, CodePane, CodePaneFlags, CodeShortcut, CodeThemeData,
    MainWindow,
};

/// Creates the surface inside a window, or `None` when this system cannot
/// show one. Called at most once (see the module documentation).
pub type CodeSurfaceSource = Box<dyn Fn(&slint::Window) -> Option<Rc<dyn CodeSurface>>>;

/// What the embedded code editor needs.
pub struct CodeServices {
    /// Creates the surface.
    pub create: CodeSurfaceSource,
    /// Reads both versions of a changed file (repository worker).
    pub texts: LoadDiffTexts,
}

/// How long the surface may take to load before the app stops waiting.
const READY_TIMEOUT: Duration = Duration::from_secs(10);
/// How long after a repository opens the surface is created, if no code was
/// shown before: the first screen has been drawn by then.
pub(crate) const PREPARE_DELAY: Duration = Duration::from_secs(2);
/// Longest wait for a picture before the surface hides without one.
const CAPTURE_TIMEOUT: Duration = Duration::from_millis(100);
/// Time for the window to draw the picture under the surface.
const STILL_DELAY: Duration = Duration::from_millis(20);
/// Time for the surface to draw new content before it shows.
const REVEAL_DELAY: Duration = Duration::from_millis(50);

/// The panes, the one on top first.
const PANES: [CodePane; 5] = [
    CodePane::Editor,
    CodePane::Conflicts,
    CodePane::File,
    CodePane::Changes,
    CodePane::Commit,
];

/// Where a diff's two versions come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DiffOrigin {
    /// A file changed by a commit, stash, comparison, or the working tree.
    Target(ChangeTarget),
    /// An uncommitted file, on one side of the index.
    Uncommitted(ChangeSide),
    /// Two versions of a file.
    Compared(FileComparison),
    /// One version of a file, to preview.
    File(FileSide),
    /// Both sides of a conflicted file, by name, to preview.
    Conflict { ours: String, theirs: String },
}

/// A diff to show, besides its texts. A file without text to compare is
/// previewed when it turns out to be an image or video.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffSpec {
    pub root: PathBuf,
    pub origin: DiffOrigin,
    pub path: String,
    /// Differs each time the diff was read again: the texts are, too.
    pub version: u64,
    /// The diff has lines. Without any, only a preview can be shown.
    pub has_lines: bool,
    pub view: DiffViewPreference,
    pub hunks: Vec<SurfaceHunk>,
    pub actions: Vec<HunkAction>,
    pub guide_column: Option<usize>,
    pub trailing_whitespace: Vec<usize>,
}

impl DiffSpec {
    /// Whether `self` and `other` have the same texts.
    fn same_texts(&self, other: &Self) -> bool {
        (&self.root, &self.origin, &self.path, self.version)
            == (&other.root, &other.origin, &other.path, other.version)
    }
}

/// What a pane's diff is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ShownDiff {
    /// Being read: what is shown stays.
    Loading,
    /// There is none, or it has no text.
    Nothing,
    /// This one.
    Ready(Box<DiffSpec>),
}

/// Receives the surface's events for a pane.
type EventListener = Rc<dyn Fn(&CodeSurfaceEvent)>;
/// Builds a pane's content when it is needed.
type ContentSource = Rc<dyn Fn() -> Option<CodeContent>>;
/// Told when a pane starts or stops being drawn by the surface.
type EmbeddedListener = Rc<dyn Fn(bool)>;

enum Content {
    Fixed(Rc<CodeContent>),
    Live(ContentSource),
}

impl Content {
    fn get(&self) -> Option<CodeContent> {
        match self {
            Self::Fixed(content) => Some(content.as_ref().clone()),
            Self::Live(source) => source(),
        }
    }
}

#[derive(Default)]
struct Pane {
    bounds: SurfaceBounds,
    /// The pane is fully on screen.
    shown: bool,
    content: Option<Content>,
    /// Raised with each change of `content`.
    stamp: u64,
    /// The diff shown or being read, its texts, and its read in flight.
    diff: Option<DiffSpec>,
    texts: Option<Rc<DiffTexts>>,
    reading: bool,
    generation: u64,
    revision: u64,
    listener: Option<EventListener>,
    embedded_listener: Option<EmbeddedListener>,
}

impl Pane {
    /// Shows nothing: the app's own view takes over.
    fn clear(&mut self) {
        self.texts = None;
        self.content = None;
        self.stamp += 1;
    }

    /// The name of the preview shown, if it is one.
    fn preview_key(&self) -> Option<String> {
        match &self.content {
            Some(Content::Fixed(content)) => match content.as_ref() {
                CodeContent::Media(media) => Some(media.key.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    /// Shows `versions` of the pane's diff. The same ones read again stay
    /// as they are, so a refresh does not restart a video.
    fn preview(&mut self, pane: CodePane, versions: MediaVersions) {
        self.texts = None;
        let Some(spec) = &self.diff else { return };
        let content = CodeContent::Media(CodeMedia {
            key: format!("media:{pane:?}:{}", spec.path),
            path: spec.path.clone(),
            sides: media_sides(&spec.origin, versions),
        });
        if matches!(&self.content, Some(Content::Fixed(shown)) if **shown == content) {
            return;
        }
        self.content = Some(Content::Fixed(Rc::new(content)));
        self.stamp += 1;
    }
}

/// The versions that exist, named after where they come from.
fn media_sides(origin: &DiffOrigin, versions: MediaVersions) -> Vec<MediaSide> {
    let (old, new) = match origin {
        DiffOrigin::File(_) => (MediaRole::Only, MediaRole::Only),
        DiffOrigin::Conflict { ours, theirs } => (
            MediaRole::Current(ours.clone()),
            MediaRole::Incoming(theirs.clone()),
        ),
        DiffOrigin::Target(_) | DiffOrigin::Uncommitted(_) | DiffOrigin::Compared(_) => {
            (MediaRole::Before, MediaRole::After)
        }
    };
    [(old, versions.old), (new, versions.new)]
        .into_iter()
        .filter_map(|(role, version)| {
            let file = match version? {
                MediaVersion::File(file) => Some(file),
                MediaVersion::Other => None,
            };
            Some(MediaSide { role, file })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    /// Not created yet.
    #[default]
    Idle,
    /// Created; its page loads.
    Starting,
    Ready,
    /// Missing or broken: the app's own views are used.
    Unavailable,
}

/// Where the surface is. The `u64` tells an outdated timer or picture.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Screen {
    #[default]
    Hidden,
    /// Drawing the pane's content before it shows.
    Revealing(CodePane, u64),
    Visible(CodePane),
    /// Waiting for the picture that takes its place.
    Freezing(CodePane, u64),
}

#[derive(Default)]
struct State {
    phase: Phase,
    panes: [Pane; PANES.len()],
    screen: Screen,
    token: u64,
    /// The pane and stamp the surface was given last.
    sent: Option<(CodePane, u64)>,
    bounds: Option<SurfaceBounds>,
    embedded: CodePaneFlags,
    /// The file editor wants the keyboard focus when it shows.
    focus_editor: bool,
    theme: Option<SurfaceTheme>,
    labels: Option<CodeLabels>,
}

impl State {
    fn pane(&self, pane: CodePane) -> Option<&Pane> {
        self.panes.get(index(pane)?)
    }

    fn pane_mut(&mut self, pane: CodePane) -> Option<&mut Pane> {
        self.panes.get_mut(index(pane)?)
    }

    fn next_token(&mut self) -> u64 {
        self.token += 1;
        self.token
    }
}

fn index(pane: CodePane) -> Option<usize> {
    PANES.iter().position(|known| *known == pane)
}

/// What lies over the panes.
#[derive(Debug, Clone, Copy, Default)]
struct Overlaps {
    dialogs: i32,
    popup: bool,
    main_obstructed: bool,
}

/// UI-thread handle of the embedded editor; see the module documentation.
pub(crate) struct CodeSurfaceController {
    window: slint::Weak<MainWindow>,
    services: CodeServices,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    surface: RefCell<Option<Rc<dyn CodeSurface>>>,
    state: RefCell<State>,
    /// Guards against reacting to changes made while reacting.
    updating: Cell<bool>,
    update_again: Cell<bool>,
    /// Creates the surface after [`PREPARE_DELAY`].
    prepare: slint::Timer,
    this: Weak<Self>,
}

impl CodeSurfaceController {
    pub(crate) fn new(
        window: &MainWindow,
        services: CodeServices,
        worker: Rc<RepositoryWorker>,
        spawn: LocalSpawner,
    ) -> Rc<Self> {
        let controller = Rc::new_cyclic(|this| Self {
            window: window.as_weak(),
            services,
            worker,
            spawn,
            surface: RefCell::default(),
            state: RefCell::default(),
            updating: Cell::new(false),
            update_again: Cell::new(false),
            prepare: slint::Timer::default(),
            this: this.clone(),
        });
        controller.wire(window);
        controller
    }

    fn wire(self: &Rc<Self>, window: &MainWindow) {
        let bridge = window.global::<CodeBridge>();
        let on = |run: fn(&Self)| {
            let this = self.this.clone();
            move || {
                if let Some(this) = this.upgrade() {
                    run(&this);
                }
            }
        };
        bridge.on_overlaps_changed(on(Self::update));
        bridge.on_theme_changed(on(Self::send_theme));
        bridge.on_labels_changed(on(Self::send_labels));
        bridge.on_focus_requested(on(Self::focus_editor));
        let this = self.this.clone();
        bridge.on_placed(move |pane, x, y, width, height| {
            if let Some(this) = this.upgrade() {
                let bounds = SurfaceBounds {
                    x,
                    y,
                    width,
                    height,
                };
                if let Some(pane) = this.state.borrow_mut().pane_mut(pane) {
                    pane.bounds = bounds;
                }
                this.update();
            }
        });
        let this = self.this.clone();
        bridge.on_pane_shown(move |pane, shown| {
            if let Some(this) = this.upgrade() {
                if let Some(pane) = this.state.borrow_mut().pane_mut(pane) {
                    pane.shown = shown;
                }
                this.update();
            }
        });
        let this = self.this.clone();
        bridge.on_edit(move |kind| {
            if let Some(this) = this.upgrade() {
                this.send(CodeSurfaceCommand::Edit(match kind {
                    CodeEditKind::Undo => EditCommand::Undo,
                    CodeEditKind::Redo => EditCommand::Redo,
                    CodeEditKind::Cut => EditCommand::Cut,
                    CodeEditKind::Copy => EditCommand::Copy,
                    CodeEditKind::Paste => EditCommand::Paste,
                }));
                this.focus_editor();
            }
        });
    }

    /// Calls `listener` with the events about `pane`. Edits and texts go to
    /// every pane's listener (the document they name may be off screen).
    pub(crate) fn listen(&self, pane: CodePane, listener: EventListener) {
        if let Some(pane) = self.state.borrow_mut().pane_mut(pane) {
            pane.listener = Some(listener);
        }
    }

    /// Calls `listener` when the surface starts or stops drawing `pane`.
    pub(crate) fn on_embedded(&self, pane: CodePane, listener: EmbeddedListener) {
        if let Some(pane) = self.state.borrow_mut().pane_mut(pane) {
            pane.embedded_listener = Some(listener);
        }
    }

    /// "Not committed yet" in the app's language.
    pub(crate) fn not_committed(&self) -> String {
        self.window
            .upgrade()
            .map(|window| window.global::<CodeBridge>().get_labels())
            .map(|labels| labels.not_committed.to_string())
            .unwrap_or_default()
    }

    /// Whether the surface draws `pane`.
    pub(crate) fn is_embedded(&self, pane: CodePane) -> bool {
        is_set(&self.state.borrow().embedded, pane)
    }

    /// Shows `content` in `pane`; `None` gives the pane back to the app's
    /// own view.
    pub(crate) fn show(&self, pane: CodePane, content: Option<CodeContent>) {
        self.set_content(
            pane,
            content.map(|content| Content::Fixed(Rc::new(content))),
        );
    }

    /// Shows what `source` returns in `pane`, asking for it each time the
    /// surface needs it.
    pub(crate) fn show_live(&self, pane: CodePane, source: Option<ContentSource>) {
        self.set_content(pane, source.map(Content::Live));
    }

    fn set_content(&self, pane: CodePane, content: Option<Content>) {
        let mut previewed = None;
        if let Some(pane) = self.state.borrow_mut().pane_mut(pane) {
            if content.is_none() && pane.content.is_none() && !pane.reading {
                return;
            }
            previewed = pane.preview_key();
            pane.content = content;
            pane.stamp += 1;
            pane.diff = None;
            pane.texts = None;
            pane.reading = false;
            pane.generation += 1;
        }
        self.forget_preview(previewed);
        self.update();
    }

    /// Frees the images or videos of a preview no longer shown; they can be
    /// large.
    fn forget_preview(&self, key: Option<String>) {
        if let Some(key) = key {
            self.send(CodeSurfaceCommand::Forget(key));
        }
    }

    /// Shows a diff in `pane`, reading its texts when they are not read
    /// yet. The diff shown before stays meanwhile.
    pub(crate) fn show_diff(&self, pane: CodePane, diff: ShownDiff) {
        let spec = match diff {
            ShownDiff::Loading => return,
            ShownDiff::Nothing => return self.set_content(pane, None),
            ShownDiff::Ready(spec) => *spec,
        };
        let generation = {
            let mut state = self.state.borrow_mut();
            if state.phase == Phase::Unavailable {
                return;
            }
            let Some(slot) = state.pane_mut(pane) else {
                return;
            };
            if slot.diff.as_ref() == Some(&spec) {
                return;
            }
            let read = slot.diff.as_ref().is_some_and(|old| old.same_texts(&spec));
            slot.diff = Some(spec.clone());
            if read {
                None
            } else {
                // A file or blame has nothing in common with the diff.
                if !matches!(&slot.content, Some(Content::Fixed(shown))
                    if matches!(shown.as_ref(), CodeContent::Diff(_) | CodeContent::Media(_)))
                {
                    slot.content = None;
                }
                slot.reading = true;
                slot.generation += 1;
                Some(slot.generation)
            }
        };
        match generation {
            Some(generation) => self.read_texts(pane, spec, generation),
            None => self.present_diff(pane),
        }
        self.update();
    }

    fn read_texts(&self, pane: CodePane, spec: DiffSpec, generation: u64) {
        let query = self.services.texts.clone();
        let result = self.worker.run(move || match &spec.origin {
            DiffOrigin::Target(target) => query.changed(&spec.root, target, &spec.path),
            DiffOrigin::Uncommitted(side) => query.uncommitted(&spec.root, *side, &spec.path),
            DiffOrigin::Compared(comparison) => query.compared(&spec.root, comparison),
            DiffOrigin::File(side) => query.compared(
                &spec.root,
                &FileComparison {
                    left: None,
                    right: side.clone(),
                },
            ),
            DiffOrigin::Conflict { .. } => query.conflicted(&spec.root, &spec.path),
        });
        let this = self.this.clone();
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else { return };
            if let Some(this) = this.upgrade() {
                this.texts_read(pane, generation, result);
            }
        }));
    }

    fn texts_read(
        &self,
        pane: CodePane,
        generation: u64,
        result: Result<DiffVersions, DiffTextsError>,
    ) {
        let forget = {
            let mut state = self.state.borrow_mut();
            let Some(slot) = state.pane_mut(pane) else {
                return;
            };
            if slot.generation != generation {
                return;
            }
            slot.reading = false;
            let previewed = slot.preview_key();
            let has_lines = slot.diff.as_ref().is_some_and(|diff| diff.has_lines);
            match result {
                Ok(DiffVersions::Text(texts)) if has_lines => {
                    slot.revision += 1;
                    slot.texts = Some(Rc::new(texts));
                }
                // Equal texts (a file mode change, for example).
                Ok(DiffVersions::Text(_)) => slot.clear(),
                Ok(DiffVersions::Media(versions)) => slot.preview(pane, versions),
                Err(error) => {
                    // Binary or too large, for example: the app's own view
                    // shows what git says about it.
                    tracing::debug!(
                        error = &error as &dyn std::error::Error,
                        "the code editor cannot show a diff"
                    );
                    slot.clear();
                }
            }
            previewed.filter(|key| slot.preview_key().as_ref() != Some(key))
        };
        self.forget_preview(forget);
        self.present_diff(pane);
        self.update();
    }

    /// Makes the pane's content from its diff and texts.
    fn present_diff(&self, pane: CodePane) {
        let mut state = self.state.borrow_mut();
        let Some(slot) = state.pane_mut(pane) else {
            return;
        };
        if slot.reading {
            return;
        }
        let (Some(spec), Some(texts)) = (&slot.diff, &slot.texts) else {
            return;
        };
        let content = CodeContent::Diff(CodeDiff {
            key: format!("diff:{pane:?}:{}", spec.path),
            revision: slot.revision,
            path: spec.path.clone(),
            original: texts.old.clone(),
            modified: texts.new.clone(),
            side_by_side: spec.view.layout == DiffLayout::SideBySide,
            full_file: spec.view.context == DiffContext::FullFile,
            hunks: spec.hunks.clone(),
            actions: spec.actions.clone(),
            guide_column: spec.guide_column,
            trailing_whitespace: spec.trailing_whitespace.clone(),
        });
        slot.content = Some(Content::Fixed(Rc::new(content)));
        slot.stamp += 1;
    }

    /// Sends `command` once the surface exists.
    pub(crate) fn send(&self, command: CodeSurfaceCommand) {
        let surface = self.surface.borrow().clone();
        if let Some(surface) = surface {
            surface.send(command);
        }
    }

    /// Gives the file editor the keyboard focus, now or when it shows.
    fn focus_editor(&self) {
        let visible = {
            let mut state = self.state.borrow_mut();
            state.focus_editor = true;
            state.screen == Screen::Visible(CodePane::Editor)
        };
        if visible {
            self.with_surface(|surface| surface.set_focused(true));
        }
    }

    fn with_surface(&self, run: impl FnOnce(&dyn CodeSurface)) {
        let surface = self.surface.borrow().clone();
        if let Some(surface) = surface {
            run(surface.as_ref());
        }
    }

    fn overlaps(&self) -> Overlaps {
        self.window
            .upgrade()
            .map(|window| {
                let bridge = window.global::<CodeBridge>();
                Overlaps {
                    dialogs: bridge.get_overlays(),
                    popup: bridge.get_popup_open() || bridge.get_dragging(),
                    main_obstructed: bridge.get_main_obstructed(),
                }
            })
            .unwrap_or_default()
    }

    /// Brings the surface in line with the panes and what overlaps them.
    fn update(&self) {
        // Setting Slint properties below may report changes back here.
        if self.updating.replace(true) {
            self.update_again.set(true);
            return;
        }
        loop {
            self.update_again.set(false);
            self.update_once();
            if !self.update_again.get() {
                break;
            }
        }
        self.updating.set(false);
    }

    fn update_once(&self) {
        let overlaps = self.overlaps();
        let start = {
            let state = self.state.borrow();
            state.phase == Phase::Idle
                && state
                    .panes
                    .iter()
                    .any(|pane| pane.shown && (pane.content.is_some() || pane.reading))
        };
        if start {
            self.start();
        }
        if self.state.borrow().phase == Phase::Ready {
            self.publish_embedded(overlaps);
            self.place(overlaps);
        }
    }

    /// Creates the surface soon, so the first code shown does not wait for
    /// it. Does nothing when it was created or is about to be.
    pub(crate) fn prepare(&self) {
        if self.state.borrow().phase != Phase::Idle || self.prepare.running() {
            return;
        }
        let this = self.this.clone();
        self.prepare
            .start(slint::TimerMode::SingleShot, PREPARE_DELAY, move || {
                if let Some(this) = this.upgrade()
                    && this.state.borrow().phase == Phase::Idle
                {
                    this.start();
                }
            });
    }

    /// Creates the surface and waits for its page.
    fn start(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        self.state.borrow_mut().phase = Phase::Starting;
        let Some(surface) = (self.services.create)(window.window()) else {
            self.state.borrow_mut().phase = Phase::Unavailable;
            return;
        };
        *self.surface.borrow_mut() = Some(Rc::clone(&surface));
        let this = self.this.clone();
        surface.listen(Rc::new(move |event| {
            if let Some(this) = this.upgrade() {
                this.received(&event);
            }
        }));
        self.send_theme();
        self.send_labels();
        let this = self.this.clone();
        slint::Timer::single_shot(READY_TIMEOUT, move || {
            if let Some(this) = this.upgrade()
                && this.state.borrow().phase == Phase::Starting
            {
                this.fail("it took too long to load");
            }
        });
    }

    /// Goes back to the app's own views for good.
    fn fail(&self, reason: &str) {
        tracing::warn!(
            reason,
            "the embedded code editor stopped; using the built-in code views"
        );
        self.hide();
        self.surface.borrow_mut().take();
        self.state.borrow_mut().phase = Phase::Unavailable;
        self.clear_still(CodePane::Editor);
        self.clear_still(CodePane::None);
        self.set_embedded(CodePaneFlags::default());
    }

    /// Tells Slint which panes the surface draws.
    fn publish_embedded(&self, overlaps: Overlaps) {
        let flags = {
            let state = self.state.borrow();
            let uses = |pane: CodePane| {
                state
                    .pane(pane)
                    .is_some_and(|pane| pane.content.is_some() || pane.reading)
            };
            let changes = uses(CodePane::Changes) && !overlaps.main_obstructed;
            let changes_shown =
                changes && state.pane(CodePane::Changes).is_some_and(|pane| pane.shown);
            let file = uses(CodePane::File) && !overlaps.main_obstructed;
            let file_shown = file && state.pane(CodePane::File).is_some_and(|pane| pane.shown);
            CodePaneFlags {
                editor: uses(CodePane::Editor),
                conflicts: uses(CodePane::Conflicts),
                file,
                changes,
                // There is one surface; beside another pane's code the
                // commit details use the app's own view.
                commit: uses(CodePane::Commit) && !changes_shown && !file_shown,
            }
        };
        self.set_embedded(flags);
    }

    fn set_embedded(&self, flags: CodePaneFlags) {
        let listeners: Vec<(EmbeddedListener, bool)> = {
            let mut state = self.state.borrow_mut();
            if state.embedded == flags {
                return;
            }
            let before = std::mem::replace(&mut state.embedded, flags.clone());
            PANES
                .into_iter()
                .filter(|pane| is_set(&before, *pane) != is_set(&flags, *pane))
                .filter_map(|pane| {
                    let listener = state.pane(pane)?.embedded_listener.clone()?;
                    Some((listener, is_set(&flags, pane)))
                })
                .collect()
        };
        if let Some(window) = self.window.upgrade() {
            window.global::<CodeBridge>().set_embedded(flags);
        }
        for (listener, embedded) in listeners {
            listener(embedded);
        }
    }

    /// The pane the surface belongs over, and whether nothing overlaps it.
    fn owner(&self, overlaps: Overlaps) -> Option<(CodePane, bool)> {
        let state = self.state.borrow();
        let owner = PANES.into_iter().find(|pane| {
            is_set(&state.embedded, *pane)
                && state
                    .pane(*pane)
                    .is_some_and(|pane| pane.shown && pane.content.is_some())
        })?;
        // The file editor is itself a dialog.
        let own = i32::from(owner == CodePane::Editor);
        let clear = overlaps.dialogs <= own
            && !overlaps.popup
            && state
                .pane(owner)
                .is_some_and(|pane| !pane.bounds.is_empty());
        Some((owner, clear))
    }

    fn place(&self, overlaps: Overlaps) {
        let owner = self.owner(overlaps);
        let wanted = owner.and_then(|(pane, clear)| clear.then_some(pane));
        let screen = self.state.borrow().screen;
        match screen {
            Screen::Visible(pane) if wanted == Some(pane) => {
                self.sync(pane);
            }
            // Nothing overlaps it any more: the picture is not needed.
            Screen::Freezing(pane, _) if wanted == Some(pane) => {
                self.state.borrow_mut().screen = Screen::Visible(pane);
                self.clear_still(pane);
                self.sync(pane);
            }
            Screen::Revealing(pane, _) if wanted == Some(pane) => {
                self.sync(pane);
            }
            Screen::Visible(pane) | Screen::Freezing(pane, _)
                if wanted.is_none() && self.is_shown(pane) =>
            {
                if matches!(screen, Screen::Visible(_)) {
                    self.freeze(pane);
                }
            }
            Screen::Hidden => {
                if let Some(pane) = wanted {
                    self.reveal(pane);
                }
            }
            Screen::Visible(_) | Screen::Freezing(..) | Screen::Revealing(..) => {
                self.hide();
                if let Some(pane) = wanted {
                    self.reveal(pane);
                }
            }
        }
        for pane in PANES {
            if !self.is_shown(pane) {
                self.clear_still(pane);
            }
        }
    }

    fn is_shown(&self, pane: CodePane) -> bool {
        self.state
            .borrow()
            .pane(pane)
            .is_some_and(|pane| pane.shown && pane.content.is_some())
    }

    /// Gives the surface `pane`'s place and content, if they changed.
    /// Returns whether the content did.
    fn sync(&self, pane: CodePane) -> bool {
        let (bounds, content) = {
            let mut state = self.state.borrow_mut();
            let Some(slot) = state.pane(pane) else {
                return false;
            };
            let (wanted, stamp) = (slot.bounds, slot.stamp);
            let bounds = (state.bounds != Some(wanted)).then_some(wanted);
            state.bounds = Some(wanted);
            let content = (state.sent != Some((pane, stamp))).then(|| {
                state.pane(pane).and_then(|slot| match &slot.content {
                    Some(Content::Fixed(content)) => Some(Content::Fixed(Rc::clone(content))),
                    Some(Content::Live(source)) => Some(Content::Live(Rc::clone(source))),
                    None => None,
                })
            });
            state.sent = Some((pane, stamp));
            (bounds, content.flatten())
        };
        if let Some(bounds) = bounds {
            self.with_surface(|surface| surface.set_bounds(bounds));
        }
        // Asked for without a borrow: the source reads its own state.
        match content.and_then(|content| content.get()) {
            Some(content) => {
                self.send(CodeSurfaceCommand::Show(Box::new(content)));
                true
            }
            None => false,
        }
    }

    fn reveal(&self, pane: CodePane) {
        let changed = self.sync(pane);
        let token = {
            let mut state = self.state.borrow_mut();
            let token = state.next_token();
            state.screen = Screen::Revealing(pane, token);
            token
        };
        if !changed {
            self.revealed(pane, token);
            return;
        }
        let this = self.this.clone();
        slint::Timer::single_shot(REVEAL_DELAY, move || {
            if let Some(this) = this.upgrade() {
                this.revealed(pane, token);
            }
        });
    }

    fn revealed(&self, pane: CodePane, token: u64) {
        let focus = {
            let mut state = self.state.borrow_mut();
            if state.screen != Screen::Revealing(pane, token) {
                return;
            }
            state.screen = Screen::Visible(pane);
            pane == CodePane::Editor && state.focus_editor
        };
        self.with_surface(|surface| {
            surface.set_visible(true);
            if focus {
                surface.set_focused(true);
            }
        });
        self.clear_still(pane);
    }

    /// Puts a picture in place of the surface, then hides it.
    fn freeze(&self, pane: CodePane) {
        let token = {
            let mut state = self.state.borrow_mut();
            let token = state.next_token();
            state.screen = Screen::Freezing(pane, token);
            token
        };
        // The keyboard belongs to what opened above.
        self.with_surface(|surface| surface.set_focused(false));
        let this = self.this.clone();
        slint::Timer::single_shot(CAPTURE_TIMEOUT, move || {
            if let Some(this) = this.upgrade() {
                this.frozen(pane, token);
            }
        });
        let this = self.this.clone();
        self.with_surface(|surface| {
            surface.capture(Box::new(move |image| {
                if let Some(this) = this.upgrade() {
                    this.captured(pane, token, image);
                }
            }));
        });
    }

    fn captured(&self, pane: CodePane, token: u64, image: Option<SurfaceImage>) {
        if self.state.borrow().screen != Screen::Freezing(pane, token) {
            return;
        }
        if let Some(image) = image.as_ref().and_then(to_slint) {
            self.set_still(pane, image);
        }
        let this = self.this.clone();
        slint::Timer::single_shot(STILL_DELAY, move || {
            if let Some(this) = this.upgrade() {
                this.frozen(pane, token);
            }
        });
    }

    fn frozen(&self, pane: CodePane, token: u64) {
        if self.state.borrow().screen == Screen::Freezing(pane, token) {
            self.hide();
            self.update();
        }
    }

    fn hide(&self) {
        {
            let mut state = self.state.borrow_mut();
            if state.screen == Screen::Hidden {
                return;
            }
            state.screen = Screen::Hidden;
        }
        self.with_surface(|surface| {
            surface.set_visible(false);
            surface.set_focused(false);
        });
    }

    fn set_still(&self, pane: CodePane, image: slint::Image) {
        if let Some(window) = self.window.upgrade() {
            let bridge = window.global::<CodeBridge>();
            if pane == CodePane::Editor {
                bridge.set_editor_still(image);
                bridge.set_has_editor_still(true);
            } else {
                bridge.set_still(image);
                bridge.set_still_pane(pane);
            }
        }
    }

    /// Drops `pane`'s picture ([`CodePane::None`]: whichever is kept for
    /// the panes other than the file editor).
    fn clear_still(&self, pane: CodePane) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let bridge = window.global::<CodeBridge>();
        if pane == CodePane::Editor {
            if bridge.get_has_editor_still() {
                bridge.set_has_editor_still(false);
                bridge.set_editor_still(slint::Image::default());
            }
        } else if bridge.get_still_pane() != CodePane::None
            && (pane == CodePane::None || bridge.get_still_pane() == pane)
        {
            bridge.set_still_pane(CodePane::None);
            bridge.set_still(slint::Image::default());
        }
    }

    fn send_theme(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let theme = surface_theme(&window.global::<CodeBridge>().get_theme());
        if self.surface.borrow().is_none() || self.state.borrow().theme.as_ref() == Some(&theme) {
            return;
        }
        self.state.borrow_mut().theme = Some(theme.clone());
        self.send(CodeSurfaceCommand::Theme(theme));
        self.refresh_stills();
    }

    fn send_labels(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let labels = window.global::<CodeBridge>().get_labels();
        if self.surface.borrow().is_none() || self.state.borrow().labels.as_ref() == Some(&labels) {
            return;
        }
        self.state.borrow_mut().labels = Some(labels.clone());
        self.send(CodeSurfaceCommand::Labels(surface_labels(&labels)));
    }

    /// The colors changed under a dialog (Settings): the picture behind it
    /// is of the old ones, so it goes; the pane's plain background shows.
    fn refresh_stills(&self) {
        if self.state.borrow().screen == Screen::Hidden {
            self.clear_still(CodePane::Editor);
            self.clear_still(CodePane::None);
        }
    }

    fn received(&self, event: &CodeSurfaceEvent) {
        match event {
            CodeSurfaceEvent::Ready => {
                let starting = {
                    let mut state = self.state.borrow_mut();
                    let starting = state.phase == Phase::Starting;
                    if starting {
                        state.phase = Phase::Ready;
                    }
                    starting
                };
                if starting {
                    self.update();
                }
            }
            CodeSurfaceEvent::Failed(message) => {
                if self.state.borrow().phase == Phase::Starting {
                    self.fail(message);
                } else {
                    // One failed action does not make the editor unusable.
                    tracing::warn!(message, "the embedded code editor reported an error");
                }
            }
            CodeSurfaceEvent::Selection(any) => {
                if let Some(window) = self.window.upgrade() {
                    window.global::<CodeBridge>().set_has_selection(*any);
                }
            }
            CodeSurfaceEvent::Edited { .. } | CodeSurfaceEvent::Text { .. } => {
                let listeners: Vec<EventListener> = self
                    .state
                    .borrow()
                    .panes
                    .iter()
                    .filter_map(|pane| pane.listener.clone())
                    .collect();
                for listener in listeners {
                    listener(event);
                }
            }
            CodeSurfaceEvent::Shortcut(shortcut) => self.shortcut(*shortcut, event),
            CodeSurfaceEvent::Hunk { revision, .. } => {
                let current = {
                    let state = self.state.borrow();
                    state.sent.is_some_and(|(pane, _)| {
                        state
                            .pane(pane)
                            .is_some_and(|pane| !pane.reading && pane.revision == *revision)
                    })
                };
                if current {
                    self.tell_shown(event);
                }
            }
            CodeSurfaceEvent::BlameRow(_)
            | CodeSurfaceEvent::Conflict { .. }
            | CodeSurfaceEvent::ResetConflicts => self.tell_shown(event),
        }
    }

    /// Passes `event` to the pane the surface shows.
    fn tell_shown(&self, event: &CodeSurfaceEvent) {
        let listener = {
            let state = self.state.borrow();
            match state.screen {
                Screen::Visible(pane) => state.pane(pane).and_then(|pane| pane.listener.clone()),
                _ => None,
            }
        };
        if let Some(listener) = listener {
            listener(event);
        }
    }

    fn shortcut(&self, shortcut: SurfaceShortcut, event: &CodeSurfaceEvent) {
        let in_editor = self.state.borrow().screen == Screen::Visible(CodePane::Editor);
        let shortcut = match shortcut {
            SurfaceShortcut::Agent => CodeShortcut::Agent,
            SurfaceShortcut::Terminal => CodeShortcut::Terminal,
            SurfaceShortcut::Train => CodeShortcut::Train,
            SurfaceShortcut::RepositorySettings => CodeShortcut::RepositorySettings,
            SurfaceShortcut::Escape if !in_editor => CodeShortcut::Escape,
            _ => return self.tell_shown(event),
        };
        // What the shortcut opens takes the keyboard focus.
        self.with_surface(|surface| surface.set_focused(false));
        if let Some(window) = self.window.upgrade() {
            window.invoke_run_code_shortcut(shortcut);
        }
    }
}

fn is_set(flags: &CodePaneFlags, pane: CodePane) -> bool {
    match pane {
        CodePane::None => false,
        CodePane::Editor => flags.editor,
        CodePane::Conflicts => flags.conflicts,
        CodePane::File => flags.file,
        CodePane::Changes => flags.changes,
        CodePane::Commit => flags.commit,
    }
}

fn to_slint(image: &SurfaceImage) -> Option<slint::Image> {
    let bytes = usize::try_from(u64::from(image.width) * u64::from(image.height) * 4).ok()?;
    (bytes > 0 && image.rgba.len() == bytes).then(|| {
        slint::Image::from_rgba8(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
            &image.rgba,
            image.width,
            image.height,
        ))
    })
}

fn surface_theme(theme: &CodeThemeData) -> SurfaceTheme {
    let colors = [
        ("background", theme.background),
        ("fg", theme.fg),
        ("muted", theme.muted),
        ("faint", theme.faint),
        ("line", theme.line),
        ("hover", theme.hover),
        ("raised", theme.raised),
        ("accent", theme.accent),
        ("accentSoft", theme.accent_soft),
        ("selection", theme.accent.with_alpha(0.3)),
        ("green", theme.green),
        ("red", theme.red),
        ("amber", theme.amber),
        ("addBackground", theme.add_background),
        ("deleteBackground", theme.delete_background),
        ("hunkBackground", theme.hunk_background),
        ("keyword", theme.keyword),
        ("string", theme.string),
        ("comment", theme.comment),
        ("number", theme.number),
        ("type", theme.r#type),
        ("function", theme.function),
        ("operator", theme.operator),
        ("punctuation", theme.punctuation),
        ("attribute", theme.attribute),
        ("tag", theme.tag),
    ];
    SurfaceTheme {
        dark: theme.dark,
        colors: colors
            .into_iter()
            .map(|(name, color)| (name.to_owned(), hex(color)))
            .collect(),
        font_family: theme.font_family.to_string(),
        font_size: theme.font_size,
    }
}

fn hex(color: slint::Color) -> String {
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        color.red(),
        color.green(),
        color.blue(),
        color.alpha()
    )
}

fn surface_labels(labels: &CodeLabels) -> Vec<(String, String)> {
    [
        ("direction", if labels.rtl { "rtl" } else { "ltr" }),
        ("stage", &labels.stage),
        ("unstage", &labels.unstage),
        ("discard", &labels.discard),
        ("conflict", &labels.conflict),
        ("current", &labels.current),
        ("incoming", &labels.incoming),
        ("keepCurrent", &labels.keep_current),
        ("keepIncoming", &labels.keep_incoming),
        ("bothCurrentFirst", &labels.both_current_first),
        ("bothIncomingFirst", &labels.both_incoming_first),
        ("notResolved", &labels.not_resolved),
        ("result", &labels.result),
        ("resultEdited", &labels.result_edited),
        ("reset", &labels.reset),
        ("before", &labels.before),
        ("after", &labels.after),
        ("noPreview", &labels.no_preview),
        ("kilobytes", &labels.kilobytes),
        ("megabytes", &labels.megabytes),
    ]
    .into_iter()
    .map(|(name, text)| (name.to_owned(), text.to_owned()))
    .collect()
}

#[cfg(test)]
pub(crate) mod tests;
