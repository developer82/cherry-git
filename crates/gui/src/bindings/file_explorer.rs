//! Sidebar file tree view model → the Slint `FileExplorerBridge` global.

use std::rc::Rc;

use cherry_git_domain::{EntryNameProblem, FileTreeChange};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use super::main_area::slint_int;
use crate::ui::{
    DropdownItem, FileExplorerBridge, FileNameProblem, FileTreeAction as SlintAction,
    FileTreeChangeKind, FileTreeLoad as SlintLoad, FileTreeRowData, MainWindow,
};
use crate::view_models::{FileExplorerViewModel, FileTreeAction, FileTreeLoad, FileTreeRow};

/// Shows `view` on the sidebar's file tree. Must be called on the Slint event
/// loop thread.
pub(crate) fn apply_file_explorer(window: &MainWindow, view: &FileExplorerViewModel) {
    let bridge = window.global::<FileExplorerBridge>();
    bridge.set_shown(view.shown);
    bridge.set_load(match view.load {
        FileTreeLoad::Idle => SlintLoad::Idle,
        FileTreeLoad::Loading => SlintLoad::Loading,
        FileTreeLoad::Ready => SlintLoad::Ready,
        FileTreeLoad::Empty => SlintLoad::Empty,
        FileTreeLoad::Failed => SlintLoad::Failed,
    });
    bridge.set_file_count(slint_int(view.file_count));
    bridge.set_changed_count(slint_int(view.changed_count));
    let next: Vec<FileTreeRowData> = view.rows.iter().map(row_data).collect();
    let current = bridge.get_rows();
    if let Some(rows) = current.as_any().downcast_ref::<VecModel<FileTreeRowData>>() {
        splice_rows(rows, &next);
    } else {
        bridge.set_rows(ModelRc::from(Rc::new(VecModel::from(next))));
    }
    bridge.set_selected_index(view.selected_index.map_or(-1, slint_int));
    bridge.set_can_paste(view.can_paste);
    bridge.set_renaming(view.renaming);
    bridge.set_has_remote_branches(view.has_remote_branches);
    bridge.set_has_remote(view.has_remote);
    bridge.set_has_commits(view.has_commits);
    match &view.remote_url_dialog {
        Some(dialog) => {
            bridge.set_remote_url_file(dialog.path.as_str().into());
            let items: Vec<DropdownItem> = dialog
                .branches
                .iter()
                .map(|branch| DropdownItem {
                    label: branch.as_str().into(),
                    enabled: true,
                })
                .collect();
            bridge.set_remote_url_branches(ModelRc::from(Rc::new(VecModel::from(items))));
            if !bridge.get_remote_url_open() {
                bridge.set_remote_url_branch_index(slint_int(dialog.selected));
            }
            bridge.set_remote_url_open(true);
        }
        None => bridge.set_remote_url_open(false),
    }
    bridge.set_rename_problem(name_problem(view.rename_problem));
}

/// The Rust command for a Slint context menu item.
pub(crate) fn file_tree_action(action: SlintAction) -> FileTreeAction {
    match action {
        SlintAction::Open => FileTreeAction::Open,
        SlintAction::Cut => FileTreeAction::Cut,
        SlintAction::Copy => FileTreeAction::Copy,
        SlintAction::Paste => FileTreeAction::Paste,
        SlintAction::CopyPath => FileTreeAction::CopyPath,
        SlintAction::CopyRelativePath => FileTreeAction::CopyRelativePath,
        SlintAction::CopyRemoteUrl => FileTreeAction::CopyRemoteUrl,
        SlintAction::CopyRemoteUrlFrom => FileTreeAction::CopyRemoteUrlFrom,
        SlintAction::Rename => FileTreeAction::Rename,
        SlintAction::Delete => FileTreeAction::Delete,
        SlintAction::Reveal => FileTreeAction::Reveal,
        SlintAction::Discard => FileTreeAction::Discard,
        SlintAction::AddContext => FileTreeAction::AddContext,
        SlintAction::OpenChangesPrevious => FileTreeAction::OpenChangesPrevious,
        SlintAction::OpenChangesRevision => FileTreeAction::OpenChangesRevision,
        SlintAction::OpenChangesRef => FileTreeAction::OpenChangesRef,
        SlintAction::FileHistory => FileTreeAction::FileHistory,
        SlintAction::Timeline => FileTreeAction::Timeline,
        SlintAction::OpenRemote => FileTreeAction::OpenRemote,
        SlintAction::OpenRemoteFrom => FileTreeAction::OpenRemoteFrom,
        SlintAction::OpenRemoteCommit => FileTreeAction::OpenRemoteCommit,
    }
}

fn name_problem(problem: Option<EntryNameProblem>) -> FileNameProblem {
    match problem {
        None => FileNameProblem::None,
        Some(EntryNameProblem::Empty) => FileNameProblem::Empty,
        Some(EntryNameProblem::InvalidCharacter) => FileNameProblem::InvalidCharacter,
        Some(EntryNameProblem::Reserved) => FileNameProblem::Reserved,
        Some(EntryNameProblem::Taken) => FileNameProblem::Taken,
    }
}

