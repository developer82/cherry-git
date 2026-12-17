//! Changes screen view model → `ChangesBridge` properties, and Slint
//! values back into view-model types.

use slint::{ComponentHandle, ModelRc, SharedString};

use super::main_area::{
    diff_line, model, slint_int, split_diff_row, sync_in_place, update_in_place,
};
use crate::presenters::diff_columns;
use crate::ui::{
    ActiveView, ChangeListKind, ChangeRowData, ChangeStatus as SlintChangeStatus, ChangesBridge,
    ChangesData, ChangesLoad as SlintChangesLoad, CommitBlock as SlintCommitBlock,
    CommitKind as SlintCommitKind, DiffLineData, DraftBlock as SlintDraftBlock, HunkActionKind,
    MainWindow,
};
use crate::view_models::{
    ChangeList, ChangeRow, ChangeStatus, ChangesLoad, ChangesViewModel, CommitBlock, CommitKind,
    DiffLine, DraftBlock, WorkspaceKind,
};
use cherry_git_domain::HunkAction;

/// Shows `view` on the Changes screen. Must be called on the Slint event
/// loop thread.
pub(crate) fn apply_changes(window: &MainWindow, view: &ChangesViewModel) {
    let bridge = window.global::<ChangesBridge>();
    bridge.set_data(changes_data(view));
    // Rows are updated in place when their number stays, so their views
    // (and hover and selection animations) are kept.
    bridge.set_unstaged(update_in_place(
        bridge.get_unstaged(),
        model(&view.unstaged, change_row),
    ));
    bridge.set_staged(update_in_place(
        bridge.get_staged(),
        model(&view.staged, change_row),
    ));
    bridge.set_conflicts(update_in_place(
        bridge.get_conflicts(),
        model(&view.conflicts, change_row),
    ));
    let lines = view
        .diff
        .as_ref()
        .map(|pane| diff_lines(&pane.lines, pane.hunk_count))
        .unwrap_or_default();
    // Kept and updated in place: reading the same diff again (e.g. after a
    // fetch) must not rebuild the shown lines, which flickers.
    bridge.set_diff(sync_in_place(
        bridge.get_diff(),
        ModelRc::from(std::rc::Rc::new(slint::VecModel::from(lines))),
    ));
    let split: Vec<_> = view
        .diff
        .as_ref()
        .map(|pane| {
            pane.split
                .iter()
                .map(|row| split_diff_row(row, pane.hunk_count))
                .collect()
        })
        .unwrap_or_default();
    bridge.set_split_diff(sync_in_place(
        bridge.get_split_diff(),
        ModelRc::from(std::rc::Rc::new(slint::VecModel::from(split))),
    ));
    bridge.set_diff_columns(
        view.diff
            .as_ref()
            .map_or(0, |pane| slint_int(diff_columns(&pane.lines))),
    );
}

/// Shows the commit message `text` (when Rust changed it, e.g. amend).
pub(crate) fn apply_commit_message(window: &MainWindow, text: &str) {
    let bridge = window.global::<ChangesBridge>();
    if bridge.get_message() != text {
        bridge.set_message(SharedString::from(text));
    }
}

/// Shows the `view` workspace screen in the main content.
pub(crate) fn apply_active_view(window: &MainWindow, view: WorkspaceKind) {
    window
        .global::<ChangesBridge>()
        .set_active_view(match view {
            WorkspaceKind::Dashboard => ActiveView::Dashboard,
            WorkspaceKind::Readme => ActiveView::Readme,
            WorkspaceKind::Changes => ActiveView::Changes,
            WorkspaceKind::History => ActiveView::History,
            WorkspaceKind::Welcome => ActiveView::Welcome,
        });
}

/// The screen a Slint `ActiveView` names.
pub(crate) fn active_view_from_slint(view: ActiveView) -> WorkspaceKind {
    match view {
        ActiveView::Dashboard => WorkspaceKind::Dashboard,
        ActiveView::Readme => WorkspaceKind::Readme,
        ActiveView::Changes => WorkspaceKind::Changes,
        ActiveView::History => WorkspaceKind::History,
        ActiveView::Welcome => WorkspaceKind::Welcome,
    }
}

