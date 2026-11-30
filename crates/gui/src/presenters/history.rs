//! History presenter: lays out the commit graph and builds the table rows.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use cherry_git_domain::{
    AheadBehind, ChangeTarget, DomainError, GraphCommit, GraphEdge, InProgressOperation,
    RepositorySnapshot, UpstreamState, branch_owners, commit_web_url, layout_commit_graph,
    normalize_email, reachable_from,
};

use super::toolbar::{branch_label, commits_to_push};
use crate::view_models::{
    BranchLabel, CommitRow, CommitRowKind, GraphCell, GraphNodeStyle, GraphStroke, HistoryFilter,
    HistoryViewModel, LaneEdge, RefBadge, RefKind,
};

/// Height of a history row, in pixels (matches `Theme.commit-row-height`).
pub const ROW_HEIGHT: f32 = 32.0;
/// X position of lane 0's center within the graph cell, in pixels.
pub const FIRST_LANE_X: f32 = 12.0;
/// Horizontal distance between lanes, in pixels.
pub const LANE_SPACING: f32 = 14.0;
/// Length of each dash, and of each gap, of the working-tree lane.
pub const DASH_LENGTH: f32 = 3.0;
/// Number of avatar colors in the theme.
pub const AVATAR_COLORS: usize = 5;
/// Graph id of the working-tree row (cannot clash with a commit id).
const WORKING_TREE_ID: &str = "working-tree";

/// A commit (or the working tree) to show in the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryEntry<'a> {
    /// Unique id (commit id, or any unique marker for the working tree).
    pub id: &'a str,
    /// Id shown in the table (abbreviated SHA; empty for the working tree).
    pub short_id: &'a str,
    /// `Some(changed files)` when the entry is the working tree.
    pub working_tree_files: Option<u32>,
    /// Commit subject.
    pub message: &'a str,
    /// Author name.
    pub author: &'a str,
    /// Author email address as recorded (may be empty).
    pub author_email: &'a str,
    /// Relative or short date.
    pub date: &'a str,
    /// Parent ids, first parent first.
    pub parents: &'a [&'a str],
    /// References pointing at the commit.
    pub refs: &'a [(RefKind, &'a str)],
    /// Whether Push would send the commit.
    pub unpushed: bool,
    /// Ahead/behind counts of the local branch pointing at the commit
    /// against its upstream, when they are not both zero.
    pub upstream: Option<AheadBehind>,
}