/// Updates `rows` to `next` keeping the row views of the unchanged start
/// and end (matched by path), so expanding inserts rows and collapsing
/// removes them instead of rebuilding the list.
fn splice_rows(rows: &VecModel<FileTreeRowData>, next: &[FileTreeRowData]) {
    let old_len = rows.row_count();
    let shorter = old_len.min(next.len());
    let same = |old: usize, new: usize| {
        rows.row_data(old)
            .is_some_and(|row| row.path == next[new].path && row.folder == next[new].folder)
    };
    let prefix = (0..shorter).take_while(|&index| same(index, index)).count();
    let suffix = (0..shorter - prefix)
        .take_while(|&back| same(old_len - 1 - back, next.len() - 1 - back))
        .count();
    for index in (0..prefix).chain(next.len() - suffix..next.len()) {
        let old = if index < prefix {
            index
        } else {
            index + old_len - next.len()
        };
        if rows.row_data(old).as_ref() != Some(&next[index]) {
            rows.set_row_data(old, next[index].clone());
        }
    }
    for _ in prefix..old_len - suffix {
        rows.remove(prefix);
    }
    for (offset, row) in next[prefix..next.len() - suffix].iter().enumerate() {
        rows.insert(prefix + offset, row.clone());
    }
}

fn row_data(row: &FileTreeRow) -> FileTreeRowData {
    FileTreeRowData {
        name: row.name.as_str().into(),
        path: row.path.as_str().into(),
        depth: slint_int(row.depth),
        folder: row.folder,
        expanded: row.expanded,
        hidden: row.hidden,
        change: change_kind(row.change),
        changed_inside: slint_int(row.changed_inside),
        selected: row.selected,
        cut: row.cut,
        renaming: row.renaming,
    }
}

fn change_kind(change: Option<FileTreeChange>) -> FileTreeChangeKind {
    match change {
        None => FileTreeChangeKind::None,
        Some(FileTreeChange::Added) => FileTreeChangeKind::Added,
        Some(FileTreeChange::Modified) => FileTreeChangeKind::Modified,
        Some(FileTreeChange::Deleted) => FileTreeChangeKind::Deleted,
        Some(FileTreeChange::Renamed) => FileTreeChangeKind::Renamed,
        Some(FileTreeChange::Untracked) => FileTreeChangeKind::Untracked,
        Some(FileTreeChange::Conflicted) => FileTreeChangeKind::Conflicted,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(path: &str) -> FileTreeRowData {
        FileTreeRowData {
            path: path.into(),
            name: path.into(),
            ..FileTreeRowData::default()
        }
    }

    fn paths(rows: &VecModel<FileTreeRowData>) -> Vec<String> {
        rows.iter().map(|row| row.path.to_string()).collect()
    }

    #[test]
    fn expanding_inserts_and_collapsing_removes_in_the_middle() {
        let rows = VecModel::from(vec![row("a"), row("b"), row("c")]);
        splice_rows(
            &rows,
            &[row("a"), row("a/x"), row("a/y"), row("b"), row("c")],
        );
        assert_eq!(paths(&rows), ["a", "a/x", "a/y", "b", "c"]);
        splice_rows(&rows, &[row("a"), row("b"), row("c")]);
        assert_eq!(paths(&rows), ["a", "b", "c"]);
    }

    #[test]
    fn changed_rows_are_updated_in_place() {
        let rows = VecModel::from(vec![row("a"), row("b")]);
        let mut selected = row("b");
        selected.selected = true;
        splice_rows(&rows, &[row("a"), selected]);
        assert!(rows.row_data(1).unwrap().selected);
        splice_rows(&rows, &[]);
        assert_eq!(rows.row_count(), 0);
        splice_rows(&rows, &[row("z")]);
        assert_eq!(paths(&rows), ["z"]);
    }

    #[test]
    fn every_menu_action_maps_to_a_command() {
        for (slint, action) in [
            (SlintAction::Open, FileTreeAction::Open),
            (SlintAction::Cut, FileTreeAction::Cut),
            (SlintAction::Copy, FileTreeAction::Copy),
            (SlintAction::Paste, FileTreeAction::Paste),
            (SlintAction::CopyPath, FileTreeAction::CopyPath),
            (
                SlintAction::CopyRelativePath,
                FileTreeAction::CopyRelativePath,
            ),
            (SlintAction::CopyRemoteUrl, FileTreeAction::CopyRemoteUrl),
            (
                SlintAction::CopyRemoteUrlFrom,
                FileTreeAction::CopyRemoteUrlFrom,
            ),
            (SlintAction::Rename, FileTreeAction::Rename),
            (SlintAction::Delete, FileTreeAction::Delete),
            (SlintAction::Reveal, FileTreeAction::Reveal),
            (SlintAction::Discard, FileTreeAction::Discard),
            (SlintAction::AddContext, FileTreeAction::AddContext),
        ] {
            assert_eq!(file_tree_action(slint), action);
        }
    }

    #[test]
    fn every_name_problem_has_a_slint_value() {
        assert_eq!(name_problem(None), FileNameProblem::None);
        for (problem, slint) in [
            (EntryNameProblem::Empty, FileNameProblem::Empty),
            (
                EntryNameProblem::InvalidCharacter,
                FileNameProblem::InvalidCharacter,
            ),
            (EntryNameProblem::Reserved, FileNameProblem::Reserved),
            (EntryNameProblem::Taken, FileNameProblem::Taken),
        ] {
            assert_eq!(name_problem(Some(problem)), slint);
        }
    }

    #[test]
    fn every_change_has_a_kind() {
        assert_eq!(change_kind(None), FileTreeChangeKind::None);
        for (change, kind) in [
            (FileTreeChange::Added, FileTreeChangeKind::Added),
            (FileTreeChange::Modified, FileTreeChangeKind::Modified),
            (FileTreeChange::Deleted, FileTreeChangeKind::Deleted),
            (FileTreeChange::Renamed, FileTreeChangeKind::Renamed),
            (FileTreeChange::Untracked, FileTreeChangeKind::Untracked),
            (FileTreeChange::Conflicted, FileTreeChangeKind::Conflicted),
        ] {
            assert_eq!(change_kind(Some(change)), kind);
        }
    }
}
