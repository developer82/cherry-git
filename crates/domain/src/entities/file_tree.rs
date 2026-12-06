//! The files of a working tree (tracked and untracked, not ignored), each
//! with the kind of uncommitted change it has, for the Files screen.

use std::collections::BTreeMap;

use crate::entities::working_tree::{EntryState, WorkingTreeChanges, WorkingTreeEntry};

/// The uncommitted change of one file in the file tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileTreeChange {
    /// The file is new in the index (or added with intent-to-add).
    Added,
    /// The file's content (or type) changed.
    Modified,
    /// The file was deleted (it may still be listed by the index).
    Deleted,
    /// The file was renamed in the index (listed under its new path).
    Renamed,
    /// The file is not tracked.
    Untracked,
    /// The file has unresolved merge conflicts.
    Conflicted,
}

impl FileTreeChange {
    /// The change shown for `entry`: conflicts first, then the working
    /// tree side (what the user sees on disk), then the staged side.
    #[must_use]
    pub fn of(entry: &WorkingTreeEntry) -> Option<Self> {
        if entry.conflicted {
            return Some(Self::Conflicted);
        }
        let state = if entry.unstaged.is_changed() {
            entry.unstaged
        } else {
            entry.staged
        };
        Some(match state {
            EntryState::Unchanged => return None,
            EntryState::Added => Self::Added,
            EntryState::Modified | EntryState::TypeChanged => Self::Modified,
            EntryState::Deleted => Self::Deleted,
            EntryState::Renamed => Self::Renamed,
            EntryState::Untracked => Self::Untracked,
        })
    }
}

/// One file of the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileTreeEntry {
    /// Path relative to the repository root, with `/` separators.
    pub path: String,
    /// Its uncommitted change, if any.
    pub change: Option<FileTreeChange>,
}

/// Joins the listed `paths` with the uncommitted `changes`: every listed
/// file once, plus changed files the listing does not have (a deletion
/// staged in the index), sorted by path.
#[must_use]
pub fn annotate_files(paths: Vec<String>, changes: &WorkingTreeChanges) -> Vec<FileTreeEntry> {
    let mut files: BTreeMap<String, Option<FileTreeChange>> =
        paths.into_iter().map(|path| (path, None)).collect();
    for entry in &changes.entries {
        if let Some(change) = FileTreeChange::of(entry) {
            files.insert(entry.path.clone(), Some(change));
        }
    }
    files
        .into_iter()
        .filter(|(path, _)| !path.is_empty())
        .map(|(path, change)| FileTreeEntry { path, change })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn changes(entries: Vec<WorkingTreeEntry>) -> WorkingTreeChanges {
        WorkingTreeChanges::new(entries)
    }

    #[test]
    fn unchanged_files_have_no_change() {
        let files = annotate_files(vec!["b.rs".into(), "a.rs".into()], &changes(vec![]));
        assert_eq!(
            files,
            vec![
                FileTreeEntry {
                    path: "a.rs".into(),
                    change: None
                },
                FileTreeEntry {
                    path: "b.rs".into(),
                    change: None
                },
            ]
        );
    }

    #[test]
    fn working_tree_side_wins_over_staged_side() {
        let entry = WorkingTreeEntry::tracked("a.rs", EntryState::Added, EntryState::Modified);
        assert_eq!(FileTreeChange::of(&entry), Some(FileTreeChange::Modified));
        let staged_only =
            WorkingTreeEntry::tracked("a.rs", EntryState::Renamed, EntryState::Unchanged);
        assert_eq!(
            FileTreeChange::of(&staged_only),
            Some(FileTreeChange::Renamed)
        );
    }

    #[test]
    fn every_entry_state_maps_to_a_change() {
        let cases = [
            (EntryState::Added, FileTreeChange::Added),
            (EntryState::Modified, FileTreeChange::Modified),
            (EntryState::TypeChanged, FileTreeChange::Modified),
            (EntryState::Deleted, FileTreeChange::Deleted),
            (EntryState::Untracked, FileTreeChange::Untracked),
        ];
        for (state, change) in cases {
            let entry = WorkingTreeEntry::tracked("f", EntryState::Unchanged, state);
            assert_eq!(FileTreeChange::of(&entry), Some(change), "{state:?}");
        }
        let clean = WorkingTreeEntry::tracked("f", EntryState::Unchanged, EntryState::Unchanged);
        assert_eq!(FileTreeChange::of(&clean), None);
    }

    #[test]
    fn conflicts_win() {
        assert_eq!(
            FileTreeChange::of(&WorkingTreeEntry::conflict("a")),
            Some(FileTreeChange::Conflicted)
        );
    }

    #[test]
    fn changed_files_missing_from_the_listing_are_added() {
        let files = annotate_files(
            vec!["kept.rs".into(), "new.txt".into()],
            &changes(vec![
                WorkingTreeEntry::untracked("new.txt"),
                WorkingTreeEntry::tracked("gone.rs", EntryState::Deleted, EntryState::Unchanged),
            ]),
        );
        let summary: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.change)).collect();
        assert_eq!(
            summary,
            vec![
                ("gone.rs", Some(FileTreeChange::Deleted)),
                ("kept.rs", None),
                ("new.txt", Some(FileTreeChange::Untracked)),
            ]
        );
    }

    #[test]
    fn duplicate_and_empty_paths_are_dropped() {
        let files = annotate_files(
            vec!["a".into(), "a".into(), String::new()],
            &changes(vec![]),
        );
        assert_eq!(files.len(), 1);
    }
}
