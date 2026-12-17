//! The quick editor: files opened in tabs from the sidebar's file tree or anywhere
//! else a file is shown, edited with live syntax colors, and saved back to
//! the working tree.
//!
//! Thread ownership: the [`FileEditorController`] lives on the UI thread and
//! is only used from Slint callbacks, timers, and futures run with the
//! injected local spawner. Reading and saving run on the repository worker;
//! highlighting runs on its own worker (it can take a while on large
//! files) and is cancelled when the text changes again. Results come back
//! as futures; a result for an older read, save, or highlight is ignored.
//!
//! The active tab holds the whole text; the dialog's text input holds only
//! the lines around the view (an [`EditWindow`]), because it lays out all
//! its text on every key press. Each edit of the window is put back into
//! the tab's text, the colored lines in view are redrawn (unchanged lines
//! keep their last colors), and highlighting is scheduled after a short
//! pause in typing. When the view scrolls near the window's edge, the
//! window moves, keeping the cursor and selection where it can.
//!
//! Highlighting a large file first colors the lines up to the view, then
//! the whole file.
//!
//! Change markers beside the line numbers compare the edited text with the
//! file in the `HEAD` commit, read on the repository worker when a tab is
//! first shown and again after the repository reloads (a commit or a
//! checkout may have moved `HEAD`). The comparison runs on the highlight
//! worker with the same pause in typing, so markers follow unsaved edits.
//!
//! Where the embedded code editor draws the dialog's text (see
//! [`CodeSurfaceController`]), it holds the whole text itself and reports
//! each edit, which is applied to the tab's text; the window, the colored
//! lines, and highlighting are then not used. Each tab has an id that names
//! it there, and a revision raised when the app replaces its text.
//!
//! Each repository keeps its own tabs while the app runs: opening another
//! repository hides the editor and puts the tabs aside (unsaved changes
//! included), and those of the repository opened come back. A read or save
//! that finishes after a switch updates the tab of its own repository.
//! Nothing is kept across restarts.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cherry_git_application::{
    CancellationToken, CodeContent, CodeDocument, CodeSurfaceCommand, CodeSurfaceEvent,
    FileEditError, HeadFile, OpenFile, SaveFile, SurfaceShortcut, SyntaxHighlighter,
};
use cherry_git_domain::{
    DiffViewPreference, FileSide, LineChanges, LineEnding, TextDocument, TextDocumentError,
    TextEdit, apply_text_edits, is_media_path, language_for_path, line_changes,
};
use slint::ComponentHandle;

use crate::bindings::{
    apply_code_view, apply_file_editor, clear_code_view, replace_editor_text, set_content_columns,
    set_editor_text_and_selection, show_window_text,
};
use crate::code_surface_controller::{CodeSurfaceController, DiffOrigin, DiffSpec, ShownDiff};
use crate::presenters::{
    EditWindow, HighlightCache, indent_unit, insert_indent, line_count, line_of, mark_changes,
    max_columns, present_code, tab_titles, window_lines,
};
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::ui::{CodePane, FileEditorBridge, MainWindow};
use crate::view_models::{CodeLine, EditorLoad, EditorPrompt, EditorTabView, FileEditorViewModel};

/// Pause in typing before the text is highlighted again.
pub(crate) const HIGHLIGHT_DELAY: Duration = Duration::from_millis(150);

/// Lines drawn above and below the ones in view, so scrolling a little
/// needs no redraw.
const LINE_MARGIN: usize = 20;

/// Longest a comparison with the committed file may take before it settles
/// for coarser markers (very different large files).
const CHANGES_DEADLINE: Duration = Duration::from_millis(500);

/// Files with this many more lines than reach the view are highlighted in
/// two passes: up to the view first, then the whole file.
const TWO_PASS_LINES: usize = 500;

/// Start of the names tabs have in the embedded code editor.
const KEY_PREFIX: &str = "edit:";

/// Application use cases behind the editor.
#[derive(Clone)]
pub struct FileEditorServices {
    /// Reads a file as editable text (repository worker).
    pub open: OpenFile,
    /// Saves edited text (repository worker).
    pub save: SaveFile,
    /// Reads the file in the last commit, for change markers (repository
    /// worker).
    pub head: HeadFile,
    /// Colors code (highlight worker).
    pub highlighter: std::sync::Arc<dyn SyntaxHighlighter>,
}

/// One open file.
#[derive(Default)]
struct Tab {
    /// Names the tab in the embedded code editor.
    id: u64,
    /// Raised each time the app replaces `text`.
    revision: u64,
    path: String,
    load: EditorLoad,
    /// The file as opened or last saved.
    document: TextDocument,
    /// The text being edited.
    text: String,
    highlight: HighlightCache,
    save_failed: bool,
    /// Generation of the read in flight.
    read_generation: u64,
    /// The file in the last commit, compared for change markers.
    base: Base,
    /// Whether `base` was read (or is being read) since `HEAD` last may
    /// have moved.
    base_read: bool,
    /// Generation of the `HEAD` read in flight.
    base_generation: u64,
    /// The lines that differ from `base` (as of the last comparison).
    changes: LineChanges,
}

/// The file in the last commit.
#[derive(Default, Clone)]
enum Base {
    /// Not known (not read yet, or it could not be read): no markers.
    #[default]
    Unknown,
    /// Not in the last commit: every line is new.
    New,
    /// The committed text.
    Text(Arc<str>),
}

impl Tab {
    fn key(&self) -> String {
        format!("{KEY_PREFIX}{}", self.id)
    }

    /// Whether the embedded code editor can hold the text unchanged: it
    /// reads a lone carriage return as a line break and drops a byte-order
    /// mark, so saving would change the file elsewhere.
    fn embeddable(&self) -> bool {
        self.load == EditorLoad::Ready
            && !self.text.contains('\r')
            && !self.text.starts_with('\u{feff}')
    }

    fn dirty(&self) -> bool {
        self.load == EditorLoad::Ready && self.text != self.document.text
    }
}

/// The tabs of a repository not open now, kept until it opens again.
#[derive(Default)]
struct KeptTabs {
    tabs: Vec<Tab>,
    active: Option<usize>,
}

