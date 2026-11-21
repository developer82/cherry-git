//! History presenter: lays out the commit graph and builds the table rows.
//!
//! Repositories cannot be opened yet, so [`mock_history`] shows the
//! placeholder history from [`super::mock_data`].

use std::fmt::Write as _;

use cherry_git_domain::{DomainError, GraphCommit, GraphEdge, layout_commit_graph};

use super::mock_data::{MOCK_AUTHORS, MOCK_HISTORY, MOCK_SELECTED_ROW};
use crate::view_models::{
    CommitRow, CommitRowKind, GraphCell, GraphNodeStyle, GraphStroke, HistoryViewModel, RefBadge,
    RefKind,
};

/// Height of a history row, in pixels (matches `Theme.commit-row-height`).
pub const ROW_HEIGHT: f32 = 32.0;
/// X position of lane 0's center within the graph cell, in pixels.
pub const FIRST_LANE_X: f32 = 12.0;
/// Horizontal distance between lanes, in pixels.
pub const LANE_SPACING: f32 = 14.0;
/// Length of each dash, and of each gap, of the working-tree lane.
pub const DASH_LENGTH: f32 = 3.0;

/// A commit (or the working tree) to show in the history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryEntry<'a> {
    /// Unique id (abbreviated SHA, or any unique marker for the working tree).
    pub id: &'a str,
    /// `Some(changed files)` when the entry is the working tree.
    pub working_tree_files: Option<u32>,
    /// Commit subject.
    pub message: &'a str,
    /// Author name.
    pub author: &'a str,
    /// Relative or short date.
    pub date: &'a str,
    /// Parent ids, first parent first.
    pub parents: &'a [&'a str],
    /// References pointing at the commit.
    pub refs: &'a [(RefKind, &'a str)],
}

/// Builds the placeholder history with the startup selection.
#[must_use]
pub fn mock_history() -> HistoryViewModel {
    present_history(&MOCK_HISTORY, Some(MOCK_SELECTED_ROW)).unwrap_or_else(|error| {
        tracing::error!(%error, "could not lay out placeholder history");
        HistoryViewModel::default()
    })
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
                sha: if is_working_tree {
                    String::new()
                } else {
                    entry.id.to_owned()
                },
                message: entry.message.to_owned(),
                refs: entry
                    .refs
                    .iter()
                    .map(|&(kind, name)| RefBadge {
                        name: name.to_owned(),
                        kind,
                        lane: column,
                    })
                    .collect(),
                author: entry.author.to_owned(),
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
                },
                selected: selected == Some(index),
            }
        })
        .collect();

    Ok(HistoryViewModel { rows })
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

/// Avatar color for `author`: known placeholder authors keep the design's
/// colors; anyone else gets a stable color derived from the name.
#[must_use]
pub fn avatar_index(author: &str) -> usize {
    MOCK_AUTHORS
        .iter()
        .position(|&known| known == author)
        .unwrap_or_else(|| {
            author
                .bytes()
                .fold(0usize, |sum, byte| sum.wrapping_add(usize::from(byte)))
                % MOCK_AUTHORS.len()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn known_authors_keep_design_avatar_colors() {
        assert_eq!(avatar_index("Maya Chen"), 0);
        assert_eq!(avatar_index("You"), 4);
    }

    #[test]
    fn unknown_authors_get_stable_avatar_color() {
        let index = avatar_index("Someone Else");
        assert!(index < MOCK_AUTHORS.len());
        assert_eq!(avatar_index("Someone Else"), index);
    }

    #[test]
    fn mock_history_has_one_row_per_entry_and_selects_merge() {
        let history = mock_history();
        assert_eq!(history.rows.len(), MOCK_HISTORY.len());
        let selected: Vec<_> = history.rows.iter().filter(|row| row.selected).collect();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].sha, "5d02e7a");
        assert_eq!(selected[0].graph.node_style, GraphNodeStyle::Hollow);
    }

    #[test]
    fn working_tree_row_has_no_sha_and_a_dashed_lane() {
        let history = mock_history();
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
        let history = mock_history();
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
        let history = mock_history();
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
        assert_eq!(row.avatar, 1);
        assert_eq!(row.date, "1 hr ago");
    }

    #[test]
    fn nothing_selected_when_selection_is_none() {
        let history = present_history(&MOCK_HISTORY, None).unwrap();
        assert!(history.rows.iter().all(|row| !row.selected));
    }

    #[test]
    fn duplicate_ids_are_reported() {
        let entries = [MOCK_HISTORY[1], MOCK_HISTORY[1]];
        assert_eq!(
            present_history(&entries, None),
            Err(DomainError::DuplicateCommit("a1f3c92".to_owned()))
        );
    }
}
