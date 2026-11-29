//! Lane layout for drawing a commit graph next to a history list.
//!
//! Commits are laid out one row each, newest first. Every row gets a column
//! (lane) for its node, plus the edges to draw in the row's upper half
//! (coming in from the row above) and lower half (going out to the row
//! below). Lanes are reused once the branch they carried has ended, so the
//! graph stays as narrow as the history allows.

use std::collections::{HashMap, HashSet};

use crate::errors::DomainError;

/// A commit as seen by the graph layout: its id and parent ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphCommit {
    /// Commit id (any unique string, e.g. an abbreviated SHA).
    pub id: String,
    /// Parent ids, first parent first. Empty for a root commit.
    pub parents: Vec<String>,
}

impl GraphCommit {
    /// Creates a commit with the given id and parents.
    #[must_use]
    pub fn new(id: impl Into<String>, parents: &[&str]) -> Self {
        Self {
            id: id.into(),
            parents: parents.iter().map(|&parent| parent.to_owned()).collect(),
        }
    }
}

/// A line within one half of a row, from lane `from_lane` at one edge of
/// the half to lane `to_lane` at the other edge.
///
/// In the upper half, `from_lane` is at the top of the row and `to_lane` at
/// the node's height; in the lower half, `from_lane` is at the node's height
/// and `to_lane` at the bottom of the row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphEdge {
    /// Lane where the line starts.
    pub from_lane: usize,
    /// Lane where the line ends.
    pub to_lane: usize,
    /// Lane whose branch the line belongs to (selects its color).
    pub lane: usize,
}

impl GraphEdge {
    const fn new(from_lane: usize, to_lane: usize, lane: usize) -> Self {
        Self {
            from_lane,
            to_lane,
            lane,
        }
    }
}

/// Layout of one history row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphRow {
    /// Lane of the commit's node.
    pub column: usize,
    /// Edges in the upper half of the row.
    pub top: Vec<GraphEdge>,
    /// Edges in the lower half of the row.
    pub bottom: Vec<GraphEdge>,
    /// Whether the commit has more than one parent.
    pub is_merge: bool,
}

/// Lays out `commits` (newest first, each listed before its parents) as a
/// lane graph, one [`GraphRow`] per commit.
///
/// Parents that are not in `commits` (e.g. history beyond a loaded page)
/// simply keep their lane running to the bottom of the last row.
///
/// # Errors
///
/// Returns [`DomainError::DuplicateCommit`] if a commit id appears twice.
pub fn layout_commit_graph(commits: &[GraphCommit]) -> Result<Vec<GraphRow>, DomainError> {
    let mut seen = HashSet::with_capacity(commits.len());
    for commit in commits {
        if !seen.insert(commit.id.as_str()) {
            return Err(DomainError::DuplicateCommit(commit.id.clone()));
        }
    }

    // `lanes[j]` is the commit id lane `j` is waiting for, if any.
    let mut lanes: Vec<Option<&str>> = Vec::new();
    let mut rows = Vec::with_capacity(commits.len());

    for commit in commits {
        let id = commit.id.as_str();
        let before = lanes.clone();
        let incoming: Vec<usize> = lane_indices(&before, id);
        let column = match incoming.first() {
            Some(&lane) => lane,
            None => free_lane(&mut lanes),
        };

        let top = before
            .iter()
            .enumerate()
            .filter_map(|(lane, waiting)| {
                waiting.map(|waiting| {
                    let to_lane = if waiting == id { column } else { lane };
                    GraphEdge::new(lane, to_lane, lane)
                })
            })
            .collect();

        for &lane in &incoming {
            lanes[lane] = None;
        }

        let mut bottom: Vec<GraphEdge> = before
            .iter()
            .enumerate()
            .filter(|&(lane, waiting)| waiting.is_some_and(|w| w != id) && lane != column)
            .map(|(lane, _)| GraphEdge::new(lane, lane, lane))
            .collect();

        if let Some(first_parent) = commit.parents.first() {
            lanes[column] = Some(first_parent.as_str());
            bottom.push(GraphEdge::new(column, column, column));
        }
        for parent in commit.parents.iter().skip(1) {
            let lane = match lanes.iter().position(|w| *w == Some(parent.as_str())) {
                Some(lane) => lane,
                None => free_lane(&mut lanes),
            };
            lanes[lane] = Some(parent.as_str());
            bottom.push(GraphEdge::new(column, lane, lane));
        }

        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }

        rows.push(GraphRow {
            column,
            top,
            bottom,
            is_merge: commit.parents.len() > 1,
        });
    }

    Ok(rows)
}