#[derive(Default)]
struct State {
    /// The repository the tabs belong to.
    root: Option<PathBuf>,
    open: bool,
    tabs: Vec<Tab>,
    active: Option<usize>,
    /// The tabs of other repositories opened since the app started (kept in
    /// memory only).
    kept: HashMap<PathBuf, KeptTabs>,
    /// Id of the tab opened last.
    last_id: u64,
    prompt: EditorPrompt,
    saving: bool,
    /// Generation of the save in flight (see `saving`).
    save_generation: u64,
    /// Lines drawn: first and count.
    drawn: (usize, usize),
    /// Lines in view: first and count.
    visible: (usize, usize),
    /// The lines of the active tab the text input holds.
    window: EditWindow,
    /// Lines in the active tab.
    line_count: usize,
    generation: u64,
    highlight_generation: u64,
    highlight_cancel: Option<CancellationToken>,
    /// Generation of the change comparison in flight.
    changes_generation: u64,
}

impl State {
    /// The tabs of repository `root`: the current ones, or those kept.
    fn tabs_of(&mut self, root: &Path) -> Option<&mut Vec<Tab>> {
        if self.root.as_deref() == Some(root) {
            Some(&mut self.tabs)
        } else {
            self.kept.get_mut(root).map(|kept| &mut kept.tabs)
        }
    }

    /// The tab the embedded code editor calls `key`, in any repository.
    fn tab_by_key(&mut self, key: &str) -> Option<&mut Tab> {
        let id: u64 = key.strip_prefix(KEY_PREFIX)?.parse().ok()?;
        self.tabs
            .iter_mut()
            .chain(self.kept.values_mut().flat_map(|kept| &mut kept.tabs))
            .find(|tab| tab.id == id)
    }
}

/// Construction parameters for [`FileEditorController`].
pub(crate) struct FileEditorParts {
    pub window: slint::Weak<MainWindow>,
    pub services: FileEditorServices,
    pub worker: Rc<RepositoryWorker>,
    pub highlight_worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
    pub repository: Rc<RepositoryController>,
    /// Pause before highlighting; zero highlights at once (tests).
    pub highlight_delay: Duration,
}

/// UI-thread handle of the quick editor; see the module documentation.
pub(crate) struct FileEditorController {
    window: slint::Weak<MainWindow>,
    services: FileEditorServices,
    worker: Rc<RepositoryWorker>,
    highlight_worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    repository: Rc<RepositoryController>,
    highlight_delay: Duration,
    highlight_timer: slint::Timer,
    state: RefCell<State>,
    /// What each line slot of the view shows (see `apply_code_view`).
    shown_lines: RefCell<Vec<Option<CodeLine>>>,
    /// The embedded code editor, where there is one.
    code: RefCell<Option<Rc<CodeSurfaceController>>>,
}

impl FileEditorController {
    pub(crate) fn new(parts: FileEditorParts) -> Rc<Self> {
        Rc::new(Self {
            window: parts.window,
            services: parts.services,
            worker: parts.worker,
            highlight_worker: parts.highlight_worker,
            spawn: parts.spawn,
            repository: parts.repository,
            highlight_delay: parts.highlight_delay,
            highlight_timer: slint::Timer::default(),
            state: RefCell::new(State {
                visible: (0, 80),
                ..State::default()
            }),
            shown_lines: RefCell::new(Vec::new()),
            code: RefCell::default(),
        })
    }

    /// Uses the embedded code editor for the dialog's text.
    pub(crate) fn set_code(self: &Rc<Self>, code: Rc<CodeSurfaceController>) {
        let weak = Rc::downgrade(self);
        code.listen(
            CodePane::Editor,
            Rc::new(move |event| {
                if let Some(this) = weak.upgrade() {
                    this.code_event(event);
                }
            }),
        );
        let weak = Rc::downgrade(self);
        code.on_embedded(
            CodePane::Editor,
            Rc::new(move |embedded| {
                let Some(this) = weak.upgrade() else { return };
                if embedded {
                    this.render_code();
                } else if this.state.borrow().open {
                    // The app's own editor takes over with the text as it is.
                    this.show_text();
                }
            }),
        );
        *self.code.borrow_mut() = Some(code);
    }

    fn embedded(&self) -> bool {
        self.code
            .borrow()
            .as_ref()
            .is_some_and(|code| code.is_embedded(CodePane::Editor))
    }

    fn send_code(&self, command: CodeSurfaceCommand) {
        let code = self.code.borrow().clone();
        if let Some(code) = code {
            code.send(command);
        }
    }

    /// Offers the active tab to the embedded code editor, or takes it back
    /// when there is none or it cannot be shown there.
    fn offer_code(self: &Rc<Self>) {
        let Some(code) = self.code.borrow().clone() else {
            return;
        };
        let embeddable = {
            let state = self.state.borrow();
            state
                .active
                .and_then(|active| state.tabs.get(active))
                .is_some_and(Tab::embeddable)
        };
        if let Some(preview) = self.preview() {
            code.show_diff(CodePane::Editor, ShownDiff::Ready(Box::new(preview)));
            return;
        }
        let weak = Rc::downgrade(self);
        code.show_live(
            CodePane::Editor,
            embeddable.then(|| {
                Rc::new(move || {
                    let this = weak.upgrade()?;
                    let state = this.state.borrow();
                    let tab = state.tabs.get(state.active?)?;
                    Some(CodeContent::Document(CodeDocument {
                        key: tab.key(),
                        revision: tab.revision,
                        path: tab.path.clone(),
                        text: tab.text.clone(),
                        read_only: false,
                    }))
                }) as Rc<dyn Fn() -> Option<CodeContent>>
            }),
        );
        self.render_code();
    }