/// History rows of `snapshot` and what each row describes: an
/// "Uncommitted changes" row first when the working tree has changes, then
/// the commits. Branch and tag badges are placed on the commits they point
/// at (checked-out branch first, then local branches, remotes, and tags).
/// Commits Push would send are marked unpushed. A commit a local branch
/// points at carries that branch's ahead/behind counts when it differs
/// from its upstream (the checked-out branch first, then the others in
/// order). [`HistoryFilter::Unpushed`]
/// lists only those; [`HistoryFilter::CurrentBranch`] lists the uncommitted
/// changes and the commits reachable from `HEAD`. A filtered graph is laid
/// out over the listed commits alone.
///
/// # Errors
///
/// Returns [`DomainError::DuplicateCommit`] if a commit appears twice.
pub fn present_repository_history(
    snapshot: &RepositorySnapshot,
    selected: Option<usize>,
    filter: HistoryFilter,
) -> Result<(HistoryViewModel, Vec<ChangeTarget>), DomainError> {
    let unpushed: HashSet<&str> = snapshot
        .unpushed_commit_ids
        .iter()
        .map(String::as_str)
        .collect();
    let on_branch: HashSet<&str> = match (filter, snapshot.head_commit.as_deref()) {
        (HistoryFilter::CurrentBranch, Some(head)) => reachable_from(
            snapshot
                .commits
                .iter()
                .map(|commit| (commit.id.as_str(), commit.parents.as_slice())),
            head,
        ),
        _ => HashSet::new(),
    };
    let listed = |id: &str, is_unpushed: bool| match filter {
        HistoryFilter::All => true,
        HistoryFilter::Unpushed => is_unpushed,
        HistoryFilter::CurrentBranch => on_branch.contains(id),
    };
    let head_branch = snapshot.head.branch_name();
    let is_head = |name: &str| Some(name) == head_branch;
    let badges = snapshot
        .local_branches
        .iter()
        .filter(|branch| is_head(&branch.name))
        .map(|branch| (branch.tip.as_str(), RefKind::Head, branch.name.as_str()))
        .chain(
            snapshot
                .local_branches
                .iter()
                .filter(|branch| !is_head(&branch.name))
                .map(|branch| (branch.tip.as_str(), RefKind::Branch, branch.name.as_str())),
        )
        .chain(
            snapshot
                .remote_branches
                .iter()
                .map(|branch| (branch.tip.as_str(), RefKind::Remote, branch.name.as_str())),
        )
        .chain(
            snapshot
                .tags
                .iter()
                .map(|tag| (tag.target.as_str(), RefKind::Tag, tag.name.as_str())),
        );
    let mut refs: HashMap<&str, Vec<(RefKind, &str)>> = HashMap::new();
    for (tip, kind, name) in badges {
        refs.entry(tip).or_default().push((kind, name));
    }
    let upstreams = upstream_by_tip(snapshot);

    let parents: Vec<Vec<&str>> = snapshot
        .commits
        .iter()
        .map(|commit| commit.parents.iter().map(String::as_str).collect())
        .collect();
    let head_parent: Vec<&str> = snapshot.head_commit.as_deref().into_iter().collect();
    let empty_refs = Vec::new();

    let mut entries = Vec::with_capacity(snapshot.commits.len() + 1);
    let mut targets = Vec::with_capacity(snapshot.commits.len() + 1);
    if !snapshot.working_tree.is_clean() && filter != HistoryFilter::Unpushed {
        entries.push(HistoryEntry {
            id: WORKING_TREE_ID,
            short_id: "",
            working_tree_files: Some(snapshot.working_tree.changed),
            message: "",
            author: "",
            author_email: "",
            date: "",
            parents: &head_parent,
            refs: &[],
            unpushed: false,
            upstream: None,
        });
        targets.push(ChangeTarget::WorkingTree);
    }
    for (commit, parents) in snapshot.commits.iter().zip(&parents) {
        let is_unpushed = unpushed.contains(commit.id.as_str());
        if !listed(&commit.id, is_unpushed) {
            continue;
        }
        entries.push(HistoryEntry {
            id: &commit.id,
            short_id: &commit.short_id,
            working_tree_files: None,
            message: &commit.subject,
            author: &commit.author,
            author_email: &commit.author_email,
            date: &commit.date,
            parents,
            refs: refs.get(commit.id.as_str()).unwrap_or(&empty_refs),
            unpushed: is_unpushed,
            upstream: upstreams.get(commit.id.as_str()).copied(),
        });
        targets.push(ChangeTarget::Commit(commit.id.clone()));
    }
    let mut history = present_history(&entries, selected)?;
    history.filter = filter;
    history.unpushed_count = commits_to_push(snapshot);
    history.has_head_commit = snapshot.head_commit.is_some();
    history.current_branch = branch_label(&snapshot.head);
    history.operation_in_progress = snapshot.operation.is_some();
    history.cherry_pick_in_progress = snapshot.operation == Some(InProgressOperation::CherryPick);
    history.has_commit_links = commit_link(snapshot, "0").is_some();
    Ok((history, targets))
}

/// Ahead/behind counts by the commit local branches point at: only
/// branches whose upstream exists and differs from them, the checked-out
/// branch winning over others on the same commit, then the first listed.
fn upstream_by_tip(snapshot: &RepositorySnapshot) -> HashMap<&str, AheadBehind> {
    let head = snapshot.head.branch_name();
    let is_head = |name: &str| Some(name) == head;
    let mut upstreams = HashMap::new();
    let ordered = snapshot
        .local_branches
        .iter()
        .filter(|branch| is_head(&branch.name))
        .chain(
            snapshot
                .local_branches
                .iter()
                .filter(|branch| !is_head(&branch.name)),
        );
    for branch in ordered {
        if let UpstreamState::Tracking(counts) = branch.upstream
            && counts.is_diverging()
        {
            upstreams.entry(branch.tip.as_str()).or_insert(counts);
        }
    }
    upstreams
}

/// The web page of commit `id` on the site of `snapshot`'s main remote, if
/// it has one.
#[must_use]
pub fn commit_link(snapshot: &RepositorySnapshot, id: &str) -> Option<String> {
    commit_web_url(snapshot.remote_url.as_deref()?, id)
}

/// Row selected when a repository opens: the uncommitted changes if any,
/// otherwise the checked-out commit, otherwise the first row. `None` when
/// there are no rows. With [`HistoryFilter::Unpushed`], the first row (the
/// newest commit to push, normally the checked-out one), if any. With
/// [`HistoryFilter::CurrentBranch`], the first row too: the uncommitted
/// changes, or else the checked-out commit (the newest on its branch).
#[must_use]
pub fn default_selection(snapshot: &RepositorySnapshot, filter: HistoryFilter) -> Option<usize> {
    if filter == HistoryFilter::Unpushed {
        let listed = snapshot
            .commits
            .iter()
            .any(|commit| snapshot.unpushed_commit_ids.contains(&commit.id));
        return listed.then_some(0);
    }
    if filter == HistoryFilter::CurrentBranch {
        let head = snapshot.head_commit.as_deref();
        let listed = !snapshot.working_tree.is_clean()
            || snapshot
                .commits
                .iter()
                .any(|commit| Some(commit.id.as_str()) == head);
        return listed.then_some(0);
    }
    if !snapshot.working_tree.is_clean() {
        return Some(0);
    }
    if snapshot.commits.is_empty() {
        return None;
    }
    let head = snapshot.head_commit.as_deref();
    Some(
        snapshot
            .commits
            .iter()
            .position(|commit| Some(commit.id.as_str()) == head)
            .unwrap_or(0),
    )
}

