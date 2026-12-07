//! View model for the sidebar's file tree.

use cherry_git_domain::{EntryNameProblem, FileTreeChange};

/// Where the sidebar's file tree is in listing the files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileTreeLoad {
    /// Nothing listed (no repository, or not shown yet).
    #[default]
    Idle,
    /// Being listed (rows already shown stay).
    Loading,
    /// Listed; the rows are shown.
    Ready,
    /// The repository has no files.
    Empty,
    /// The files could not be listed.
    Failed,
}

/// One folder or file row of the tree.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileTreeRow {
    /// Last path component.
    pub name: String,
    /// Repository path (`/` separators, no trailing `/`).
    pub path: String,
    /// Nesting level; 0 at the root.
    pub depth: usize,
    /// A folder (else a file).
    pub folder: bool,
    /// A folder showing its contents.
    pub expanded: bool,
    /// Inside a folder that is collapsing (closing up before removal).
    pub hidden: bool,
    /// The file's uncommitted change.
    pub change: Option<FileTreeChange>,
    /// Changed files anywhere inside a folder.
    pub changed_inside: usize,
    /// The selected row.
    pub selected: bool,
    /// Cut (waiting to be moved by Paste): shown dimmed.
    pub cut: bool,
    /// Being renamed: the row shows a text field.
    pub renaming: bool,
}

/// A command from a row's context menu (or its keyboard shortcut).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTreeAction {
    /// Opens a file in the editor, or opens or closes a folder.
    Open,
    /// Remembers the entry to move it with Paste.
    Cut,
    /// Remembers the entry to copy it with Paste.
    Copy,
    /// Copies or moves the remembered entries into the row's folder (a
    /// file's own folder).
    Paste,
    /// Puts the entry's absolute path on the clipboard.
    CopyPath,
    /// Puts the entry's repository-relative path on the clipboard.
    CopyRelativePath,
    /// Puts the entry's web address on the remote branch the checked-out
    /// branch tracks on the clipboard (asks for a branch without one).
    CopyRemoteUrl,
    /// Asks for a remote branch, then puts the entry's web address on it
    /// on the clipboard.
    CopyRemoteUrlFrom,
    /// Starts renaming the entry in place.
    Rename,
    /// Moves the entry to the system Trash (after asking).
    Delete,
    /// Shows the entry in the system file manager.
    Reveal,
    /// Discards the file's uncommitted changes (after asking).
    Discard,
    /// Pins the file in the agent chat.
    AddContext,
    /// Compares the file with its previous version (or the disk with its
    /// last commit).
    OpenChangesPrevious,
    /// Asks for one of the file's commits and compares it with the disk.
    OpenChangesRevision,
    /// Asks for a branch or tag and compares the file there with the disk.
    OpenChangesRef,
    /// Shows the file's (or folder's) history.
    FileHistory,
    /// Shows the file's history on a timeline.
    Timeline,
    /// Opens the entry's web page on the checked-out branch's upstream.
    OpenRemote,
    /// Asks for a remote branch or tag, then opens the entry's web page.
    OpenRemoteFrom,
    /// Opens the entry's web page at the checked-out commit.
    OpenRemoteCommit,
}

/// What the sidebar's file tree shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileExplorerViewModel {
    /// Whether the sidebar shows the tree.
    pub shown: bool,
    /// Listing state.
    pub load: FileTreeLoad,
    /// Visible rows, in order.
    pub rows: Vec<FileTreeRow>,
    /// Files in the repository.
    pub file_count: usize,
    /// Files with uncommitted changes.
    pub changed_count: usize,
    /// Index of the selected row in `rows`.
    pub selected_index: Option<usize>,
    /// Whether Cut or Copy remembered entries that Paste can paste.
    pub can_paste: bool,
    /// A row is being renamed.
    pub renaming: bool,
    /// Why the name typed in the row being renamed is refused.
    pub rename_problem: Option<EntryNameProblem>,
    /// The repository has remote-tracking branches (web links can be made).
    pub has_remote_branches: bool,
    /// The repository has a remote (commit links can be made).
    pub has_remote: bool,
    /// The repository has commits (history items are offered).
    pub has_commits: bool,
    /// The "Copy Remote File URL From…" dialog, when open.
    pub remote_url_dialog: Option<RemoteUrlDialog>,
}

/// The dialog picking the remote branch for a file's web address.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteUrlDialog {
    /// Repository path of the file or folder.
    pub path: String,
    /// Whether it is a folder.
    pub folder: bool,
    /// Remote-tracking branches to pick from (e.g. `origin/main`).
    pub branches: Vec<String>,
    /// Index of the branch picked first.
    pub selected: usize,
}