/// Lanes currently waiting for commit `id`.
fn lane_indices(lanes: &[Option<&str>], id: &str) -> Vec<usize> {
    lanes
        .iter()
        .enumerate()
        .filter(|(_, waiting)| **waiting == Some(id))
        .map(|(lane, _)| lane)
        .collect()
}

/// First unused lane, adding one if all are in use.
fn free_lane(lanes: &mut Vec<Option<&str>>) -> usize {
    if let Some(lane) = lanes.iter().position(Option::is_none) {
        lane
    } else {
        lanes.push(None);
        lanes.len() - 1
    }
}

/// Ids of the commits reachable from `start` (itself included) by
/// following parent links, among `commits` given as `(id, parents)` pairs:
/// the history of the branch whose tip is `start`. Parents that are not in
/// `commits` (e.g. history beyond a loaded page) end the walk. Empty when
/// `start` is not in `commits`.
#[must_use]
pub fn reachable_from<'a>(
    commits: impl IntoIterator<Item = (&'a str, &'a [String])>,
    start: &str,
) -> HashSet<&'a str> {
    let parents: HashMap<&'a str, &'a [String]> = commits.into_iter().collect();
    let mut reached = HashSet::new();
    let mut pending: Vec<&str> = vec![start];
    while let Some(id) = pending.pop() {
        let Some((&id, commit_parents)) = parents.get_key_value(id) else {
            continue;
        };
        if reached.insert(id) {
            pending.extend(commit_parents.iter().map(String::as_str));
        }
    }
    reached
}