    /// The active tab's file as a preview, when it is not text but named
    /// like an image or video.
    fn preview(&self) -> Option<DiffSpec> {
        let state = self.state.borrow();
        let tab = state.tabs.get(state.active?)?;
        let not_text = matches!(
            tab.load,
            EditorLoad::Binary | EditorLoad::TooLarge | EditorLoad::NotText
        );
        (not_text && is_media_path(&tab.path)).then_some(DiffSpec {
            root: state.root.clone()?,
            origin: DiffOrigin::File(FileSide::working(tab.path.as_str())),
            path: tab.path.clone(),
            version: tab.read_generation,
            has_lines: false,
            view: DiffViewPreference::default(),
            hunks: Vec::new(),
            actions: Vec::new(),
            guide_column: None,
            trailing_whitespace: Vec::new(),
        })
    }

    fn code_event(self: &Rc<Self>, event: &CodeSurfaceEvent) {
        match event {
            CodeSurfaceEvent::Edited {
                key,
                revision,
                edits,
                length,
            } => self.code_edited(key, *revision, edits, *length),
            CodeSurfaceEvent::Text {
                key,
                revision,
                text,
            } => self.code_text(key, *revision, |_| Some(text.clone())),
            CodeSurfaceEvent::Shortcut(shortcut) => self.code_shortcut(*shortcut),
            _ => {}
        }
    }

    fn code_edited(self: &Rc<Self>, key: &str, revision: u64, edits: &[TextEdit], length: usize) {
        self.code_text(key, revision, |text| apply_text_edits(text, edits, length));
    }

    /// Replaces the text of tab `key` with what `change` makes of it; asks
    /// for the whole text when that fails (an edit was missed). Ignores
    /// changes to a text the app has replaced since.
    fn code_text(
        self: &Rc<Self>,
        key: &str,
        revision: u64,
        change: impl FnOnce(&str) -> Option<String>,
    ) {
        let changed = {
            let mut state = self.state.borrow_mut();
            let Some(tab) = state.tab_by_key(key) else {
                return;
            };
            if tab.revision != revision || tab.load != EditorLoad::Ready {
                return;
            }
            change(&tab.text).map(|text| {
                let before = (tab.dirty(), tab.save_failed);
                tab.text = text;
                tab.save_failed = false;
                before != (tab.dirty(), false)
            })
        };
        match changed {
            Some(render) => {
                if render {
                    self.render();
                }
                self.schedule_highlight();
            }
            None => {
                tracing::debug!("an edit did not fit; reading the editor's text again");
                self.send_code(CodeSurfaceCommand::SendText(key.to_owned()));
            }
        }
    }

    fn code_shortcut(self: &Rc<Self>, shortcut: SurfaceShortcut) {
        match shortcut {
            SurfaceShortcut::Save => self.save(),
            SurfaceShortcut::CloseTab => {
                let active = self.state.borrow().active;
                if let Some(active) = active {
                    self.tab_closed(active);
                }
            }
            SurfaceShortcut::NextTab => self.cycle_tab(true),
            SurfaceShortcut::PreviousTab => self.cycle_tab(false),
            SurfaceShortcut::Escape => self.close_requested(),
            _ => {}
        }
    }

    /// Opens the working-tree file at repository path `path` in a tab (or
    /// shows its tab), and shows the editor.
    pub(crate) fn open(self: &Rc<Self>, path: &str) {
        let Some(root) = self.repository.repository_root() else {
            return;
        };
        if path.is_empty() {
            return;
        }
        self.switch_root(Some(root));
        let index = {
            let mut state = self.state.borrow_mut();
            state.open = true;
            match state.tabs.iter().position(|tab| tab.path == path) {
                Some(index) => index,
                None => {
                    state.last_id += 1;
                    let id = state.last_id;
                    state.tabs.push(Tab {
                        id,
                        path: path.to_owned(),
                        ..Tab::default()
                    });
                    state.tabs.len() - 1
                }
            }
        };
        let new = self.state.borrow().tabs[index].load == EditorLoad::Loading
            && self.state.borrow().tabs[index].read_generation == 0;
        self.activate(index);
        if new {
            self.read(index);
        }
    }

    /// Shows tab `index`.
    pub(crate) fn tab_selected(self: &Rc<Self>, index: usize) {
        if index < self.state.borrow().tabs.len() {
            self.activate(index);
        }
    }

    /// Shows the next (or previous) tab.
    pub(crate) fn cycle_tab(self: &Rc<Self>, forward: bool) {
        let next = {
            let state = self.state.borrow();
            let count = state.tabs.len();
            let Some(active) = state.active else { return };
            if count < 2 {
                return;
            }
            if forward {
                (active + 1) % count
            } else {
                (active + count - 1) % count
            }
        };
        self.activate(next);
    }

    /// Closes tab `index`, asking first when it has unsaved changes.
    pub(crate) fn tab_closed(self: &Rc<Self>, index: usize) {
        let dirty = {
            let state = self.state.borrow();
            let Some(tab) = state.tabs.get(index) else {
                return;
            };
            tab.dirty()
        };
        if dirty {
            self.activate(index);
            self.state.borrow_mut().prompt = EditorPrompt::DiscardTab(index);
            self.render();
        } else {
            self.remove_tab(index);
        }
    }

    /// Escape, the close button, or a click outside: answers an open
    /// question with Cancel, otherwise hides the editor. Its tabs (and their
    /// unsaved changes) stay open for the next file opened; only closing a
    /// tab closes it.
    pub(crate) fn close_requested(self: &Rc<Self>) {
        let mut state = self.state.borrow_mut();
        if state.prompt == EditorPrompt::None {
            state.open = false;
        } else {
            state.prompt = EditorPrompt::None;
        }
        drop(state);
        self.render();
    }

    /// The prompt's main action.
    pub(crate) fn prompt_confirmed(self: &Rc<Self>) {
        let prompt = std::mem::take(&mut self.state.borrow_mut().prompt);
        match prompt {
            EditorPrompt::None => {}
            EditorPrompt::DiscardTab(index) => self.remove_tab(index),
            EditorPrompt::ChangedOnDisk => self.save_with(true),
            EditorPrompt::DiscardEdits => self.discard_edits(),
        }
    }

    /// The discard button: asks before dropping the active tab's unsaved
    /// changes (nothing to do without any).
    pub(crate) fn discard_requested(&self) {
        if !self.active_tab_dirty() {
            return;
        }
        self.state.borrow_mut().prompt = EditorPrompt::DiscardEdits;
        self.render();
    }

