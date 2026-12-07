//! The sidebar's file tree: repository files → folder and file rows.
//!
//! Folders come before files, each sorted by name ignoring case. Only the
//! contents of expanded folders are listed; the contents of a folder that
//! is collapsing are listed too, marked hidden, so they can close up before
//! they are removed.

use std::collections::{BTreeMap, BTreeSet};

use cherry_git_domain::FileTreeEntry;

use crate::view_models::FileTreeRow;

/// What the tree is built from.
#[derive(Debug, Clone, Copy)]
pub struct FileTreeInput<'a> {
    /// Every file, sorted by path.
    pub entries: &'a [FileTreeEntry],
    /// Folders (paths) that show their contents.
    pub expanded: &'a BTreeSet<String>,
    /// Folders closing up: their contents are listed hidden.
    pub collapsing: &'a BTreeSet<String>,
    /// The selected row's path.
    pub selected: Option<&'a str>,
}

#[derive(Default)]
struct Folder<'a> {
    /// Sub-folders by (lowercase name, name).
    folders: BTreeMap<(String, &'a str), Folder<'a>>,
    /// Files in this folder.
    files: Vec<&'a FileTreeEntry>,
    /// Changed files anywhere inside.
    changed: usize,
}

impl<'a> Folder<'a> {
    fn insert(&mut self, entry: &'a FileTreeEntry) {
        let changed = usize::from(entry.change.is_some());
        let mut folder = self;
        folder.changed += changed;
        let mut parts = entry.path.split('/').peekable();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                folder.files.push(entry);
                break;
            }
            folder = folder
                .folders
                .entry((part.to_lowercase(), part))
                .or_default();
            folder.changed += changed;
        }
    }
}

/// The visible rows of the tree.
#[must_use]
pub fn present_file_tree(input: &FileTreeInput<'_>) -> Vec<FileTreeRow> {
    let mut root = Folder::default();
    for entry in input.entries {
        root.insert(entry);
    }
    let mut rows = Vec::new();
    emit(&root, "", 0, false, input, &mut rows);
    rows
}

fn emit(
    folder: &Folder<'_>,
    prefix: &str,
    depth: usize,
    hidden: bool,
    input: &FileTreeInput<'_>,
    rows: &mut Vec<FileTreeRow>,
) {
    for ((_, name), child) in &folder.folders {
        let path = if prefix.is_empty() {
            (*name).to_owned()
        } else {
            format!("{prefix}/{name}")
        };
        let expanded = input.expanded.contains(&path);
        let collapsing = input.collapsing.contains(&path);
        rows.push(FileTreeRow {
            name: (*name).to_owned(),
            selected: input.selected == Some(path.as_str()),
            path: path.clone(),
            depth,
            folder: true,
            expanded,
            hidden,
            change: None,
            changed_inside: child.changed,
            cut: false,
            renaming: false,
        });
        if expanded || collapsing {
            emit(child, &path, depth + 1, hidden || !expanded, input, rows);
        }
    }
    let mut files = folder.files.clone();
    files.sort_by_cached_key(|entry| {
        let name = file_name(&entry.path);
        (name.to_lowercase(), name.to_owned())
    });
    for entry in files {
        rows.push(FileTreeRow {
            name: file_name(&entry.path).to_owned(),
            path: entry.path.clone(),
            depth,
            folder: false,
            expanded: false,
            hidden,
            change: entry.change,
            changed_inside: 0,
            selected: input.selected == Some(entry.path.as_str()),
            cut: false,
            renaming: false,
        });
    }
}

/// Marks the rows that are cut (the entries in `cut` and everything inside
/// them) and the row being renamed.
pub fn mark_file_tree_rows(rows: &mut [FileTreeRow], cut: &[String], renaming: Option<&str>) {
    for row in rows {
        row.cut = cut
            .iter()
            .any(|path| cherry_git_domain::is_same_or_inside(&row.path, path));
        row.renaming = renaming == Some(row.path.as_str());
    }
}

