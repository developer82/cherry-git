//! Port for the embedded code editor: one surface in the main window that
//! shows a file, a diff, a blame, or a conflict, moved to wherever code is
//! on screen.
//!
//! The surface is optional. Where the OS has no usable web view the app
//! shows its own code views instead, so callers must work without one.

use std::rc::Rc;

use cherry_git_domain::{HunkAction, HunkChoice, LineChanges, MediaFile, TextEdit};

/// Where the surface is, in logical pixels from the window's top left.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SurfaceBounds {
    /// Distance from the window's left edge.
    pub x: f32,
    /// Distance from the window's top edge.
    pub y: f32,
    /// Width of the surface.
    pub width: f32,
    /// Height of the surface.
    pub height: f32,
}

impl SurfaceBounds {
    /// Whether there is nothing to draw in.
    #[must_use]
    pub fn is_empty(self) -> bool {
        self.width < 1.0 || self.height < 1.0
    }
}

/// A file shown on its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeDocument {
    /// Identifies the document: showing the same key again keeps its undo
    /// history, selection, and scroll position.
    pub key: String,
    /// Raised each time the app itself replaces the text. The surface keeps
    /// its own text while the revision stays the same, so showing a
    /// document again cannot undo typing the app has not heard of yet.
    pub revision: u64,
    /// Repository path; decides the language.
    pub path: String,
    /// The text, with `\n` line breaks.
    pub text: String,
    /// The user cannot change it.
    pub read_only: bool,
}

/// A hunk the user can stage, unstage, or discard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceHunk {
    /// Position among the diff's hunks, reported back when a button is
    /// used.
    pub index: usize,
    /// First line of the hunk in the new version (1-based; 0 when the new
    /// version is empty).
    pub line: usize,
}

/// Two versions of a file compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeDiff {
    /// Identifies the comparison (see [`CodeDocument::key`]).
    pub key: String,
    /// Raised each time the diff is read again; hunk buttons report it, so
    /// a click on an outdated diff can be told apart.
    pub revision: u64,
    /// Repository path; decides the language.
    pub path: String,
    /// The old text, with `\n` line breaks.
    pub original: String,
    /// The new text, with `\n` line breaks.
    pub modified: String,
    /// Old and new versions next to each other, rather than in one column.
    pub side_by_side: bool,
    /// Show the whole file rather than only the changes.
    pub full_file: bool,
    /// Hunks with buttons.
    pub hunks: Vec<SurfaceHunk>,
    /// What the hunk buttons do; empty for a read-only diff.
    pub actions: Vec<HunkAction>,
    /// Column of the line length guide, if any.
    pub guide_column: Option<usize>,
    /// New-version lines (1-based) whose trailing whitespace is marked.
    pub trailing_whitespace: Vec<usize>,
}

/// The gutter text of one blamed line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceBlameLine {
    /// Commit, author, and date; empty on lines that continue a run.
    pub label: String,
    /// Row of the commit in the history list, if it is listed.
    pub row: Option<usize>,
    /// Shade by age, from 0 (oldest) to 4 (newest).
    pub age: u8,
    /// The line is not committed yet.
    pub uncommitted: bool,
}

/// One conflict with both of its sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceConflict {
    /// The current side's text.
    pub ours: String,
    /// The incoming side's text.
    pub theirs: String,
    /// The choice made so far.
    pub choice: HunkChoice,
}

/// A conflicted file being resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeConflicts {
    /// The merged result, editable unless read-only.
    pub result: CodeDocument,
    /// The conflicts, in file order.
    pub conflicts: Vec<SurfaceConflict>,
    /// Name of the current side.
    pub ours_label: String,
    /// Name of the incoming side.
    pub theirs_label: String,
    /// Choices cannot be changed now.
    pub locked: bool,
    /// The result was edited by hand, so it no longer follows the choices.
    pub edited: bool,
}

/// Which version of a file a preview is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaRole {
    /// The only one there is to see.
    Only,
    /// Before the change.
    Before,
    /// After the change.
    After,
    /// The current side of a conflict, by name.
    Current(String),
    /// The incoming side of a conflict, by name.
    Incoming(String),
}

/// One version of a file in a preview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaSide {
    /// Which version it is.
    pub role: MediaRole,
    /// The image or video; `None` when this version cannot be previewed.
    pub file: Option<MediaFile>,
}

/// Versions of an image or video, next to each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeMedia {
    /// Identifies the preview (see [`CodeDocument::key`]).
    pub key: String,
    /// Repository path; names the file to screen readers.
    pub path: String,
    /// The versions, in reading order.
    pub sides: Vec<MediaSide>,
}

/// What the surface shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeContent {
    /// One file.
    Document(CodeDocument),
    /// Two versions of a file.
    Diff(CodeDiff),
    /// A file with who last changed each line.
    Blame(CodeDocument, Vec<SurfaceBlameLine>),
    /// A conflicted file.
    Conflicts(CodeConflicts),
    /// Images or videos.
    Media(CodeMedia),
}