/// The list a Slint `ChangeListKind` names.
pub(crate) fn change_list_from_slint(list: ChangeListKind) -> ChangeList {
    match list {
        ChangeListKind::Unstaged => ChangeList::Unstaged,
        ChangeListKind::Staged => ChangeList::Staged,
        ChangeListKind::Conflicts => ChangeList::Conflicts,
    }
}

/// The commit a Slint `CommitKind` names.
pub(crate) fn commit_kind_from_slint(kind: SlintCommitKind) -> CommitKind {
    match kind {
        SlintCommitKind::Commit => CommitKind::Commit,
        SlintCommitKind::Amend => CommitKind::Amend,
        SlintCommitKind::Push => CommitKind::Push,
        SlintCommitKind::Sync => CommitKind::Sync,
    }
}

/// The hunk action a Slint `HunkActionKind` names.
pub(crate) fn hunk_action_from_slint(action: HunkActionKind) -> HunkAction {
    match action {
        HunkActionKind::Stage => HunkAction::Stage,
        HunkActionKind::Unstage => HunkAction::Unstage,
        HunkActionKind::Discard => HunkAction::Discard,
    }
}

fn list_kind(list: ChangeList) -> ChangeListKind {
    match list {
        ChangeList::Unstaged => ChangeListKind::Unstaged,
        ChangeList::Staged => ChangeListKind::Staged,
        ChangeList::Conflicts => ChangeListKind::Conflicts,
    }
}

fn changes_data(view: &ChangesViewModel) -> ChangesData {
    let diff = view.diff.as_ref();
    ChangesData {
        load: match view.load {
            ChangesLoad::Loading => SlintChangesLoad::Loading,
            ChangesLoad::Ready => SlintChangesLoad::Ready,
            ChangesLoad::Failed => SlintChangesLoad::Failed,
        },
        branch: view.branch.as_str().into(),
        staged_count: slint_int(view.staged.len()),
        has_diff: diff.is_some(),
        diff_list: diff.map_or(ChangeListKind::Unstaged, |pane| list_kind(pane.list)),
        diff_path: diff
            .map(|pane| pane.path.as_str())
            .unwrap_or_default()
            .into(),
        diff_whole_file: diff.is_some_and(|pane| pane.whole_file),
        diff_loading: diff.is_some_and(|pane| pane.loading),
        commit_block: match view.commit_block {
            CommitBlock::None => SlintCommitBlock::None,
            CommitBlock::EmptyMessage => SlintCommitBlock::EmptyMessage,
            CommitBlock::NothingStaged => SlintCommitBlock::NothingStaged,
            CommitBlock::Conflicts => SlintCommitBlock::Conflicts,
            CommitBlock::Busy => SlintCommitBlock::Busy,
        },
        can_amend: view.can_amend,
        can_push: view.can_push,
        summary_length: slint_int(view.summary_length),
        summary_limit: slint_int(view.summary_limit),
        busy: view.busy,
        draft_block: match view.draft_block {
            DraftBlock::None => SlintDraftBlock::None,
            DraftBlock::NoAgent => SlintDraftBlock::NoAgent,
            DraftBlock::NoChanges => SlintDraftBlock::NoChanges,
            DraftBlock::Busy => SlintDraftBlock::Busy,
        },
        drafting: view.drafting,
    }
}

fn change_row(row: &ChangeRow) -> ChangeRowData {
    ChangeRowData {
        status: match row.status {
            ChangeStatus::Modified => SlintChangeStatus::Modified,
            ChangeStatus::Added => SlintChangeStatus::Added,
            ChangeStatus::Deleted => SlintChangeStatus::Deleted,
            ChangeStatus::Renamed => SlintChangeStatus::Renamed,
            ChangeStatus::TypeChanged => SlintChangeStatus::TypeChanged,
            ChangeStatus::Untracked => SlintChangeStatus::Untracked,
            ChangeStatus::Conflicted => SlintChangeStatus::Conflicted,
        },
        dir: row.dir.as_str().into(),
        name: row.name.as_str().into(),
        old_path: row.old_path.as_str().into(),
        selected: row.selected,
    }
}