    /// Puts the active tab back to the file as opened or last saved.
    fn discard_edits(self: &Rc<Self>) {
        let Some(active) = self.state.borrow().active else {
            return;
        };
        {
            let mut state = self.state.borrow_mut();
            let tab = &mut state.tabs[active];
            tab.text.clone_from(&tab.document.text);
            tab.revision += 1;
            tab.save_failed = false;
        }
        self.activate(active);
    }

    /// Changed on disk: drops the edits and reads the file again.
    pub(crate) fn prompt_reload(self: &Rc<Self>) {
        self.state.borrow_mut().prompt = EditorPrompt::None;
        self.retry();
    }

    /// Dismisses the prompt.
    pub(crate) fn prompt_cancelled(&self) {
        self.state.borrow_mut().prompt = EditorPrompt::None;
        self.render();
    }

    /// Reads the active file again.
    pub(crate) fn retry(self: &Rc<Self>) {
        let Some(active) = self.state.borrow().active else {
            return;
        };
        {
            let mut state = self.state.borrow_mut();
            let tab = &mut state.tabs[active];
            tab.load = EditorLoad::Loading;
            tab.save_failed = false;
        }
        self.render();
        self.read(active);
    }

    /// Saves the active file.
    pub(crate) fn save(self: &Rc<Self>) {
        self.save_with(false);
    }

    /// The user changed the text input's text (the window).
    pub(crate) fn edited(self: &Rc<Self>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let text = window.global::<FileEditorBridge>().get_text();
        self.window_edited(text.as_str());
    }