/// The remote branch to offer first for a web link: the one named like
/// the checked-out branch `head` (e.g. `origin/feature` for `feature`),
/// else a `main` or `master` branch, else the first.
#[must_use]
pub fn default_remote_branch(branches: &[String], head: Option<&str>) -> usize {
    let named = |wanted: &str| {
        branches.iter().position(|branch| {
            branch
                .split_once('/')
                .is_some_and(|(_, name)| name == wanted)
        })
    };
    head.and_then(named)
        .or_else(|| named("main"))
        .or_else(|| named("master"))
        .unwrap_or(0)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The folder containing `path`, or `None` at the root.
#[must_use]
pub fn parent_folder(path: &str) -> Option<&str> {
    path.rsplit_once('/').map(|(parent, _)| parent)
}

/// Every folder above `path` (for revealing a file).
#[must_use]
pub fn ancestor_folders(path: &str) -> Vec<String> {
    let mut folders = Vec::new();
    let mut current = path;
    while let Some(parent) = parent_folder(current) {
        folders.push(parent.to_owned());
        current = parent;
    }
    folders.reverse();
    folders
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::FileTreeChange;

    use super::*;

    fn entries(paths: &[(&str, Option<FileTreeChange>)]) -> Vec<FileTreeEntry> {
        paths
            .iter()
            .map(|(path, change)| FileTreeEntry {
                path: (*path).to_owned(),
                change: *change,
            })
            .collect()
    }

    fn set(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    fn summary(rows: &[FileTreeRow]) -> Vec<String> {
        rows.iter()
            .map(|row| {
                format!(
                    "{}{}{}{}",
                    "  ".repeat(row.depth),
                    row.name,
                    if row.folder { "/" } else { "" },
                    if row.hidden { " (hidden)" } else { "" }
                )
            })
            .collect()
    }

    #[test]
    fn folders_come_first_and_names_sort_ignoring_case() {
        let files = entries(&[
            ("b.txt", None),
            ("Src/main.rs", None),
            ("a.txt", None),
            ("docs/x.md", None),
            ("C.txt", None),
        ]);
        let rows = present_file_tree(&FileTreeInput {
            entries: &files,
            expanded: &BTreeSet::new(),
            collapsing: &BTreeSet::new(),
            selected: None,
        });
        assert_eq!(
            summary(&rows),
            vec!["docs/", "Src/", "a.txt", "b.txt", "C.txt"]
        );
    }

    #[test]
    fn expanded_folders_show_their_contents() {
        let files = entries(&[("src/ui/app.rs", None), ("src/lib.rs", None)]);
        let rows = present_file_tree(&FileTreeInput {
            entries: &files,
            expanded: &set(&["src", "src/ui"]),
            collapsing: &BTreeSet::new(),
            selected: Some("src/lib.rs"),
        });
        assert_eq!(
            summary(&rows),
            vec!["src/", "  ui/", "    app.rs", "  lib.rs"]
        );
        assert_eq!(rows[1].path, "src/ui");
        assert!(rows[0].expanded);
        assert!(rows[3].selected);
        assert!(!rows[0].selected);
    }

    #[test]
    fn collapsing_folders_list_their_contents_hidden() {
        let files = entries(&[("src/ui/app.rs", None), ("src/lib.rs", None)]);
        let rows = present_file_tree(&FileTreeInput {
            entries: &files,
            // `src/ui` stays expanded inside the collapsing `src`.
            expanded: &set(&["src/ui"]),
            collapsing: &set(&["src"]),
            selected: None,
        });
        assert_eq!(
            summary(&rows),
            vec![
                "src/",
                "  ui/ (hidden)",
                "    app.rs (hidden)",
                "  lib.rs (hidden)"
            ]
        );
        assert!(!rows[0].expanded);
    }

    #[test]
    fn folders_count_changed_files_inside() {
        let files = entries(&[
            ("src/a.rs", Some(FileTreeChange::Modified)),
            ("src/deep/b.rs", Some(FileTreeChange::Untracked)),
            ("src/c.rs", None),
            ("top.rs", Some(FileTreeChange::Added)),
        ]);
        let rows = present_file_tree(&FileTreeInput {
            entries: &files,
            expanded: &set(&["src"]),
            collapsing: &BTreeSet::new(),
            selected: None,
        });
        let src = &rows[0];
        assert_eq!(src.changed_inside, 2);
        let deep = rows.iter().find(|row| row.path == "src/deep").unwrap();
        assert_eq!(deep.changed_inside, 1);
        let a = rows.iter().find(|row| row.path == "src/a.rs").unwrap();
        assert_eq!(a.change, Some(FileTreeChange::Modified));
    }

    #[test]
    fn empty_input_has_no_rows() {
        let rows = present_file_tree(&FileTreeInput {
            entries: &[],
            expanded: &BTreeSet::new(),
            collapsing: &BTreeSet::new(),
            selected: None,
        });
        assert!(rows.is_empty());
    }

    #[test]
    fn cut_entries_and_their_contents_and_the_renamed_row_are_marked() {
        let mut rows = present_file_tree(&FileTreeInput {
            entries: &entries(&[("src/a.rs", None), ("srcs/b.rs", None), ("c.txt", None)]),
            expanded: &set(&["src", "srcs"]),
            collapsing: &BTreeSet::new(),
            selected: None,
        });
        mark_file_tree_rows(&mut rows, &["src".to_owned()], Some("c.txt"));
        let marked = |path: &str| {
            let row = rows.iter().find(|row| row.path == path).unwrap();
            (row.cut, row.renaming)
        };
        assert_eq!(marked("src"), (true, false));
        assert_eq!(marked("src/a.rs"), (true, false));
        assert_eq!(marked("srcs/b.rs"), (false, false));
        assert_eq!(marked("c.txt"), (false, true));
        mark_file_tree_rows(&mut rows, &[], None);
        assert!(rows.iter().all(|row| !row.cut && !row.renaming));
    }

    #[test]
    fn the_remote_branch_named_like_the_checked_out_one_is_offered_first() {
        let branches = set(&["origin/dev", "origin/feature/x", "origin/main", "up/master"])
            .into_iter()
            .collect::<Vec<_>>();
        assert_eq!(default_remote_branch(&branches, Some("feature/x")), 1);
        assert_eq!(default_remote_branch(&branches, Some("other")), 2);
        assert_eq!(default_remote_branch(&branches, None), 2);
        let others = vec!["up/master".to_owned(), "up/dev".to_owned()];
        assert_eq!(default_remote_branch(&others, None), 0);
        assert_eq!(default_remote_branch(&["a/b".to_owned()], None), 0);
    }

    #[test]
    fn ancestors_are_listed_from_the_root() {
        assert_eq!(ancestor_folders("a/b/c.txt"), vec!["a", "a/b"]);
        assert!(ancestor_folders("c.txt").is_empty());
        assert_eq!(parent_folder("a/b"), Some("a"));
        assert_eq!(parent_folder("a"), None);
    }
}
