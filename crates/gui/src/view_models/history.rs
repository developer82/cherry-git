//! View model for the commit history table and its graph column.

/// Kind of reference shown as a badge next to a commit message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    /// The checked-out branch.
    Head,
    /// A local branch.
    Branch,
    /// A remote-tracking branch.
    Remote,
    /// A tag.
    Tag,
}

/// A reference badge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefBadge {
    /// Reference name, e.g. `main` or `v2.4.0`.
    pub name: String,
    /// What kind of reference it is.
    pub kind: RefKind,
    /// Lane color index (used by branch badges).
    pub lane: usize,
}

/// Branch or tag a commit belongs to, shown in the Branch / Tag column on
/// the top row of each run of rows with the same owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchLabel {
    /// First reference of the owning commit, in the owner's lane color.
    pub badge: RefBadge,
    /// How many more references the owning commit has (the "+N" chip).
    pub extra: usize,
    /// Every reference of the owning commit, comma separated (tooltip).
    pub names: String,
}

/// How a commit's node is drawn in the graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphNodeStyle {
    /// Solid dot (ordinary commit).
    Filled,
    /// Ring (merge commit or uncommitted changes).
    Hollow,
}

/// One line drawn in a row's graph cell, as SVG-style path commands in
/// pixel coordinates of the cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphStroke {
    /// Path commands, e.g. `M12 0 L12 16`.
    pub commands: String,
    /// Lane color index.
    pub lane: usize,
}

/// A lane line within one half of a graph row, from lane `from_lane` at the
/// half's upper edge to lane `to_lane` at its lower edge (the node's height
/// for the upper half, the row's bottom for the lower half).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaneEdge {
    /// Lane at the upper edge of the half.
    pub from_lane: usize,
    /// Lane at the lower edge of the half.
    pub to_lane: usize,
}

/// Drawing of a row's graph cell.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphCell {
    /// Lines through the row.
    pub strokes: Vec<GraphStroke>,
    /// Horizontal center of the node, in pixels from the cell's left edge.
    pub node_x: f32,
    /// Lane color index of the node.
    pub node_lane: usize,
    /// Node shape.
    pub node_style: GraphNodeStyle,
    /// Lane lines in the upper half of the row (what the idle train drives
    /// along).
    pub top_edges: Vec<LaneEdge>,
    /// Lane lines in the lower half of the row.
    pub bottom_edges: Vec<LaneEdge>,
}

/// What a history row represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitRowKind {
    /// A commit.
    Commit,
    /// The uncommitted changes in the working tree, with the number of
    /// changed files.
    WorkingTree {
        /// Number of changed files.
        changed_files: u32,
    },
}

/// A piece of a commit subject: plain text, or a description link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessagePart {
    /// The text as written.
    pub text: String,
    /// Where the text links; `None` for plain text.
    pub url: Option<String>,
}

/// One row of the history table.
#[derive(Debug, Clone, PartialEq)]
pub struct CommitRow {
    /// Commit or working tree.
    pub kind: CommitRowKind,
    /// Abbreviated commit id; empty for the working tree.
    pub sha: String,
    /// Commit subject; empty for the working tree.
    pub message: String,
    /// The subject cut into plain text and description links; empty when
    /// it has no links (the plain `message` is shown).
    pub message_parts: Vec<MessagePart>,
    /// Reference badges.
    pub refs: Vec<RefBadge>,
    /// Owning branch or tag for the Branch / Tag column; `None` when the
    /// row has no owner or continues the run of the row above.
    pub branch_label: Option<BranchLabel>,
    /// Author name.
    pub author: String,
    /// Author email address, normalized for photo lookups; empty when
    /// unusable (and for the working tree).
    pub author_email: String,
    /// Author initials for the avatar.
    pub initials: String,
    /// Avatar color index.
    pub avatar: usize,
    /// Relative or short date.
    pub date: String,
    /// Graph drawing.
    pub graph: GraphCell,
    /// Whether the row is selected.
    pub selected: bool,
    /// Marked to add to the agent chat together.
    pub marked: bool,
    /// A commit on the checked-out branch that Push would send.
    pub unpushed: bool,
    /// Ahead/behind counts of the local branch pointing at the commit,
    /// shown as a box at the start of the description; `None` when no
    /// local branch there differs from its upstream.
    pub upstream_status: Option<cherry_git_domain::AheadBehind>,
}

/// Which commits the history table lists (presentation state).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HistoryFilter {
    /// Every loaded commit, after the uncommitted changes.
    #[default]
    All,
    /// Only the commits Push would send (no uncommitted-changes row).
    Unpushed,
    /// The uncommitted changes and the commits reachable from `HEAD` (the
    /// checked-out branch's history, including what merges brought in).
    CurrentBranch,
}

/// What the history table should display.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HistoryViewModel {
    /// Rows, newest first.
    pub rows: Vec<CommitRow>,
    /// Which commits the rows are.
    pub filter: HistoryFilter,
    /// Number of commits Push would send (may exceed the loaded rows).
    pub unpushed_count: u32,
    /// Whether something is checked out (the current-branch filter has
    /// commits to list).
    pub has_head_commit: bool,
    /// The checked-out branch (or short commit id when detached), named by
    /// the commit rows' Reset menu item.
    pub current_branch: String,
    /// Whether a merge, rebase, cherry-pick, revert, or stash apply is
    /// unfinished (commit actions that start one are unavailable).
    pub operation_in_progress: bool,
    /// Whether the unfinished operation is a cherry-pick (enables Continue
    /// and Abort cherry-pick in the commit rows' menu).
    pub cherry_pick_in_progress: bool,
    /// Whether the main remote's site has commit pages to link to (enables
    /// "Copy link to this commit" in the commit rows' menu).
    pub has_commit_links: bool,
}