    /// Tab pressed with `anchor..focus` (window offsets) selected: replaces
    /// the selection with the file's indent.
    pub(crate) fn indent(self: &Rc<Self>, anchor: usize, focus: usize) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let unit = {
            let state = self.state.borrow();
            let Some(active) = state.active else { return };
            indent_unit(&state.tabs[active].text)
        };
        let text = window.global::<FileEditorBridge>().get_text();
        let (edited, cursor) = insert_indent(&text, anchor, focus, unit);
        set_editor_text_and_selection(&window, &edited, cursor, cursor);
        self.window_edited(&edited);
    }

    /// Lines `first..first + count` came into view; the text input's
    /// selection is `anchor..cursor` (window offsets). Moves the window when
    /// the view nears its edge, and redraws when it leaves the drawn lines.
    pub(crate) fn visible_lines(&self, first: usize, count: usize, anchor: usize, cursor: usize) {
        let moved = {
            let mut state = self.state.borrow_mut();
            state.visible = (first, count);
            let line_count = state.line_count;
            let current = state.window;
            match state.active.map(|active| &state.tabs[active]) {
                Some(tab)
                    if tab.load == EditorLoad::Ready
                        && !current.covers(first, count, line_count) =>
                {
                    let moved = move_window(&tab.text, current, (first, count), (anchor, cursor));
                    state.window = moved.0;
                    Some(moved)
                }
                _ => None,
            }
        };
        if let Some((moved, (anchor, focus))) = moved
            && let Some(window) = self.window.upgrade()
        {
            let text = {
                let state = self.state.borrow();
                state
                    .active
                    .map(|active| moved.slice(&state.tabs[active].text).to_owned())
                    .unwrap_or_default()
            };
            show_window_text(&window, &text, moved.first_line, anchor, focus);
        }
        let redraw = {
            let state = self.state.borrow();
            let (drawn_first, drawn_count) = state.drawn;
            first < drawn_first || first + count > drawn_first + drawn_count
        };
        if redraw {
            self.render_code();
        }
    }

    /// The entry `from` was renamed or moved to `to` (file tree): tabs of
    /// files at or inside it follow, unsaved changes included.
    pub(crate) fn paths_moved(self: &Rc<Self>, from: &str, to: &str) {
        let mut forgotten = Vec::new();
        let changed = {
            let mut state = self.state.borrow_mut();
            let mut changed = false;
            let mut last_id = state.last_id;
            for tab in &mut state.tabs {
                if cherry_git_domain::is_same_or_inside(&tab.path, from) {
                    let moved = format!("{to}{}", &tab.path[from.len()..]);
                    if language_for_path(&moved) != language_for_path(&tab.path) {
                        // The embedded editor takes a document's language
                        // when it first shows it.
                        forgotten.push(tab.key());
                        last_id += 1;
                        tab.id = last_id;
                    }
                    tab.path = moved;
                    // The language may differ: color it again.
                    tab.highlight = HighlightCache::default();
                    // The committed file is at the old path.
                    tab.base_read = false;
                    changed = true;
                }
            }
            state.last_id = last_id;
            changed
        };
        for key in forgotten {
            self.send_code(CodeSurfaceCommand::Forget(key));
        }
        if changed {
            self.offer_code();
            self.render();
            if self.state.borrow().open {
                self.highlight_now();
                self.refresh_changes();
            }
        }
    }

    /// The entry `path` was moved to the Trash (file tree): tabs of files
    /// at or inside it close, except those with unsaved changes (saving
    /// writes the file again).
    pub(crate) fn paths_removed(self: &Rc<Self>, path: &str) {
        let gone: Vec<usize> = {
            let state = self.state.borrow();
            state
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, tab)| {
                    cherry_git_domain::is_same_or_inside(&tab.path, path) && !tab.dirty()
                })
                .map(|(index, _)| index)
                .collect()
        };
        for index in gone.into_iter().rev() {
            self.remove_tab(index);
        }
    }

    /// The open repository changed: closes the editor (its files belong to
    /// the previous one). The same one read again: `HEAD` may have moved
    /// (a commit, a checkout), so change markers compare again.
    pub(crate) fn repository_opened(self: &Rc<Self>) {
        let root = self.repository.repository_root();
        if root.is_some() && self.state.borrow().root == root {
            let open = {
                let mut state = self.state.borrow_mut();
                for tab in &mut state.tabs {
                    tab.base_read = false;
                }
                state.open
            };
            if open {
                self.refresh_changes();
            }
        } else {
            self.switch_root(root);
        }
    }

    /// Makes `root` the repository whose tabs are shown: the tabs of the
    /// one left are kept (unsaved changes included) and those kept for
    /// `root` come back. The editor hides; its kept tabs show again the next
    /// time a file is opened there.
    fn switch_root(self: &Rc<Self>, root: Option<PathBuf>) {
        {
            let mut state = self.state.borrow_mut();
            if state.root == root {
                return;
            }
            let left = std::mem::replace(&mut state.root, root.clone());
            let tabs = std::mem::take(&mut state.tabs);
            let active = state.active.take();
            if let Some(left) = left
                && !tabs.is_empty()
            {
                state.kept.insert(left, KeptTabs { tabs, active });
            }
            if let Some(kept) = root.and_then(|root| state.kept.remove(&root)) {
                state.tabs = kept.tabs;
                state.active = kept.active;
                // `HEAD` may have moved while the repository was away.
                for tab in &mut state.tabs {
                    tab.base_read = false;
                }
            }
            state.open = false;
            state.prompt = EditorPrompt::None;
            state.saving = false;
            // Highlighting in flight was for the repository left.
            state.highlight_generation += 1;
            state.changes_generation += 1;
            if let Some(cancel) = state.highlight_cancel.take() {
                cancel.cancel();
            }
        }
        self.highlight_timer.stop();
        if let Some(window) = self.window.upgrade() {
            replace_editor_text(&window, "");
            clear_code_view(&window);
            self.shown_lines.borrow_mut().clear();
        }
        self.offer_code();
        self.render();
    }

    /// Puts the edited window text back into the active tab's text.
    fn window_edited(self: &Rc<Self>, edited: &str) {
        let changed = {
            let mut state = self.state.borrow_mut();
            let Some(active) = state.active else { return };
            let mut window = state.window;
            let tab = &mut state.tabs[active];
            if tab.load != EditorLoad::Ready || window.slice(&tab.text) == edited {
                return;
            }
            let was = (tab.dirty(), tab.save_failed);
            window.splice(&mut tab.text, edited);
            // The embedded editor, if it comes later, must take this text.
            tab.revision += 1;
            tab.save_failed = false;
            let lines = line_count(&tab.text);
            let columns = max_columns(&tab.text);
            state.window = window;
            state.line_count = lines;
            (was, columns)
        };
        let ((was_dirty, had_save_problem), columns) = changed;
        if let Some(window) = self.window.upgrade() {
            set_content_columns(&window, columns);
        }
        let is_dirty = self.active_tab_dirty();
        if was_dirty != is_dirty || had_save_problem {
            self.render();
        }
        self.render_code();
        self.schedule_highlight();
    }

    fn active_tab_dirty(&self) -> bool {
        let state = self.state.borrow();
        state
            .active
            .is_some_and(|active| state.tabs[active].dirty())
    }

    fn activate(self: &Rc<Self>, index: usize) {
        {
            let mut state = self.state.borrow_mut();
            state.active = Some(index);
            state.prompt = EditorPrompt::None;
        }
        self.offer_code();
        self.show_text();
        self.refresh_changes();
    }

    /// Shows the active tab's text from its top in the app's own editor.
    fn show_text(self: &Rc<Self>) {
        let Some(index) = self.state.borrow().active else {
            return;
        };
        if self.embedded() {
            self.render();
            self.render_code();
            return;
        }
        {
            let mut state = self.state.borrow_mut();
            state.drawn = (0, 0);
            state.visible.0 = 0;
            let count = state.visible.1;
            let text = &state.tabs[index].text;
            let lines = line_count(text);
            let (first, end) = window_lines(0, count, lines);
            state.window = EditWindow::of(text, first, end);
            state.line_count = lines;
        }
        let (text, columns) = {
            let state = self.state.borrow();
            let tab = &state.tabs[index];
            (
                state.window.slice(&tab.text).to_owned(),
                max_columns(&tab.text),
            )
        };
        if let Some(window) = self.window.upgrade() {
            replace_editor_text(&window, &text);
            set_content_columns(&window, columns);
        }
        self.render();
        self.render_code();
        let needs_highlight = {
            let state = self.state.borrow();
            let tab = &state.tabs[index];
            tab.load == EditorLoad::Ready
                && !tab
                    .highlight
                    .matches(&tab.text.split('\n').collect::<Vec<_>>())
        };
        if needs_highlight {
            self.highlight_now();
        }
    }

    fn remove_tab(self: &Rc<Self>, index: usize) {
        let closed;
        let next = {
            let mut state = self.state.borrow_mut();
            if index >= state.tabs.len() {
                return;
            }
            closed = state.tabs.remove(index).key();
            state.prompt = EditorPrompt::None;
            if state.tabs.is_empty() {
                None
            } else {
                let active = state.active.unwrap_or(0);
                Some(if active > index || active >= state.tabs.len() {
                    active.saturating_sub(1).min(state.tabs.len() - 1)
                } else {
                    active
                })
            }
        };
        self.send_code(CodeSurfaceCommand::Forget(closed));
        match next {
            Some(next) => self.activate(next),
            None => self.close(),
        }
    }

    fn close(self: &Rc<Self>) {
        {
            let mut state = self.state.borrow_mut();
            state.open = false;
            state.tabs.clear();
            state.active = None;
            state.prompt = EditorPrompt::None;
            state.saving = false;
            state.generation += 1;
            if let Some(cancel) = state.highlight_cancel.take() {
                cancel.cancel();
            }
        }
        self.highlight_timer.stop();
        if let Some(window) = self.window.upgrade() {
            replace_editor_text(&window, "");
            clear_code_view(&window);
            self.shown_lines.borrow_mut().clear();
        }
        self.offer_code();
        self.render();
    }

    /// Reads tab `index` from disk.
    fn read(self: &Rc<Self>, index: usize) {
        let (root, path, generation) = {
            let mut state = self.state.borrow_mut();
            let Some(root) = state.root.clone() else {
                return;
            };
            state.generation += 1;
            let generation = state.generation;
            let tab = &mut state.tabs[index];
            tab.read_generation = generation;
            (root, tab.path.clone(), generation)
        };
        let open = self.services.open.clone();
        let job_path = path.clone();
        let job_root = root.clone();
        let result = self.worker.run(move || open.execute(&job_root, &job_path));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else {
                return;
            };
            let active = {
                let mut state = this.state.borrow_mut();
                // The tab may belong to a repository left since (kept).
                let current = state.root.as_ref() == Some(&root);
                let Some(tabs) = state.tabs_of(&root) else {
                    return;
                };
                let Some(position) = tabs
                    .iter()
                    .position(|tab| tab.path == path && tab.read_generation == generation)
                else {
                    return;
                };
                let tab = &mut tabs[position];
                match result {
                    Ok(document) => {
                        tab.text.clone_from(&document.text);
                        tab.revision += 1;
                        tab.document = document;
                        tab.load = EditorLoad::Ready;
                        tab.highlight = HighlightCache::default();
                    }
                    Err(error) => {
                        tab.load = load_problem(&error);
                        if tab.load == EditorLoad::Failed {
                            tracing::warn!(
                                error = &error as &dyn std::error::Error,
                                "could not open a file in the editor"
                            );
                        }
                    }
                }
                current && state.active == Some(position)
            };
            if active {
                let index = this.state.borrow().active;
                if let Some(index) = index {
                    this.activate(index);
                }
            }
        }));
    }

    fn save_with(self: &Rc<Self>, overwrite: bool) {
        let (root, path, document, text, generation) = {
            let mut state = self.state.borrow_mut();
            let Some(root) = state.root.clone() else {
                return;
            };
            let Some(active) = state.active else { return };
            if state.saving || state.tabs[active].load != EditorLoad::Ready {
                return;
            }
            state.saving = true;
            state.save_generation += 1;
            let generation = state.save_generation;
            let tab = &state.tabs[active];
            (
                root,
                tab.path.clone(),
                tab.document.clone(),
                tab.text.clone(),
                generation,
            )
        };
        self.render();
        let save = self.services.save.clone();
        let job_path = path.clone();
        let job_root = root.clone();
        let result = self
            .worker
            .run(move || save.execute(&job_root, &job_path, &document, &text, overwrite));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await;
            {
                let mut state = this.state.borrow_mut();
                // Still the save the editor waits for (not one from before
                // a switch to another repository and back, or a closed
                // editor).
                let awaited = state.root.as_ref() == Some(&root)
                    && state.saving
                    && state.save_generation == generation;
                if awaited {
                    state.saving = false;
                }
                let active_path = state
                    .active
                    .and_then(|active| state.tabs.get(active))
                    .map(|tab| tab.path.clone());
                // The tab may belong to a repository left since (kept).
                let Some(tab) = state
                    .tabs_of(&root)
                    .and_then(|tabs| tabs.iter_mut().find(|tab| tab.path == path))
                else {
                    drop(state);
                    this.render();
                    return;
                };
                match result {
                    Some(Ok(saved)) => {
                        tab.document = saved;
                        tab.save_failed = false;
                    }
                    Some(Err(FileEditError::ChangedOnDisk)) => {
                        if awaited && active_path.as_deref() == Some(path.as_str()) {
                            state.prompt = EditorPrompt::ChangedOnDisk;
                        }
                    }
                    Some(Err(error)) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "could not save a file from the editor"
                        );
                        tab.save_failed = true;
                    }
                    None => tab.save_failed = true,
                }
            }
            this.render();
        }));
    }

    /// Highlights the text and compares it with the committed file after a
    /// pause in typing.
    fn schedule_highlight(self: &Rc<Self>) {
        if self.highlight_delay.is_zero() {
            self.highlight_now();
            self.compare_changes();
            return;
        }
        let weak = Rc::downgrade(self);
        self.highlight_timer.start(
            slint::TimerMode::SingleShot,
            self.highlight_delay,
            move || {
                if let Some(this) = weak.upgrade() {
                    this.highlight_now();
                    this.compare_changes();
                }
            },
        );
    }

    /// Change markers of the active tab: reads the committed file when it
    /// is not read yet (the comparison follows), otherwise compares again.
    fn refresh_changes(self: &Rc<Self>) {
        let read = {
            let state = self.state.borrow();
            let Some(active) = state.active else { return };
            let tab = &state.tabs[active];
            if tab.load != EditorLoad::Ready {
                return;
            }
            (!tab.base_read).then_some(active)
        };
        match read {
            Some(index) => self.read_base(index),
            None => self.compare_changes(),
        }
    }

    /// Reads tab `index`'s file in the last commit, then compares.
    fn read_base(self: &Rc<Self>, index: usize) {
        let (root, path, generation) = {
            let mut state = self.state.borrow_mut();
            let Some(root) = state.root.clone() else {
                return;
            };
            state.generation += 1;
            let generation = state.generation;
            let tab = &mut state.tabs[index];
            tab.base_read = true;
            tab.base_generation = generation;
            (root, tab.path.clone(), generation)
        };
        let head = self.services.head.clone();
        let (job_root, job_path) = (root.clone(), path.clone());
        let result = self.worker.run(move || head.execute(&job_root, &job_path));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else {
                return;
            };
            let active = {
                let mut state = this.state.borrow_mut();
                // The tab may belong to a repository left since (kept).
                let current = state.root.as_ref() == Some(&root);
                let active_path = state
                    .active
                    .and_then(|active| state.tabs.get(active))
                    .map(|tab| tab.path.clone());
                let Some(tab) = state.tabs_of(&root).and_then(|tabs| {
                    tabs.iter_mut()
                        .find(|tab| tab.path == path && tab.base_generation == generation)
                }) else {
                    return;
                };
                tab.base = match result {
                    Ok(Some(text)) => Base::Text(Arc::from(text)),
                    Ok(None) => Base::New,
                    Err(error) => {
                        // No markers; the file itself is still editable.
                        tracing::debug!(
                            error = &error as &dyn std::error::Error,
                            "no change markers: could not read the committed file"
                        );
                        Base::Unknown
                    }
                };
                current && active_path.as_deref() == Some(path.as_str())
            };
            if active {
                this.compare_changes();
            }
        }));
    }

    /// Compares the active tab's text with its committed file on the
    /// highlight worker, and shows the markers.
    fn compare_changes(self: &Rc<Self>) {
        let (path, base, text, generation) = {
            let mut state = self.state.borrow_mut();
            let Some(active) = state.active else { return };
            if state.tabs[active].load != EditorLoad::Ready {
                return;
            }
            state.changes_generation += 1;
            let generation = state.changes_generation;
            let tab = &state.tabs[active];
            (
                tab.path.clone(),
                tab.base.clone(),
                Arc::<str>::from(tab.text.as_str()),
                generation,
            )
        };
        let result = self.highlight_worker.run(move || match base {
            Base::Unknown => LineChanges::default(),
            Base::New => LineChanges::all_added(&text),
            Base::Text(base) => line_changes(&base, &text, Some(Instant::now() + CHANGES_DEADLINE)),
        });
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(changes) = result.await else {
                return;
            };
            {
                let mut state = this.state.borrow_mut();
                if state.changes_generation != generation {
                    return;
                }
                let Some(tab) = state.tabs.iter_mut().find(|tab| tab.path == path) else {
                    return;
                };
                tab.changes = changes;
            }
            this.render_code();
        }));
    }

    /// Highlights the active tab's text on the highlight worker: a large
    /// file first up to the lines drawn, then whole.
    fn highlight_now(self: &Rc<Self>) {
        // The embedded code editor colors its text itself.
        if self.embedded() {
            return;
        }
        let (path, text, generation, cancel, first_pass) = {
            let mut state = self.state.borrow_mut();
            let Some(active) = state.active else { return };
            if state.tabs[active].load != EditorLoad::Ready {
                return;
            }
            if let Some(previous) = state.highlight_cancel.take() {
                previous.cancel();
            }
            let cancel = CancellationToken::new();
            state.highlight_cancel = Some(cancel.clone());
            state.highlight_generation += 1;
            let drawn_end = state.drawn.0 + state.drawn.1.max(state.visible.1);
            let tab = &state.tabs[active];
            let first_pass = (state.line_count > drawn_end + TWO_PASS_LINES)
                .then(|| EditWindow::of(&tab.text, 0, drawn_end).end);
            (
                tab.path.clone(),
                std::sync::Arc::<str>::from(tab.text.as_str()),
                state.highlight_generation,
                cancel,
                first_pass,
            )
        };
        if let Some(prefix_end) = first_pass {
            let highlighter = std::sync::Arc::clone(&self.services.highlighter);
            let (job_path, job_text, job_cancel) =
                (path.clone(), std::sync::Arc::clone(&text), cancel.clone());
            let result = self.highlight_worker.run(move || {
                let lines =
                    highlighter.highlight(&job_path, &job_text[..prefix_end], &job_cancel)?;
                Some(HighlightCache::partial(&job_text, lines))
            });
            self.apply_highlight(result, path.clone(), generation, false);
        }
        let highlighter = std::sync::Arc::clone(&self.services.highlighter);
        let job_path = path.clone();
        let result = self.highlight_worker.run(move || {
            let lines = highlighter.highlight(&job_path, &text, &cancel)?;
            Some(HighlightCache::new(&text, lines))
        });
        self.apply_highlight(result, path, generation, true);
    }

    /// Shows a highlighting result when it is still current. A partial one
    /// never replaces a complete one for the same text.
    fn apply_highlight(
        self: &Rc<Self>,
        result: impl std::future::Future<Output = Option<Option<HighlightCache>>> + 'static,
        path: String,
        generation: u64,
        complete: bool,
    ) {
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(Some(cache)) = result.await else {
                return;
            };
            {
                let mut state = this.state.borrow_mut();
                if state.highlight_generation != generation {
                    return;
                }
                if complete {
                    state.highlight_cancel = None;
                }
                let Some(tab) = state.tabs.iter_mut().find(|tab| tab.path == path) else {
                    return;
                };
                if !complete
                    && tab
                        .highlight
                        .matches(&tab.text.split('\n').collect::<Vec<_>>())
                {
                    return;
                }
                tab.highlight = cache;
            }
            this.render_code();
        }));
    }

    fn render(&self) {
        let view = self.view();
        if let Some(window) = self.window.upgrade() {
            apply_file_editor(&window, &view);
        }
    }

    fn view(&self) -> FileEditorViewModel {
        let state = self.state.borrow();
        let paths: Vec<&str> = state.tabs.iter().map(|tab| tab.path.as_str()).collect();
        let titles = tab_titles(&paths);
        let tabs = state
            .tabs
            .iter()
            .zip(titles)
            .map(|(tab, title)| EditorTabView {
                title,
                path: tab.path.clone(),
                dirty: tab.dirty(),
            })
            .collect();
        let active = state.active.and_then(|active| state.tabs.get(active));
        let prompt_file = match state.prompt {
            EditorPrompt::DiscardTab(index) => state.tabs.get(index),
            EditorPrompt::ChangedOnDisk | EditorPrompt::DiscardEdits => active,
            _ => None,
        }
        .map(|tab| file_name(&tab.path).to_owned())
        .unwrap_or_default();
        FileEditorViewModel {
            open: state.open,
            tabs,
            active: state.active,
            load: active.map_or(EditorLoad::Loading, |tab| tab.load),
            language: active
                .and_then(|tab| language_for_path(&tab.path))
                .unwrap_or_default()
                .to_owned(),
            line_ending: active
                .map(|tab| match tab.document.line_ending {
                    LineEnding::Lf => "LF",
                    LineEnding::CrLf => "CRLF",
                })
                .unwrap_or_default()
                .to_owned(),
            saving: state.saving,
            save_failed: active.is_some_and(|tab| tab.save_failed),
            prompt: state.prompt,
            prompt_file,
        }
    }

    /// Redraws the colored lines around the ones in view, or the change
    /// markers where the embedded code editor draws the text.
    fn render_code(&self) {
        if self.embedded() {
            let marks = {
                let state = self.state.borrow();
                state
                    .active
                    .and_then(|active| state.tabs.get(active))
                    .filter(|tab| tab.load == EditorLoad::Ready)
                    .map(|tab| CodeSurfaceCommand::MarkChanges {
                        key: tab.key(),
                        lines: line_count(&tab.text),
                        changes: tab.changes.clone(),
                    })
            };
            if let Some(marks) = marks {
                self.send_code(marks);
            }
            return;
        }
        let view = {
            let mut state = self.state.borrow_mut();
            let Some(active) = state.active else { return };
            let (first, count) = state.visible;
            let drawn_first = first.saturating_sub(LINE_MARGIN);
            let drawn_count = count + 2 * LINE_MARGIN;
            state.drawn = (drawn_first, drawn_count);
            let tab = &state.tabs[active];
            if tab.load != EditorLoad::Ready {
                return;
            }
            let mut view = present_code(&tab.text, &tab.highlight, drawn_first, drawn_count);
            mark_changes(&mut view, &tab.changes);
            (view, drawn_count)
        };
        let (view, capacity) = view;
        if let Some(window) = self.window.upgrade() {
            apply_code_view(&window, &view, capacity, &mut self.shown_lines.borrow_mut());
        }
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The window to hold for the view at `visible` (first line, count) in
/// place of `current`, and the selection in it.
///
/// The text input scrolls its view to the cursor whenever the cursor is
/// set, so the cursor must end up in view, or moving the window would
/// undo the scrolling that moved it. The text input's selection
/// `anchor..cursor` (offsets in `current`) is kept when the cursor is in
/// view (the anchor only where the new window holds it); otherwise the
/// cursor moves to the first whole line in view.
fn move_window(
    text: &str,
    current: EditWindow,
    visible: (usize, usize),
    (anchor, cursor): (usize, usize),
) -> (EditWindow, (usize, usize)) {
    let (first, count) = visible;
    let lines = line_count(text);
    let anchor = current.to_text(anchor);
    let cursor = current.to_text(cursor);
    let (start, end) = window_lines(first, count, lines);
    let moved = EditWindow::of(text, start, end);
    let in_view = whole_lines_in_view(first, count, lines);
    let selection = match moved.to_window(cursor) {
        Some(kept) if in_view.contains(&line_of(text, cursor)) => {
            (moved.to_window(anchor).unwrap_or(kept), kept)
        }
        _ => {
            let parked = moved
                .to_window(EditWindow::of(text, in_view.start, in_view.start + 1).start)
                .unwrap_or_default();
            (parked, parked)
        }
    };
    (moved, selection)
}

/// The lines shown whole for the view at lines `first..first + count`
/// (the editor counts the line cut off at the top and two lines extra
/// below; see `code_editor.slint`).
fn whole_lines_in_view(first: usize, count: usize, lines: usize) -> std::ops::Range<usize> {
    let start = if first == 0 { 0 } else { first + 1 };
    let start = start.min(lines.saturating_sub(1));
    let end = (first + count)
        .saturating_sub(3)
        .clamp(start + 1, lines.max(start + 1));
    start..end
}

/// What a failed read shows.
fn load_problem(error: &FileEditError) -> EditorLoad {
    match error {
        FileEditError::Missing => EditorLoad::Missing,
        FileEditError::NotText(TextDocumentError::TooLarge(_)) => EditorLoad::TooLarge,
        FileEditError::NotText(TextDocumentError::Binary) => EditorLoad::Binary,
        FileEditError::NotText(TextDocumentError::NotUtf8) => EditorLoad::NotText,
        FileEditError::ChangedOnDisk | FileEditError::File(_) => EditorLoad::Failed,
    }
}

/// Connects the editor dialog's intents to `editor`, and closes it when
/// `repository` opens another repository.
pub(crate) fn wire_file_editor(
    window: &MainWindow,
    editor: &Rc<FileEditorController>,
    repository: &Rc<RepositoryController>,
) {
    let opened = Rc::downgrade(editor);
    repository.add_opened_listener(Box::new(move || {
        if let Some(editor) = opened.upgrade() {
            editor.repository_opened();
        }
    }));
    let bridge = window.global::<FileEditorBridge>();
    let index = |value: i32| usize::try_from(value).ok();
    let controller = Rc::clone(editor);
    bridge.on_open_path(move |path| controller.open(&path));
    let controller = Rc::clone(editor);
    bridge.on_edited(move || controller.edited());
    let controller = Rc::clone(editor);
    bridge.on_visible_lines(move |first, count, anchor, cursor| {
        if let (Some(first), Some(count)) = (index(first), index(count)) {
            controller.visible_lines(
                first,
                count,
                index(anchor).unwrap_or_default(),
                index(cursor).unwrap_or_default(),
            );
        }
    });
    let controller = Rc::clone(editor);
    bridge.on_tab_selected(move |tab| {
        if let Some(tab) = index(tab) {
            controller.tab_selected(tab);
        }
    });
    let controller = Rc::clone(editor);
    bridge.on_tab_closed(move |tab| {
        if let Some(tab) = index(tab) {
            controller.tab_closed(tab);
        }
    });
    let controller = Rc::clone(editor);
    bridge.on_save(move || controller.save());
    let controller = Rc::clone(editor);
    bridge.on_discard_requested(move || controller.discard_requested());
    let controller = Rc::clone(editor);
    bridge.on_close_requested(move || controller.close_requested());
    let controller = Rc::clone(editor);
    bridge.on_indent(move |anchor, focus| {
        if let (Some(anchor), Some(focus)) = (index(anchor), index(focus)) {
            controller.indent(anchor, focus);
        }
    });
    let controller = Rc::clone(editor);
    bridge.on_cycle_tab(move |forward| controller.cycle_tab(forward));
    let controller = Rc::clone(editor);
    bridge.on_prompt_confirmed(move || controller.prompt_confirmed());
    let controller = Rc::clone(editor);
    bridge.on_prompt_reload(move || controller.prompt_reload());
    let controller = Rc::clone(editor);
    bridge.on_prompt_cancelled(move || controller.prompt_cancelled());
    let controller = Rc::clone(editor);
    bridge.on_retry(move || controller.retry());
}

#[cfg(test)]
mod tests;
