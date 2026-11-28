//! View model for the Readme screen.

/// Where the Readme screen is in reading the README.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReadmeLoad {
    /// Nothing read (no repository, or not shown yet).
    #[default]
    Idle,
    /// Being read.
    Loading,
    /// Read; the blocks are shown.
    Ready,
    /// The repository has no README (any more).
    Missing,
    /// The README could not be read.
    Failed,
}

/// What a README block is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadmeBlockKind {
    /// A heading.
    Heading,
    /// A paragraph.
    Paragraph,
    /// A list item.
    ListItem,
    /// A block quote paragraph.
    Quote,
    /// A code block.
    Code,
    /// A thematic break.
    Rule,
    /// A table.
    Table,
}

/// One row of a README table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadmeTableRowView {
    /// Inline Markdown of each cell.
    pub cells: Vec<String>,
    /// The cells' text without markup, for screen readers.
    pub plain: String,
    /// Whether this is the header row.
    pub header: bool,
}

/// One block of the README.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadmeBlockView {
    /// What the block is.
    pub kind: ReadmeBlockKind,
    /// Heading level, 1 to 6 (0 for other blocks).
    pub level: u8,
    /// List nesting depth.
    pub depth: usize,
    /// List bullet, number, or task box.
    pub marker: String,
    /// Inline Markdown (escaped; only the markup made by the presenter).
    pub markdown: String,
    /// The text without markup, or the code.
    pub plain: String,
    /// Table rows, the header first.
    pub rows: Vec<ReadmeTableRowView>,
}

/// The Readme screen.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReadmeViewModel {
    /// Reading state.
    pub load: ReadmeLoad,
    /// The README's file name.
    pub file_name: String,
    /// Only the beginning of a long README is shown.
    pub truncated: bool,
    /// The blocks.
    pub blocks: Vec<ReadmeBlockView>,
}
