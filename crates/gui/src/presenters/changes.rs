//! Changes screen presenter: the file lists, the diff pane, and the commit
//! box.

use cherry_git_domain::{
    ChangeSide, DiffLayout, EntryState, WorkingDiff, WorkingTreeChanges, WorkingTreeEntry,
};

use super::commit_detail::{present_diff_line, split_path};
use super::split_diff::side_by_side;
use crate::view_models::{
    ChangeList, ChangeRow, ChangeStatus, ChangesLoad, ChangesViewModel, CommitBlock, DiffPane,
    DraftBlock,
};

/// What [`present_changes`] shows.
#[derive(Debug, Clone, Copy)]
pub struct ChangesInput<'a> {
    pub load: ChangesLoad,
    pub changes: &'a WorkingTreeChanges,
    /// Selected list and path.
    pub selection: Option<(ChangeList, &'a str)>,
    /// The diff shown: its list, path, and content.
    pub diff: Option<(ChangeList, &'a str, &'a WorkingDiff)>,
    pub diff_loading: bool,
    /// How the diff is laid out.
    pub diff_layout: DiffLayout,
    pub branch: Option<&'a str>,
    pub commit_block: CommitBlock,
    pub can_amend: bool,
    pub can_push: bool,
    pub summary_length: usize,
    pub summary_limit: usize,
    pub busy: bool,
    pub draft_block: DraftBlock,
    pub drafting: bool,
}

/// Builds the Changes screen.
#[must_use]
pub fn present_changes(input: &ChangesInput<'_>) -> ChangesViewModel {
    let rows = |list: ChangeList, entries: Vec<&WorkingTreeEntry>| -> Vec<ChangeRow> {
        entries
            .into_iter()
            .map(|entry| {
                let selected = input.selection == Some((list, entry.path.as_str()));
                change_row(entry, list, selected)
            })
            .collect()
    };
    let changes = input.changes;
    ChangesViewModel {
        load: input.load,
        branch: input.branch.unwrap_or_default().to_owned(),
        unstaged: rows(
            ChangeList::Unstaged,
            changes.side(ChangeSide::Unstaged).collect(),
        ),
        staged: rows(
            ChangeList::Staged,
            changes.side(ChangeSide::Staged).collect(),
        ),
        conflicts: rows(ChangeList::Conflicts, changes.conflicted().collect()),
        diff: input.diff.map(|(list, path, diff)| {
            let lines: Vec<_> = diff.lines.iter().map(present_diff_line).collect();
            DiffPane {
                list,
                path: path.to_owned(),
                split: match input.diff_layout {
                    DiffLayout::Unified => Vec::new(),
                    DiffLayout::SideBySide => side_by_side(&lines),
                },
                lines,
                hunk_count: diff.hunks.len(),
                whole_file: list != ChangeList::Conflicts && diff.hunks.is_empty(),
                loading: input.diff_loading,
            }
        }),
        commit_block: input.commit_block,
        can_amend: input.can_amend,
        can_push: input.can_push,
        summary_length: input.summary_length,
        summary_limit: input.summary_limit,
        busy: input.busy,
        draft_block: input.draft_block,
        drafting: input.drafting,
    }
}

/// A row for `entry` in `list`.
fn change_row(entry: &WorkingTreeEntry, list: ChangeList, selected: bool) -> ChangeRow {
    let (dir, name) = split_path(&entry.path);
    let state = match list {
        ChangeList::Unstaged => entry.unstaged,
        ChangeList::Staged => entry.staged,
        ChangeList::Conflicts => EntryState::Unchanged,
    };
    let status = if list == ChangeList::Conflicts {
        ChangeStatus::Conflicted
    } else {
        change_status(state)
    };
    let old_path = match (list, &entry.old_path) {
        (ChangeList::Staged, Some(old_path)) => old_path.clone(),
        _ => String::new(),
    };
    ChangeRow {
        status,
        dir: dir.to_owned(),
        name: name.to_owned(),
        old_path,
        selected,
    }
}