/// Marks only row `selected` as selected.
pub fn select_row(history: &mut HistoryViewModel, selected: Option<usize>) {
    for (index, row) in history.rows.iter_mut().enumerate() {
        row.selected = selected == Some(index);
    }
}

/// Builds history rows for `entries` (newest first), marking row
/// `selected` as selected.
///
/// # Errors
///
/// Returns [`DomainError::DuplicateCommit`] if an id appears twice.
pub fn present_history(
    entries: &[HistoryEntry<'_>],
    selected: Option<usize>,
) -> Result<HistoryViewModel, DomainError> {
    let graph_commits: Vec<GraphCommit> = entries
        .iter()
        .map(|entry| GraphCommit::new(entry.id, entry.parents))
        .collect();
    let layout = layout_commit_graph(&graph_commits)?;
    let owners = branch_owners(
        graph_commits
            .iter()
            .zip(entries)
            .map(|(commit, entry)| (commit, !entry.refs.is_empty())),
    );
    let columns: Vec<usize> = layout.iter().map(|graph| graph.column).collect();

    let rows = entries
        .iter()
        .zip(layout)
        .enumerate()
        .map(|(index, (entry, graph))| {
            let is_working_tree = entry.working_tree_files.is_some();
            let column = graph.column;
            let mid = ROW_HEIGHT / 2.0;

            let mut strokes: Vec<GraphStroke> = graph
                .top
                .iter()
                .map(|edge| stroke(edge, 0.0, mid, false))
                .collect();
            strokes.extend(graph.bottom.iter().map(|edge| {
                let own_lane = edge.from_lane == column && edge.to_lane == column;
                stroke(edge, mid, ROW_HEIGHT, is_working_tree && own_lane)
            }));

            CommitRow {
                kind: entry
                    .working_tree_files
                    .map_or(CommitRowKind::Commit, |changed_files| {
                        CommitRowKind::WorkingTree { changed_files }
                    }),
                sha: entry.short_id.to_owned(),
                message: entry.message.to_owned(),
                message_parts: Vec::new(),
                refs: entry
                    .refs
                    .iter()
                    .map(|&(kind, name)| RefBadge {
                        name: name.to_owned(),
                        kind,
                        lane: column,
                    })
                    .collect(),
                branch_label: owner_label(entries, &owners, &columns, index),
                author: entry.author.to_owned(),
                author_email: normalize_email(entry.author_email).unwrap_or_default(),
                initials: initials(entry.author),
                avatar: avatar_index(entry.author),
                date: entry.date.to_owned(),
                graph: GraphCell {
                    strokes,
                    node_x: lane_x(column),
                    node_lane: column,
                    node_style: if is_working_tree || graph.is_merge {
                        GraphNodeStyle::Hollow
                    } else {
                        GraphNodeStyle::Filled
                    },
                    top_edges: lane_edges(&graph.top),
                    bottom_edges: lane_edges(&graph.bottom),
                },
                selected: selected == Some(index),
                marked: false,
                unpushed: entry.unpushed,
                upstream_status: entry.upstream,
            }
        })
        .collect();

    Ok(HistoryViewModel {
        rows,
        ..HistoryViewModel::default()
    })
}

/// Branch / Tag label of row `index`: its owner's first reference, shown
/// only on the top row of a run of rows with the same owner.
fn owner_label(
    entries: &[HistoryEntry<'_>],
    owners: &[Option<usize>],
    columns: &[usize],
    index: usize,
) -> Option<BranchLabel> {
    let owner = owners.get(index).copied().flatten()?;
    if index > 0 && owners.get(index - 1).copied().flatten() == Some(owner) {
        return None;
    }
    let refs = entries.get(owner)?.refs;
    let &(kind, name) = refs.first()?;
    Some(BranchLabel {
        badge: RefBadge {
            name: name.to_owned(),
            kind,
            lane: columns.get(owner).copied().unwrap_or_default(),
        },
        extra: refs.len() - 1,
        names: refs
            .iter()
            .map(|&(_, name)| name)
            .collect::<Vec<_>>()
            .join(", "),
    })
}

/// The lanes `edges` join, without their colors.
fn lane_edges(edges: &[GraphEdge]) -> Vec<LaneEdge> {
    edges
        .iter()
        .map(|edge| LaneEdge {
            from_lane: edge.from_lane,
            to_lane: edge.to_lane,
        })
        .collect()
}

/// Center of `lane` within the graph cell.
#[must_use]
pub fn lane_x(lane: usize) -> f32 {
    // Lane counts are tiny, so the conversion is exact.
    FIRST_LANE_X + lane as f32 * LANE_SPACING
}

fn stroke(edge: &GraphEdge, y1: f32, y2: f32, dashed: bool) -> GraphStroke {
    let x1 = lane_x(edge.from_lane);
    let x2 = lane_x(edge.to_lane);
    let commands = if dashed && edge.from_lane == edge.to_lane {
        dashed_vertical(x1, y1, y2)
    } else {
        segment(x1, x2, y1, y2)
    };
    GraphStroke {
        commands,
        lane: edge.lane,
    }
}

/// Path commands for a line from `(x1, y1)` to `(x2, y2)`: straight when
/// vertical, otherwise an S-curve with vertical tangents at both ends.
#[must_use]
pub fn segment(x1: f32, x2: f32, y1: f32, y2: f32) -> String {
    if (x1 - x2).abs() < f32::EPSILON {
        format!("M{x1} {y1} L{x2} {y2}")
    } else {
        let mid = f32::midpoint(y1, y2);
        format!("M{x1} {y1} C{x1} {mid} {x2} {mid} {x2} {y2}")
    }
}

/// Path commands for a dashed vertical line at `x` from `y1` down to `y2`,
/// as separate subpaths (Slint paths have no dash pattern).
#[must_use]
pub fn dashed_vertical(x: f32, y1: f32, y2: f32) -> String {
    let mut commands = String::new();
    let mut y = y1;
    while y < y2 {
        let end = (y + DASH_LENGTH).min(y2);
        if !commands.is_empty() {
            commands.push(' ');
        }
        // Writing to a String cannot fail.
        let _ = write!(commands, "M{x} {y} L{x} {end}");
        y += 2.0 * DASH_LENGTH;
    }
    commands
}

/// Up to two initials from the words of `name` (e.g. "Maya Chen" → "MC").
#[must_use]
pub fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect()
}

/// Avatar color for `author`: a stable color derived from the name.
#[must_use]
pub fn avatar_index(author: &str) -> usize {
    author
        .bytes()
        .fold(0usize, |sum, byte| sum.wrapping_add(usize::from(byte)))
        % AVATAR_COLORS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenters::fixtures::{FIXTURE_HISTORY, FIXTURE_SELECTED_ROW, fixture_snapshot};

    fn fixture_history() -> HistoryViewModel {
        present_history(&FIXTURE_HISTORY, Some(FIXTURE_SELECTED_ROW)).unwrap()
    }

    #[test]
    fn vertical_segment_is_a_straight_line() {
        assert_eq!(segment(12.0, 12.0, 0.0, 16.0), "M12 0 L12 16");
    }

    #[test]
    fn diagonal_segment_is_a_curve_with_vertical_tangents() {
        assert_eq!(segment(12.0, 40.0, 16.0, 32.0), "M12 16 C12 24 40 24 40 32");
    }

    #[test]
    fn dashed_line_alternates_dashes_and_gaps() {
        assert_eq!(
            dashed_vertical(12.0, 16.0, 32.0),
            "M12 16 L12 19 M12 22 L12 25 M12 28 L12 31"
        );
    }

    #[test]
    fn dashed_line_clips_last_dash() {
        assert_eq!(dashed_vertical(5.0, 0.0, 8.0), "M5 0 L5 3 M5 6 L5 8");
    }

    #[test]
    fn empty_dashed_line_has_no_commands() {
        assert_eq!(dashed_vertical(5.0, 8.0, 8.0), "");
    }

    #[test]
    fn lanes_are_evenly_spaced() {
        assert!((lane_x(0) - 12.0).abs() < f32::EPSILON);
        assert!((lane_x(2) - 40.0).abs() < f32::EPSILON);
    }

    #[test]
    fn initials_take_first_letters_of_first_two_words() {
        assert_eq!(initials("Maya Chen"), "MC");
        assert_eq!(initials("You"), "Y");
        assert_eq!(initials("Anne Marie Smith"), "AM");
        assert_eq!(initials(""), "");
    }

    #[test]
    fn unknown_authors_get_stable_avatar_color() {
        let index = avatar_index("Someone Else");
        assert!(index < AVATAR_COLORS);
        assert_eq!(avatar_index("Someone Else"), index);
    }

    #[test]
    fn history_has_one_row_per_entry_and_selects_merge() {
        let history = fixture_history();
        assert_eq!(history.rows.len(), FIXTURE_HISTORY.len());
        let selected: Vec<_> = history.rows.iter().filter(|row| row.selected).collect();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].sha, "5d02e7a");
        assert_eq!(selected[0].graph.node_style, GraphNodeStyle::Hollow);
    }

    #[test]
    fn working_tree_row_has_no_sha_and_a_dashed_lane() {
        let history = fixture_history();
        let row = &history.rows[0];
        assert_eq!(row.kind, CommitRowKind::WorkingTree { changed_files: 3 });
        assert_eq!(row.sha, "");
        assert_eq!(row.graph.node_style, GraphNodeStyle::Hollow);
        assert_eq!(row.graph.strokes.len(), 1);
        assert_eq!(
            row.graph.strokes[0].commands,
            dashed_vertical(12.0, 16.0, 32.0)
        );
    }

    #[test]
    fn ordinary_commit_has_filled_node_and_solid_lines() {
        let history = fixture_history();
        let row = &history.rows[1];
        assert_eq!(row.kind, CommitRowKind::Commit);
        assert_eq!(row.graph.node_style, GraphNodeStyle::Filled);
        assert_eq!(row.graph.node_lane, 1);
        assert!((row.graph.node_x - 26.0).abs() < f32::EPSILON);
        assert_eq!(
            row.graph
                .strokes
                .iter()
                .map(|stroke| stroke.commands.as_str())
                .collect::<Vec<_>>(),
            ["M12 0 L12 16", "M12 16 L12 32", "M26 16 L26 32"]
        );
    }

    #[test]
    fn ref_badges_take_node_lane_and_author_details() {
        let history = fixture_history();
        let row = &history.rows[2];
        assert_eq!(
            row.refs,
            vec![
                RefBadge {
                    name: "main".to_owned(),
                    kind: RefKind::Head,
                    lane: 0
                },
                RefBadge {
                    name: "origin/main".to_owned(),
                    kind: RefKind::Remote,
                    lane: 0
                },
            ]
        );
        assert_eq!(row.initials, "JW");
        assert_eq!(row.avatar, avatar_index("Jonas Weber"));
        assert_eq!(row.date, "1 hr ago");
    }

    #[test]
    fn nothing_selected_when_selection_is_none() {
        let history = present_history(&FIXTURE_HISTORY, None).unwrap();
        assert!(history.rows.iter().all(|row| !row.selected));
    }

    #[test]
    fn duplicate_ids_are_reported() {
        let entries = [FIXTURE_HISTORY[1], FIXTURE_HISTORY[1]];
        assert_eq!(
            present_history(&entries, None),
            Err(DomainError::DuplicateCommit("a1f3c92".to_owned()))
        );
    }

    #[test]
    fn repository_history_matches_fixture_entries() {
        let snapshot = fixture_snapshot();
        let (history, targets) = present_repository_history(
            &snapshot,
            default_selection(&snapshot, HistoryFilter::All),
            HistoryFilter::All,
        )
        .unwrap();
        let expected = fixture_history();
        assert_eq!(history.rows.len(), expected.rows.len());
        assert_eq!(targets[0], ChangeTarget::WorkingTree);
        assert_eq!(targets[2], ChangeTarget::Commit("5d02e7a".into()));
        assert!(history.rows[0].selected, "working tree selected first");
        for (row, expected) in history.rows.iter().zip(&expected.rows) {
            assert_eq!(row.sha, expected.sha);
            assert_eq!(row.graph, expected.graph);
            assert_eq!(row.refs, expected.refs);
        }
    }

    fn upstream_of(history: &HistoryViewModel, sha: &str) -> Option<AheadBehind> {
        history
            .rows
            .iter()
            .find(|row| row.sha == sha)
            .and_then(|row| row.upstream_status)
    }

    #[test]
    fn diverging_local_branches_mark_their_tip_rows() {
        let snapshot = fixture_snapshot();
        let (history, _) = present_repository_history(&snapshot, None, HistoryFilter::All).unwrap();
        let tip = |name: &str| {
            snapshot
                .local_branches
                .iter()
                .find(|branch| branch.name == name)
                .map(|branch| branch.tip.clone())
                .unwrap()
        };
        let short = |id: &str| {
            snapshot
                .commits
                .iter()
                .find(|commit| commit.id == id)
                .map(|commit| commit.short_id.clone())
                .unwrap()
        };
        assert_eq!(
            upstream_of(&history, &short(&tip("feature/agent-panel"))),
            Some(AheadBehind {
                ahead: 3,
                behind: 1
            })
        );
        // Gone upstream and no upstream: no box.
        assert_eq!(
            upstream_of(&history, &short(&tip("fix/rebase-conflict"))),
            None
        );
        assert_eq!(upstream_of(&history, &short(&tip("release/2.4"))), None);
        // The working-tree row never has one.
        assert_eq!(history.rows[0].upstream_status, None);
    }

    #[test]
    fn level_branches_get_no_box_and_the_checked_out_branch_wins_a_shared_tip() {
        let mut snapshot = fixture_snapshot();
        let head_tip = snapshot.head_commit.clone().unwrap();
        for branch in &mut snapshot.local_branches {
            if branch.name == "feature/agent-panel" {
                branch.tip.clone_from(&head_tip);
                branch.upstream = UpstreamState::Tracking(AheadBehind {
                    ahead: 0,
                    behind: 9,
                });
            }
        }
        let (history, _) = present_repository_history(&snapshot, None, HistoryFilter::All).unwrap();
        let head_short = snapshot
            .commits
            .iter()
            .find(|commit| commit.id == head_tip)
            .map(|commit| commit.short_id.clone())
            .unwrap();
        // The checked-out branch (1 ahead) wins over the other one.
        assert_eq!(
            upstream_of(&history, &head_short),
            Some(AheadBehind {
                ahead: 1,
                behind: 0
            })
        );
        for branch in &mut snapshot.local_branches {
            if branch.upstream != UpstreamState::Gone {
                branch.upstream = UpstreamState::Tracking(AheadBehind::default());
            }
        }
        let (level, _) = present_repository_history(&snapshot, None, HistoryFilter::All).unwrap();
        assert!(level.rows.iter().all(|row| row.upstream_status.is_none()));
    }

    #[test]
    fn local_branches_follow_head_and_remotes_and_tags_get_badges() {
        let (history, _) =
            present_repository_history(&fixture_snapshot(), None, HistoryFilter::All).unwrap();
        let names = |index: usize| -> Vec<(RefKind, String)> {
            history.rows[index]
                .refs
                .iter()
                .map(|badge| (badge.kind, badge.name.clone()))
                .collect()
        };
        assert_eq!(
            names(1),
            [(RefKind::Branch, "feature/agent-panel".to_owned())]
        );
        assert_eq!(names(8), [(RefKind::Tag, "v2.4.0".to_owned())]);
    }

    #[test]
    fn clean_working_tree_selects_checked_out_commit() {
        let mut snapshot = fixture_snapshot();
        snapshot.working_tree = cherry_git_domain::WorkingTreeStatus::default();
        assert_eq!(default_selection(&snapshot, HistoryFilter::All), Some(1));
        let (history, targets) =
            present_repository_history(&snapshot, Some(1), HistoryFilter::All).unwrap();
        assert_eq!(history.rows.len(), targets.len());
        assert_eq!(history.rows[1].sha, "5d02e7a");
        snapshot.head_commit = Some("unknown".into());
        assert_eq!(default_selection(&snapshot, HistoryFilter::All), Some(0));
        snapshot.commits.clear();
        assert_eq!(default_selection(&snapshot, HistoryFilter::All), None);
    }

    #[test]
    fn select_row_moves_the_selection() {
        let mut history = fixture_history();
        select_row(&mut history, Some(4));
        let selected: Vec<_> = history
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.selected)
            .map(|(index, _)| index)
            .collect();
        assert_eq!(selected, [4]);
        select_row(&mut history, None);
        assert!(history.rows.iter().all(|row| !row.selected));
    }

    fn with_unpushed(ids: &[&str]) -> RepositorySnapshot {
        let mut snapshot = fixture_snapshot();
        snapshot.unpushed_commit_ids = ids.iter().map(|&id| id.to_owned()).collect();
        snapshot
    }

    fn row_shas(history: &HistoryViewModel) -> Vec<&str> {
        history.rows.iter().map(|row| row.sha.as_str()).collect()
    }

    #[test]
    fn unpushed_commits_are_marked_in_the_full_history() {
        let snapshot = with_unpushed(&["5d02e7a", "9f2b6d3"]);
        let (history, targets) =
            present_repository_history(&snapshot, None, HistoryFilter::All).unwrap();
        assert_eq!(history.filter, HistoryFilter::All);
        assert_eq!(history.unpushed_count, 1, "the upstream's ahead count");
        assert_eq!(history.rows.len(), targets.len());
        let unpushed: Vec<&str> = history
            .rows
            .iter()
            .filter(|row| row.unpushed)
            .map(|row| row.sha.as_str())
            .collect();
        assert_eq!(unpushed, ["5d02e7a", "9f2b6d3"]);
        assert!(!history.rows[0].unpushed, "the uncommitted changes");
    }

    #[test]
    fn unpushed_filter_lists_only_commits_to_push() {
        let snapshot = with_unpushed(&["5d02e7a", "9f2b6d3"]);
        let (history, targets) =
            present_repository_history(&snapshot, Some(0), HistoryFilter::Unpushed).unwrap();
        assert_eq!(history.filter, HistoryFilter::Unpushed);
        assert_eq!(row_shas(&history), ["5d02e7a", "9f2b6d3"]);
        assert!(history.rows.iter().all(|row| row.unpushed));
        assert!(history.rows[0].selected);
        assert_eq!(
            targets,
            [
                ChangeTarget::Commit("5d02e7a".to_owned()),
                ChangeTarget::Commit("9f2b6d3".to_owned())
            ]
        );
        // The graph is laid out over the listed commits: 9f2b6d3 is the
        // merge's second parent, so it gets its own lane.
        assert_eq!(history.rows[0].graph.node_lane, 0);
        assert_eq!(history.rows[1].graph.node_lane, 1);
    }

    #[test]
    fn unpushed_filter_without_commits_to_push_is_empty() {
        let snapshot = with_unpushed(&[]);
        let (history, targets) =
            present_repository_history(&snapshot, None, HistoryFilter::Unpushed).unwrap();
        assert!(history.rows.is_empty());
        assert!(targets.is_empty());
        assert_eq!(default_selection(&snapshot, HistoryFilter::Unpushed), None);
    }

    #[test]
    fn unpushed_filter_selects_the_newest_commit_to_push() {
        let snapshot = with_unpushed(&["5d02e7a"]);
        assert_eq!(
            default_selection(&snapshot, HistoryFilter::Unpushed),
            Some(0)
        );
        // A commit beyond the loaded history is not listed.
        let snapshot = with_unpushed(&["not-loaded"]);
        assert_eq!(default_selection(&snapshot, HistoryFilter::Unpushed), None);
    }

    #[test]
    fn current_branch_filter_lists_the_changes_and_head_ancestors() {
        let snapshot = fixture_snapshot();
        let (history, targets) =
            present_repository_history(&snapshot, Some(0), HistoryFilter::CurrentBranch).unwrap();
        assert_eq!(history.filter, HistoryFilter::CurrentBranch);
        assert!(history.has_head_commit);
        assert_eq!(history.current_branch, branch_label(&snapshot.head));
        assert!(!history.operation_in_progress && !history.cherry_pick_in_progress);
        assert_eq!(targets[0], ChangeTarget::WorkingTree);
        let shas = row_shas(&history);
        assert_eq!(shas[1], "5d02e7a", "the checked-out commit");
        // Both parents of the merge are on the branch; the other
        // branch's tip is not.
        assert!(shas.contains(&"c41a8f0") && shas.contains(&"9f2b6d3"));
        assert!(!shas.contains(&"a1f3c92"));
        let head = snapshot.head_commit.as_deref().unwrap();
        let expected = reachable_from(
            snapshot
                .commits
                .iter()
                .map(|commit| (commit.id.as_str(), commit.parents.as_slice())),
            head,
        );
        assert_eq!(history.rows.len(), expected.len() + 1);
        assert_eq!(
            default_selection(&snapshot, HistoryFilter::CurrentBranch),
            Some(0)
        );
    }

    #[test]
    fn history_offers_commit_links_only_for_web_hosted_remotes() {
        let mut snapshot = fixture_snapshot();
        snapshot.remote_url = Some("git@github.com:orbit/orbit-api.git".to_owned());
        let (history, _) = present_repository_history(&snapshot, None, HistoryFilter::All).unwrap();
        assert!(history.has_commit_links);
        assert_eq!(
            commit_link(&snapshot, "5d02e7a").as_deref(),
            Some("https://github.com/orbit/orbit-api/commit/5d02e7a")
        );
        snapshot.remote_url = Some("/srv/git/orbit.git".to_owned());
        let (history, _) = present_repository_history(&snapshot, None, HistoryFilter::All).unwrap();
        assert!(!history.has_commit_links);
        snapshot.remote_url = None;
        assert_eq!(commit_link(&snapshot, "5d02e7a"), None);
    }

    #[test]
    fn history_tells_the_commit_menu_about_an_unfinished_cherry_pick() {
        let mut snapshot = fixture_snapshot();
        snapshot.operation = Some(InProgressOperation::CherryPick);
        let (history, _) = present_repository_history(&snapshot, None, HistoryFilter::All).unwrap();
        assert!(history.operation_in_progress && history.cherry_pick_in_progress);
        snapshot.operation = Some(InProgressOperation::Merge);
        let (history, _) = present_repository_history(&snapshot, None, HistoryFilter::All).unwrap();
        assert!(history.operation_in_progress && !history.cherry_pick_in_progress);
    }

    #[test]
    fn current_branch_filter_without_a_checked_out_commit_is_empty() {
        let mut snapshot = fixture_snapshot();
        snapshot.head_commit = None;
        snapshot.working_tree = cherry_git_domain::WorkingTreeStatus::default();
        let (history, targets) =
            present_repository_history(&snapshot, None, HistoryFilter::CurrentBranch).unwrap();
        assert!(!history.has_head_commit);
        assert!(history.rows.is_empty() && targets.is_empty());
        assert_eq!(
            default_selection(&snapshot, HistoryFilter::CurrentBranch),
            None
        );
    }

    #[test]
    fn current_branch_filter_selects_the_checked_out_commit_when_clean() {
        let mut snapshot = fixture_snapshot();
        snapshot.working_tree = cherry_git_domain::WorkingTreeStatus::default();
        let (history, _) =
            present_repository_history(&snapshot, Some(0), HistoryFilter::CurrentBranch).unwrap();
        assert_eq!(
            default_selection(&snapshot, HistoryFilter::CurrentBranch),
            Some(0)
        );
        assert_eq!(history.rows[0].sha, "5d02e7a");
    }

    fn entry<'a>(
        id: &'a str,
        parents: &'a [&'a str],
        refs: &'a [(RefKind, &'a str)],
    ) -> HistoryEntry<'a> {
        HistoryEntry {
            id,
            short_id: id,
            working_tree_files: None,
            message: "",
            author: "",
            author_email: "",
            date: "",
            parents,
            refs,
            unpushed: false,
            upstream: None,
        }
    }

    fn label_names(history: &HistoryViewModel) -> Vec<Option<&str>> {
        history
            .rows
            .iter()
            .map(|row| {
                row.branch_label
                    .as_ref()
                    .map(|label| label.badge.name.as_str())
            })
            .collect()
    }

    #[test]
    fn branch_labels_show_on_the_top_row_of_each_owner_run() {
        let entries = [
            HistoryEntry {
                working_tree_files: Some(2),
                ..entry("working-tree", &["f2"], &[])
            },
            entry("f2", &["f1"], &[(RefKind::Branch, "feature")]),
            entry("m2", &["m1"], &[(RefKind::Head, "main")]),
            entry("f1", &["m1"], &[]),
            entry("m1", &["m0"], &[]),
            entry("m0", &[], &[]),
        ];
        let history = present_history(&entries, None).unwrap();
        // m1 is the first parent of both m2 and f1; the higher child (m2)
        // wins, so the run switches back to main at m1 and m0 continues it.
        assert_eq!(
            label_names(&history),
            [
                None,
                Some("feature"),
                Some("main"),
                Some("feature"),
                Some("main"),
                None
            ]
        );
    }

    #[test]
    fn branch_label_counts_extra_refs_and_uses_the_owner_lane() {
        let entries = [
            entry("f", &["b"], &[(RefKind::Branch, "feature")]),
            entry(
                "m",
                &["a"],
                &[
                    (RefKind::Head, "main"),
                    (RefKind::Remote, "origin/main"),
                    (RefKind::Tag, "v1.0"),
                ],
            ),
            entry("a", &["b"], &[]),
            entry("b", &[], &[]),
        ];
        let history = present_history(&entries, None).unwrap();
        let main = history.rows[1].branch_label.clone().unwrap();
        assert_eq!(
            main,
            BranchLabel {
                badge: RefBadge {
                    name: "main".to_owned(),
                    kind: RefKind::Head,
                    lane: history.rows[1].graph.node_lane,
                },
                extra: 2,
                names: "main, origin/main, v1.0".to_owned(),
            }
        );
        assert_eq!(history.rows[1].graph.node_lane, 1);
        assert_eq!(history.rows[2].branch_label, None);
        let feature = history.rows[3].branch_label.clone().unwrap();
        assert_eq!(
            (feature.badge.name.as_str(), feature.badge.lane),
            ("feature", 0)
        );
        assert_eq!((feature.extra, feature.names.as_str()), (0, "feature"));
    }

    #[test]
    fn fixture_history_labels_only_rows_that_start_an_owner_run() {
        let history = fixture_history();
        let labelled: Vec<usize> = history
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.branch_label.is_some())
            .map(|(index, _)| index)
            .collect();
        assert!(labelled.contains(&2));
        assert_eq!(history.rows[0].branch_label, None);
        for &index in &labelled {
            assert!(
                history.rows[index]
                    .branch_label
                    .as_ref()
                    .is_some_and(|label| !label.names.is_empty())
            );
        }
    }
}