/// For each commit, the index of the row whose refs own it, for labelling
/// commits with the branch or tag they belong to.
///
/// `commits` are given newest first (each listed before its parents), each
/// paired with whether it carries refs (branches or tags). A commit with refs
/// owns itself. Any other commit inherits the owner of its first child, in
/// list order, that has it as **first** parent, so a branch's label runs down
/// its first-parent line and a merge's second parent keeps its own owner. A
/// commit no owned commit leads to (e.g. the uncommitted changes, or history
/// without refs) has no owner.
#[must_use]
pub fn branch_owners<'a>(
    commits: impl IntoIterator<Item = (&'a GraphCommit, bool)>,
) -> Vec<Option<usize>> {
    let mut inherited: HashMap<&'a str, usize> = HashMap::new();
    commits
        .into_iter()
        .enumerate()
        .map(|(index, (commit, has_refs))| {
            let owner = if has_refs {
                Some(index)
            } else {
                inherited.get(commit.id.as_str()).copied()
            };
            if let (Some(owner), Some(parent)) = (owner, commit.parents.first()) {
                inherited.entry(parent.as_str()).or_insert(owner);
            }
            owner
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edges(list: &[(usize, usize, usize)]) -> Vec<GraphEdge> {
        list.iter()
            .map(|&(from, to, lane)| GraphEdge::new(from, to, lane))
            .collect()
    }

    fn row(
        column: usize,
        is_merge: bool,
        top: &[(usize, usize, usize)],
        bottom: &[(usize, usize, usize)],
    ) -> GraphRow {
        GraphRow {
            column,
            top: edges(top),
            bottom: edges(bottom),
            is_merge,
        }
    }

    #[test]
    fn empty_history_has_no_rows() {
        assert_eq!(layout_commit_graph(&[]), Ok(vec![]));
    }

    #[test]
    fn single_root_commit_has_no_edges() {
        let rows = layout_commit_graph(&[GraphCommit::new("a", &[])]).unwrap();
        assert_eq!(rows, vec![row(0, false, &[], &[])]);
    }

    #[test]
    fn linear_history_stays_in_first_lane() {
        let commits = [
            GraphCommit::new("c", &["b"]),
            GraphCommit::new("b", &["a"]),
            GraphCommit::new("a", &[]),
        ];
        let rows = layout_commit_graph(&commits).unwrap();
        assert_eq!(
            rows,
            vec![
                row(0, false, &[], &[(0, 0, 0)]),
                row(0, false, &[(0, 0, 0)], &[(0, 0, 0)]),
                row(0, false, &[(0, 0, 0)], &[]),
            ]
        );
    }

    #[test]
    fn merge_opens_a_lane_for_its_second_parent() {
        let commits = [
            GraphCommit::new("m", &["a", "b"]),
            GraphCommit::new("b", &["a"]),
            GraphCommit::new("a", &[]),
        ];
        let rows = layout_commit_graph(&commits).unwrap();
        assert_eq!(
            rows,
            vec![
                row(0, true, &[], &[(0, 0, 0), (0, 1, 1)]),
                row(1, false, &[(0, 0, 0), (1, 1, 1)], &[(0, 0, 0), (1, 1, 1)]),
                // Both lanes wait for "a": they join at its node.
                row(0, false, &[(0, 0, 0), (1, 0, 1)], &[]),
            ]
        );
    }

    #[test]
    fn merge_reuses_lane_already_waiting_for_second_parent() {
        let commits = [
            GraphCommit::new("x", &["b"]),
            GraphCommit::new("m", &["a", "b"]),
            GraphCommit::new("b", &[]),
            GraphCommit::new("a", &[]),
        ];
        let rows = layout_commit_graph(&commits).unwrap();
        // "x" waits for "b" in lane 0; the merge in lane 1 joins that lane.
        assert_eq!(rows[1].column, 1);
        assert_eq!(rows[1].bottom, edges(&[(0, 0, 0), (1, 1, 1), (1, 0, 0)]));
        assert_eq!(rows[2].column, 0);
    }

    #[test]
    fn freed_lane_is_reused_by_next_branch() {
        let commits = [
            GraphCommit::new("tip1", &["base"]),
            GraphCommit::new("tip2", &["base"]),
            GraphCommit::new("base", &[]),
            GraphCommit::new("other", &[]),
        ];
        let rows = layout_commit_graph(&commits).unwrap();
        assert_eq!(rows[1].column, 1, "second tip opens a new lane");
        assert_eq!(rows[2].column, 0, "branches join at the base");
        assert_eq!(rows[3].column, 0, "lane 0 is free again");
    }

    #[test]
    fn missing_parent_keeps_lane_open_to_the_bottom() {
        let rows = layout_commit_graph(&[GraphCommit::new("a", &["not-loaded"])]).unwrap();
        assert_eq!(rows, vec![row(0, false, &[], &[(0, 0, 0)])]);
    }

    #[test]
    fn duplicate_commit_is_rejected() {
        let commits = [GraphCommit::new("a", &[]), GraphCommit::new("a", &[])];
        assert_eq!(
            layout_commit_graph(&commits),
            Err(DomainError::DuplicateCommit("a".to_owned()))
        );
        assert_eq!(
            DomainError::DuplicateCommit("a".to_owned()).to_string(),
            "commit a appears more than once in the history"
        );
    }

    /// The history from the design reference, with the expected layout
    /// produced by the reference implementation.
    #[test]
    fn design_reference_history_matches_reference_layout() {
        let commits = [
            GraphCommit::new("WORK", &["5d02e7a"]),
            GraphCommit::new("a1f3c92", &["e90c4b1"]),
            GraphCommit::new("5d02e7a", &["c41a8f0", "9f2b6d3"]),
            GraphCommit::new("9f2b6d3", &["3ac7e15"]),
            GraphCommit::new("e90c4b1", &["b77d215"]),
            GraphCommit::new("c41a8f0", &["08d9e44"]),
            GraphCommit::new("3ac7e15", &["08d9e44"]),
            GraphCommit::new("b77d215", &["08d9e44"]),
            GraphCommit::new("08d9e44", &["d1c6f20"]),
            GraphCommit::new("d1c6f20", &["6e4a0b8", "f53c1aa"]),
            GraphCommit::new("f53c1aa", &["2b9e7c4"]),
            GraphCommit::new("6e4a0b8", &["2b9e7c4"]),
            GraphCommit::new("2b9e7c4", &["aa31f6e"]),
        ];
        let three = [(0, 0, 0), (1, 1, 1), (2, 2, 2)];
        let expected = vec![
            row(0, false, &[], &[(0, 0, 0)]),
            row(1, false, &[(0, 0, 0)], &[(0, 0, 0), (1, 1, 1)]),
            row(
                0,
                true,
                &[(0, 0, 0), (1, 1, 1)],
                &[(1, 1, 1), (0, 0, 0), (0, 2, 2)],
            ),
            row(2, false, &three, &three),
            row(1, false, &three, &[(0, 0, 0), (2, 2, 2), (1, 1, 1)]),
            row(0, false, &three, &[(1, 1, 1), (2, 2, 2), (0, 0, 0)]),
            row(2, false, &three, &three),
            row(1, false, &three, &[(0, 0, 0), (2, 2, 2), (1, 1, 1)]),
            row(0, false, &[(0, 0, 0), (1, 0, 1), (2, 0, 2)], &[(0, 0, 0)]),
            row(0, true, &[(0, 0, 0)], &[(0, 0, 0), (0, 1, 1)]),
            row(1, false, &[(0, 0, 0), (1, 1, 1)], &[(0, 0, 0), (1, 1, 1)]),
            row(0, false, &[(0, 0, 0), (1, 1, 1)], &[(1, 1, 1), (0, 0, 0)]),
            row(0, false, &[(0, 0, 0), (1, 0, 1)], &[(0, 0, 0)]),
        ];
        assert_eq!(layout_commit_graph(&commits).unwrap(), expected);
    }

    fn ids(list: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
        list.iter()
            .map(|(id, parents)| {
                (
                    (*id).to_owned(),
                    parents.iter().map(|&parent| parent.to_owned()).collect(),
                )
            })
            .collect()
    }

    fn reached(commits: &[(String, Vec<String>)], start: &str) -> Vec<String> {
        let mut found: Vec<String> = reachable_from(
            commits
                .iter()
                .map(|(id, parents)| (id.as_str(), parents.as_slice())),
            start,
        )
        .into_iter()
        .map(str::to_owned)
        .collect();
        found.sort();
        found
    }

    #[test]
    fn reachable_commits_follow_every_parent() {
        // main: m (merge of b and f), b, a; feature f off a; other o off a.
        let commits = ids(&[
            ("o", &["a"]),
            ("m", &["b", "f"]),
            ("f", &["a"]),
            ("b", &["a"]),
            ("a", &[]),
        ]);
        assert_eq!(reached(&commits, "m"), ["a", "b", "f", "m"]);
        assert_eq!(reached(&commits, "f"), ["a", "f"]);
    }

    #[test]
    fn reachable_walk_stops_at_unloaded_parents_and_unknown_starts() {
        let commits = ids(&[("c", &["b"]), ("b", &["not-loaded"])]);
        assert_eq!(reached(&commits, "c"), ["b", "c"]);
        assert!(reached(&commits, "missing").is_empty());
    }

    fn owners(list: &[(&str, &[&str], bool)]) -> Vec<Option<usize>> {
        let commits: Vec<(GraphCommit, bool)> = list
            .iter()
            .map(|&(id, parents, has_refs)| (GraphCommit::new(id, parents), has_refs))
            .collect();
        branch_owners(commits.iter().map(|(commit, has_refs)| (commit, *has_refs)))
    }

    #[test]
    fn branch_owner_runs_down_the_first_parent_line() {
        let list: &[(&str, &[&str], bool)] =
            &[("c", &["b"], true), ("b", &["a"], false), ("a", &[], false)];
        assert_eq!(owners(list), vec![Some(0), Some(0), Some(0)]);
    }

    #[test]
    fn branch_owner_comes_from_the_highest_child_and_refs_take_over() {
        let list: &[(&str, &[&str], bool)] = &[
            ("f", &["b"], true),
            ("m", &["c"], true),
            ("c", &["b"], false),
            ("b", &["a"], true),
            ("a", &[], false),
        ];
        assert_eq!(
            owners(list),
            vec![Some(0), Some(1), Some(1), Some(3), Some(3)]
        );
        let shared: &[(&str, &[&str], bool)] =
            &[("f", &["b"], true), ("m", &["b"], true), ("b", &[], false)];
        assert_eq!(owners(shared), vec![Some(0), Some(1), Some(0)]);
    }

    #[test]
    fn merge_second_parent_does_not_inherit_the_owner() {
        let list: &[(&str, &[&str], bool)] = &[
            ("m", &["a", "b"], true),
            ("b", &["a"], false),
            ("a", &[], false),
        ];
        assert_eq!(owners(list), vec![Some(0), None, Some(0)]);
    }

    #[test]
    fn commits_without_owned_children_have_no_owner() {
        let list: &[(&str, &[&str], bool)] =
            &[("w", &["c"], false), ("c", &["b"], false), ("b", &[], true)];
        assert_eq!(owners(list), vec![None, None, Some(2)]);
        assert_eq!(owners(&[]), Vec::<Option<usize>>::new());
    }
}