fn change_status(state: EntryState) -> ChangeStatus {
    match state {
        EntryState::Added => ChangeStatus::Added,
        EntryState::Deleted => ChangeStatus::Deleted,
        EntryState::Renamed => ChangeStatus::Renamed,
        EntryState::TypeChanged => ChangeStatus::TypeChanged,
        EntryState::Untracked => ChangeStatus::Untracked,
        EntryState::Modified | EntryState::Unchanged => ChangeStatus::Modified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cherry_git_domain::{DiffLine, DiffLineKind, HunkId};

    fn input<'a>(changes: &'a WorkingTreeChanges) -> ChangesInput<'a> {
        ChangesInput {
            load: ChangesLoad::Ready,
            changes,
            selection: None,
            diff: None,
            diff_loading: false,
            diff_layout: DiffLayout::Unified,
            branch: Some("main"),
            commit_block: CommitBlock::None,
            can_amend: true,
            can_push: true,
            summary_length: 3,
            summary_limit: 72,
            busy: false,
            draft_block: DraftBlock::NoAgent,
            drafting: true,
        }
    }

    fn sample() -> WorkingTreeChanges {
        let mut renamed =
            WorkingTreeEntry::tracked("src/new.rs", EntryState::Renamed, EntryState::Modified);
        renamed.old_path = Some("src/old.rs".into());
        WorkingTreeChanges::new(vec![
            renamed,
            WorkingTreeEntry::untracked("notes.txt"),
            WorkingTreeEntry::tracked("gone", EntryState::Deleted, EntryState::Unchanged),
            WorkingTreeEntry::tracked("link", EntryState::Unchanged, EntryState::TypeChanged),
            WorkingTreeEntry::conflict("both.rs"),
        ])
    }

    #[test]
    fn files_are_listed_per_side_with_their_status() {
        let changes = sample();
        let view = present_changes(&ChangesInput {
            selection: Some((ChangeList::Staged, "src/new.rs")),
            ..input(&changes)
        });
        let statuses = |rows: &[ChangeRow]| -> Vec<(String, ChangeStatus)> {
            rows.iter()
                .map(|row| (format!("{}{}", row.dir, row.name), row.status))
                .collect()
        };
        assert_eq!(
            statuses(&view.unstaged),
            [
                ("src/new.rs".into(), ChangeStatus::Modified),
                ("notes.txt".into(), ChangeStatus::Untracked),
                ("link".into(), ChangeStatus::TypeChanged),
            ]
        );
        assert_eq!(
            statuses(&view.staged),
            [
                ("src/new.rs".into(), ChangeStatus::Renamed),
                ("gone".into(), ChangeStatus::Deleted),
            ]
        );
        assert_eq!(
            statuses(&view.conflicts),
            [("both.rs".into(), ChangeStatus::Conflicted)]
        );
        assert_eq!(view.staged[0].dir, "src/");
        assert_eq!(view.staged[0].old_path, "src/old.rs");
        assert_eq!(view.unstaged[0].old_path, "", "renames are staged");
        assert!(view.staged[0].selected);
        assert!(!view.unstaged[0].selected, "only in the selected list");
        assert_eq!(view.branch, "main");
    }

    #[test]
    fn the_diff_pane_shows_lines_and_whether_hunks_apply() {
        let changes = sample();
        let diff = WorkingDiff {
            lines: vec![
                DiffLine::new(DiffLineKind::Hunk, None, None, "@@ -1 +1 @@"),
                DiffLine::new(DiffLineKind::Added, None, Some(1), "x"),
            ],
            hunks: vec![HunkId {
                header: "@@ -1 +1 @@".into(),
                body: "+x\n".into(),
            }],
        };
        let view = present_changes(&ChangesInput {
            diff: Some((ChangeList::Unstaged, "src/new.rs", &diff)),
            diff_loading: true,
            ..input(&changes)
        });
        let pane = view.diff.expect("pane");
        assert_eq!(pane.path, "src/new.rs");
        assert_eq!(pane.lines.len(), 2);
        assert_eq!(pane.hunk_count, 1);
        assert!(!pane.whole_file);
        assert!(pane.loading);
        assert!(
            pane.split.is_empty(),
            "laid out side by side only on request"
        );
        let view = present_changes(&ChangesInput {
            diff: Some((ChangeList::Unstaged, "src/new.rs", &diff)),
            diff_layout: DiffLayout::SideBySide,
            ..input(&changes)
        });
        assert_eq!(view.diff.expect("pane").split.len(), 2);

        let untracked = WorkingDiff::default();
        let view = present_changes(&ChangesInput {
            diff: Some((ChangeList::Unstaged, "notes.txt", &untracked)),
            ..input(&changes)
        });
        assert!(view.diff.expect("pane").whole_file);
        let view = present_changes(&ChangesInput {
            diff: Some((ChangeList::Conflicts, "both.rs", &untracked)),
            ..input(&changes)
        });
        assert!(!view.diff.expect("pane").whole_file);
    }

    #[test]
    fn detached_head_has_no_branch_and_the_commit_box_is_passed_through() {
        let changes = WorkingTreeChanges::default();
        let view = present_changes(&ChangesInput {
            branch: None,
            commit_block: CommitBlock::NothingStaged,
            can_amend: false,
            can_push: false,
            busy: true,
            ..input(&changes)
        });
        assert_eq!(view.branch, "");
        assert_eq!(view.commit_block, CommitBlock::NothingStaged);
        assert!(view.busy && !view.can_amend && !view.can_push);
        assert_eq!((view.summary_length, view.summary_limit), (3, 72));
        assert_eq!(view.draft_block, DraftBlock::NoAgent);
        assert!(view.drafting);
        assert!(view.unstaged.is_empty() && view.diff.is_none());
    }
}
