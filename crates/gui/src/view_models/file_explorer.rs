//! View model for the sidebar's file tree.

use cherry_git_domain::FileTreeChange;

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
}