/// Colors and font, taken from the app's theme.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SurfaceTheme {
    /// Dark colors.
    pub dark: bool,
    /// Color tokens by name, as `#rrggbbaa`.
    pub colors: Vec<(String, String)>,
    /// Font family for code.
    pub font_family: String,
    /// Font size in logical pixels.
    pub font_size: f32,
}

/// Editing commands the app's own buttons trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditCommand {
    /// Undo the last change.
    Undo,
    /// Redo the change undone last.
    Redo,
    /// Cut the selection.
    Cut,
    /// Copy the selection.
    Copy,
    /// Paste the clipboard's text.
    Paste,
}

/// What the app asks of the surface.
#[derive(Debug, Clone, PartialEq)]
pub enum CodeSurfaceCommand {
    /// Show `content`.
    Show(Box<CodeContent>),
    /// Forget the document or preview with this key (its tab closed).
    Forget(String),
    /// Mark the lines of document `key` that differ from the last commit.
    MarkChanges {
        /// The document's key.
        key: String,
        /// Lines in the document.
        lines: usize,
        /// The changed lines.
        changes: LineChanges,
    },
    /// Use these colors and fonts.
    Theme(SurfaceTheme),
    /// Texts of the surface's own controls, by name, in the app's language.
    Labels(Vec<(String, String)>),
    /// Run an editing command.
    Edit(EditCommand),
    /// Send the whole text of document `key` (see
    /// [`CodeSurfaceEvent::Text`]).
    SendText(String),
}

/// App-wide shortcuts pressed while the surface has the keyboard focus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceShortcut {
    /// Save the file.
    Save,
    /// Close the tab.
    CloseTab,
    /// Show the next tab.
    NextTab,
    /// Show the previous tab.
    PreviousTab,
    /// Escape, when the surface has no use for it.
    Escape,
    /// Open the agent chat.
    Agent,
    /// Show or hide the terminal.
    Terminal,
    /// Start the idle train.
    Train,
    /// Open the repository settings.
    RepositorySettings,
}

/// What the surface reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeSurfaceEvent {
    /// It is loaded and can show content.
    Ready,
    /// It cannot be used; the app's own views must be shown.
    Failed(String),
    /// The user changed document `key`.
    Edited {
        /// The document's key.
        key: String,
        /// The revision the changes were made to; changes to an older one
        /// must be ignored.
        revision: u64,
        /// The changes, each relative to the text before all of them.
        edits: Vec<TextEdit>,
        /// Length of the text afterwards, in UTF-16 units.
        length: usize,
    },
    /// The whole text of document `key`, after
    /// [`CodeSurfaceCommand::SendText`].
    Text {
        /// The document's key.
        key: String,
        /// The document's revision.
        revision: u64,
        /// Its text.
        text: String,
    },
    /// Whether text is selected changed.
    Selection(bool),
    /// An app-wide shortcut was pressed.
    Shortcut(SurfaceShortcut),
    /// A hunk button was used.
    Hunk {
        /// The [`CodeDiff::revision`] whose button was used.
        revision: u64,
        /// The hunk's [`SurfaceHunk::index`].
        index: usize,
        /// What to do with it.
        action: HunkAction,
    },
    /// The gutter of a blamed line was clicked.
    BlameRow(usize),
    /// A conflict was resolved one way.
    Conflict {
        /// Which conflict.
        index: usize,
        /// The choice.
        choice: HunkChoice,
    },
    /// The edits to a conflict's result should be dropped.
    ResetConflicts,
}

/// A picture of the surface: RGBA, eight bits per channel, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SurfaceImage {
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

/// Receives what the surface reports, on the UI thread.
pub type CodeSurfaceListener = Rc<dyn Fn(CodeSurfaceEvent)>;

/// Receives the picture asked for, or `None` when it could not be taken.
pub type CaptureListener = Box<dyn FnOnce(Option<SurfaceImage>)>;

/// The embedded code editor. Belongs to the UI thread.
///
/// It draws above everything the app draws, so it must be hidden while
/// anything of the app overlaps it.
pub trait CodeSurface {
    /// Reports events to `listener` from now on.
    fn listen(&self, listener: CodeSurfaceListener);

    /// Carries out `command`. Commands sent before
    /// [`CodeSurfaceEvent::Ready`] are kept and run then.
    fn send(&self, command: CodeSurfaceCommand);

    /// Moves and resizes the surface.
    fn set_bounds(&self, bounds: SurfaceBounds);

    /// Shows or hides the surface.
    fn set_visible(&self, visible: bool);

    /// Gives the surface the keyboard focus, or returns it to the window.
    fn set_focused(&self, focused: bool);

    /// Takes a picture of the surface.
    fn capture(&self, done: CaptureListener);
}