/// Diff lines with the first `hunk_count` hunk headers numbered for their
/// buttons (later ones, cut off by the line limit, get none).
fn diff_lines(lines: &[DiffLine], hunk_count: usize) -> Vec<DiffLineData> {
    let mut hunk = 0usize;
    lines
        .iter()
        .map(|line| {
            let index = if line.kind == crate::view_models::DiffLineKind::Hunk {
                let index = if hunk < hunk_count {
                    slint_int(hunk)
                } else {
                    -1
                };
                hunk += 1;
                index
            } else {
                -1
            };
            diff_line(line, index)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_models::{DiffLineKind, DiffPane};

    fn line(kind: DiffLineKind) -> DiffLine {
        DiffLine {
            kind,
            old_line: None,
            new_line: None,
            text: String::new(),
            trailing_whitespace: false,
        }
    }

    #[test]
    fn only_complete_hunks_get_an_index() {
        let lines = [
            line(DiffLineKind::Hunk),
            line(DiffLineKind::Added),
            line(DiffLineKind::Hunk),
            line(DiffLineKind::Hunk),
        ];
        let indexes: Vec<i32> = diff_lines(&lines, 2)
            .iter()
            .map(|line| line.hunk_index)
            .collect();
        assert_eq!(indexes, [0, -1, 1, -1]);
    }

    #[test]
    fn changes_data_describes_the_diff_and_commit_box() {
        let view = ChangesViewModel {
            load: ChangesLoad::Ready,
            branch: "main".into(),
            staged: vec![ChangeRow {
                status: ChangeStatus::Added,
                dir: String::new(),
                name: "a".into(),
                old_path: String::new(),
                selected: true,
            }],
            diff: Some(DiffPane {
                list: ChangeList::Staged,
                path: "a".into(),
                lines: vec![],
                hunk_count: 0,
                whole_file: true,
                loading: false,
                split: Vec::new(),
            }),
            commit_block: CommitBlock::EmptyMessage,
            summary_limit: 72,
            ..ChangesViewModel::default()
        };
        let data = changes_data(&view);
        assert_eq!(data.load, SlintChangesLoad::Ready);
        assert_eq!(data.staged_count, 1);
        assert!(data.has_diff && data.diff_whole_file && !data.diff_loading);
        assert_eq!(data.diff_list, ChangeListKind::Staged);
        assert_eq!(data.diff_path, "a");
        assert_eq!(data.commit_block, SlintCommitBlock::EmptyMessage);
        assert_eq!(data.summary_limit, 72);
        assert_eq!(data.draft_block, SlintDraftBlock::None);
        for (block, slint) in [
            (DraftBlock::NoAgent, SlintDraftBlock::NoAgent),
            (DraftBlock::NoChanges, SlintDraftBlock::NoChanges),
            (DraftBlock::Busy, SlintDraftBlock::Busy),
        ] {
            let data = changes_data(&ChangesViewModel {
                draft_block: block,
                drafting: true,
                ..ChangesViewModel::default()
            });
            assert_eq!(data.draft_block, slint);
            assert!(data.drafting);
        }
        let empty = changes_data(&ChangesViewModel::default());
        assert!(!empty.has_diff);
        assert_eq!(empty.load, SlintChangesLoad::Loading);
    }

    #[test]
    fn slint_values_map_back() {
        assert_eq!(
            change_list_from_slint(ChangeListKind::Conflicts),
            ChangeList::Conflicts
        );
        assert_eq!(
            hunk_action_from_slint(HunkActionKind::Discard),
            HunkAction::Discard
        );
        assert_eq!(
            active_view_from_slint(ActiveView::Changes),
            WorkspaceKind::Changes
        );
        assert_eq!(
            active_view_from_slint(ActiveView::Dashboard),
            WorkspaceKind::Dashboard
        );
        assert_eq!(
            active_view_from_slint(ActiveView::Readme),
            WorkspaceKind::Readme
        );
        assert_eq!(
            active_view_from_slint(ActiveView::Welcome),
            WorkspaceKind::Welcome
        );
        for (slint, kind) in [
            (SlintCommitKind::Commit, CommitKind::Commit),
            (SlintCommitKind::Amend, CommitKind::Amend),
            (SlintCommitKind::Push, CommitKind::Push),
            (SlintCommitKind::Sync, CommitKind::Sync),
        ] {
            assert_eq!(commit_kind_from_slint(slint), kind);
        }
        for list in [
            ChangeList::Unstaged,
            ChangeList::Staged,
            ChangeList::Conflicts,
        ] {
            assert_eq!(change_list_from_slint(list_kind(list)), list);
        }
    }
}
