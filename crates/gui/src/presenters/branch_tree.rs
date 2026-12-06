//! The Branches and Remotes sections: local and remote-tracking branches
//! listed flat or, split at `/`, as nested folders (`feature/help` shows as
//! `help` in folder `feature`; `origin/feature/help` as `help` in folder
//! `feature` in folder `origin`). Both follow the same layout setting.
//!
//! Folders come from the branch names only; nothing about them is stored.
//! Rows inside a collapsed folder are kept but marked hidden, so the
//! sidebar can animate them closed and the row order stays stable.

use std::collections::{BTreeMap, BTreeSet};

use cherry_git_domain::{AheadBehind, BranchLayout, LocalBranch, RemoteBranch, UpstreamState};

use crate::view_models::{SidebarItem, SidebarItemKind, SidebarTint, SyncAge, WorkingChanges};

/// What a row of the Branches or Remotes section shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchRow {
    /// A folder, by its full path (e.g. `feature/ui` or `origin/feature`).
    Folder(String),
    /// The branch at this index of the repository's local branches
    /// (Branches) or remote-tracking branches (Remotes).
    Branch(usize),
}

/// The rows of a Branches or Remotes section and what each one is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BranchTree {
    /// Rows in display order.
    pub items: Vec<SidebarItem>,
    /// What each row of `items` is.
    pub rows: Vec<BranchRow>,
}

/// What the Branches section shows.
#[derive(Debug, Clone, Copy)]
pub struct BranchTreeInput<'a> {
    /// The repository's local branches.
    pub branches: &'a [LocalBranch],
    /// The checked-out branch, if any.
    pub head: Option<&'a str>,
    /// The branch to highlight, if any.
    pub selected: Option<&'a str>,
    /// Flat list or folders.
    pub layout: BranchLayout,
    /// Folders (full paths) that show their contents.
    pub expanded: &'a BTreeSet<String>,
    /// Uncommitted changes, shown on the checked-out branch's row; `None`
    /// for a clean working tree.
    pub working_changes: Option<WorkingChanges>,
}

/// What the Remotes section shows.
#[derive(Debug, Clone, Copy)]
pub struct RemoteTreeInput<'a> {
    /// The repository's remote-tracking branches (e.g. `origin/main`).
    pub branches: &'a [RemoteBranch],
    /// The remote-tracking branch to highlight, if any.
    pub selected: Option<&'a str>,
    /// Flat list or folders (the same setting as local branches).
    pub layout: BranchLayout,
    /// Folders (full paths, e.g. `origin/feature`) that show their contents.
    pub expanded: &'a BTreeSet<String>,
}

/// Lays out the local branches as `input.layout` says.
#[must_use]
pub fn present_branch_tree(input: &BranchTreeInput<'_>) -> BranchTree {
    lay_out(
        input.branches.iter().map(|branch| branch.name.as_str()),
        input.layout,
        input.expanded,
        &|index, label, depth, hidden| branch_item(input, index, label, depth, hidden),
    )
}

/// Lays out the remote-tracking branches as `input.layout` says; in folders
/// each remote is the outermost folder.
#[must_use]
pub fn present_remote_tree(input: &RemoteTreeInput<'_>) -> BranchTree {
    lay_out(
        input.branches.iter().map(|branch| branch.name.as_str()),
        input.layout,
        input.expanded,
        &|index, label, depth, hidden| SidebarItem {
            kind: SidebarItemKind::Remote,
            tint: SidebarTint::Muted,
            label,
            meta: String::new(),
            selected: Some(input.branches[index].name.as_str()) == input.selected,
            depth,
            expanded: None,
            hidden,
            age: SyncAge::Never,
            upstream: AheadBehind::default(),
            working_changes: None,
        },
    )
}

/// Makes the row of the branch at an index, given its label, depth, and
/// whether it is hidden.
type LeafItem<'a> = dyn Fn(usize, String, usize, bool) -> SidebarItem + 'a;

/// Lists `names` flat (by full name) or in folders, as `layout` says.
fn lay_out<'n>(
    names: impl Iterator<Item = &'n str>,
    layout: BranchLayout,
    expanded: &BTreeSet<String>,
    leaf: &LeafItem<'_>,
) -> BranchTree {
    let mut tree = BranchTree::default();
    match layout {
        BranchLayout::Flat => {
            for (index, name) in names.enumerate() {
                tree.items.push(leaf(index, name.to_owned(), 0, false));
                tree.rows.push(BranchRow::Branch(index));
            }
        }
        BranchLayout::Folders => {
            let mut root = Node::default();
            for (index, name) in names.enumerate() {
                root.insert(name, index);
            }
            root.emit(expanded, leaf, &mut tree, "", 0, false);
        }
    }
    tree
}

/// Folders holding the branch named `name`, outermost first (e.g.
/// `feature/ui/x` → `feature`, `feature/ui`).
#[must_use]
pub fn branch_folders(name: &str) -> Vec<String> {
    let segments = segments(name);
    (1..segments.len())
        .map(|depth| segments[..depth].join("/"))
        .collect()
}

/// A name's non-empty `/`-separated parts.
fn segments(name: &str) -> Vec<&str> {
    name.split('/').filter(|part| !part.is_empty()).collect()
}

/// A folder level: its subfolders (by name) and its branches (leaf name and
/// index).
#[derive(Default)]
struct Node {
    folders: BTreeMap<String, Node>,
    branches: Vec<(String, usize)>,
}

impl Node {
    fn insert(&mut self, name: &str, index: usize) {
        let parts = segments(name);
        let Some((leaf, folders)) = parts.split_last() else {
            // No usable parts (git does not allow such names): show as is.
            self.branches.push((name.to_owned(), index));
            return;
        };
        let mut node = self;
        for folder in folders {
            node = node.folders.entry((*folder).to_owned()).or_default();
        }
        node.branches.push(((*leaf).to_owned(), index));
    }

    /// Branches in this folder and all its subfolders.
    fn count(&self) -> usize {
        self.branches.len() + self.folders.values().map(Self::count).sum::<usize>()
    }

    fn emit(
        &self,
        expanded: &BTreeSet<String>,
        leaf: &LeafItem<'_>,
        tree: &mut BranchTree,
        prefix: &str,
        depth: usize,
        hidden: bool,
    ) {
        for (name, folder) in &self.folders {
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix}/{name}")
            };
            let open = expanded.contains(&path);
            tree.items.push(SidebarItem {
                kind: SidebarItemKind::Folder,
                tint: SidebarTint::Muted,
                label: name.clone(),
                meta: folder.count().to_string(),
                selected: false,
                depth,
                expanded: Some(open),
                hidden,
                age: SyncAge::Never,
                upstream: AheadBehind::default(),
                working_changes: None,
            });
            tree.rows.push(BranchRow::Folder(path.clone()));
            folder.emit(expanded, leaf, tree, &path, depth + 1, hidden || !open);
        }
        for (label, index) in &self.branches {
            tree.items.push(leaf(*index, label.clone(), depth, hidden));
            tree.rows.push(BranchRow::Branch(*index));
        }
    }
}

fn branch_item(
    input: &BranchTreeInput<'_>,
    index: usize,
    label: String,
    depth: usize,
    hidden: bool,
) -> SidebarItem {
    let branch = &input.branches[index];
    let kind = if Some(branch.name.as_str()) == input.head {
        SidebarItemKind::Head
    } else {
        SidebarItemKind::Branch
    };
    SidebarItem {
        kind,
        tint: SidebarTint::Lane(index),
        label,
        meta: String::new(),
        selected: Some(branch.name.as_str()) == input.selected,
        depth,
        expanded: None,
        hidden,
        age: SyncAge::Never,
        upstream: upstream_counts(branch.upstream),
        working_changes: input
            .working_changes
            .filter(|_| kind == SidebarItemKind::Head),
    }
}

/// Ahead/behind counts of a tracking branch; zero without an upstream or
/// when it is gone.
fn upstream_counts(upstream: UpstreamState) -> AheadBehind {
    match upstream {
        UpstreamState::Tracking(counts) => counts,
        UpstreamState::None | UpstreamState::Gone => AheadBehind::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(name: &str) -> LocalBranch {
        LocalBranch {
            name: name.to_owned(),
            tip: "abc".to_owned(),
            upstream: UpstreamState::None,
        }
    }

    fn branches() -> Vec<LocalBranch> {
        ["feature/help", "feature/ui/menu", "fix/crash", "main"]
            .into_iter()
            .map(branch)
            .collect()
    }

    fn input<'a>(
        branches: &'a [LocalBranch],
        layout: BranchLayout,
        expanded: &'a BTreeSet<String>,
    ) -> BranchTreeInput<'a> {
        BranchTreeInput {
            branches,
            head: Some("main"),
            selected: Some("main"),
            layout,
            expanded,
            working_changes: None,
        }
    }

    fn labels(tree: &BranchTree) -> Vec<(String, usize, bool)> {
        tree.items
            .iter()
            .map(|item| (item.label.clone(), item.depth, item.hidden))
            .collect()
    }

    fn set(paths: &[&str]) -> BTreeSet<String> {
        paths.iter().map(|path| (*path).to_owned()).collect()
    }

    #[test]
    fn flat_lists_every_branch_by_full_name() {
        let branches = branches();
        let expanded = BTreeSet::new();
        let tree = present_branch_tree(&input(&branches, BranchLayout::Flat, &expanded));
        assert_eq!(
            labels(&tree),
            [
                ("feature/help".to_owned(), 0, false),
                ("feature/ui/menu".to_owned(), 0, false),
                ("fix/crash".to_owned(), 0, false),
                ("main".to_owned(), 0, false),
            ]
        );
        assert_eq!(tree.rows, (0..4).map(BranchRow::Branch).collect::<Vec<_>>());
        assert_eq!(tree.items[3].kind, SidebarItemKind::Head);
        assert!(tree.items[3].selected);
        assert_eq!(tree.items[1].tint, SidebarTint::Lane(1));
        assert_eq!(tree.items[0].expanded, None);
    }

    #[test]
    fn folders_nest_names_and_hide_collapsed_contents() {
        let branches = branches();
        let expanded = BTreeSet::new();
        let tree = present_branch_tree(&input(&branches, BranchLayout::Folders, &expanded));
        assert_eq!(
            labels(&tree),
            [
                ("feature".to_owned(), 0, false),
                ("ui".to_owned(), 1, true),
                ("menu".to_owned(), 2, true),
                ("help".to_owned(), 1, true),
                ("fix".to_owned(), 0, false),
                ("crash".to_owned(), 1, true),
                ("main".to_owned(), 0, false),
            ]
        );
        assert_eq!(
            tree.rows,
            [
                BranchRow::Folder("feature".to_owned()),
                BranchRow::Folder("feature/ui".to_owned()),
                BranchRow::Branch(1),
                BranchRow::Branch(0),
                BranchRow::Folder("fix".to_owned()),
                BranchRow::Branch(2),
                BranchRow::Branch(3),
            ]
        );
        let feature = &tree.items[0];
        assert_eq!(feature.kind, SidebarItemKind::Folder);
        assert_eq!(feature.tint, SidebarTint::Muted);
        assert_eq!(feature.meta, "2");
        assert_eq!(feature.expanded, Some(false));
        assert_eq!(tree.items[1].meta, "1");
        // Leaves keep the lane of their branch.
        assert_eq!(tree.items[2].tint, SidebarTint::Lane(1));
    }

    #[test]
    fn expanded_folders_show_contents_down_to_collapsed_ones() {
        let branches = branches();
        let expanded = set(&["feature", "fix"]);
        let tree = present_branch_tree(&input(&branches, BranchLayout::Folders, &expanded));
        let hidden: Vec<bool> = tree.items.iter().map(|item| item.hidden).collect();
        assert_eq!(hidden, [false, false, true, false, false, false, false]);
        assert_eq!(tree.items[0].expanded, Some(true));
        assert_eq!(tree.items[1].expanded, Some(false));
    }

    const CHANGES: WorkingChanges = WorkingChanges {
        files: 5,
        added: 128,
        deleted: 34,
    };

    #[test]
    fn only_the_checked_out_branch_shows_the_working_tree_changes() {
        let branches = branches();
        let expanded = BTreeSet::new();
        let tree = present_branch_tree(&BranchTreeInput {
            working_changes: Some(CHANGES),
            ..input(&branches, BranchLayout::Flat, &expanded)
        });
        let shown: Vec<_> = tree
            .items
            .iter()
            .map(|item| (item.label.as_str(), item.working_changes))
            .collect();
        assert_eq!(
            shown,
            [
                ("feature/help", None),
                ("feature/ui/menu", None),
                ("fix/crash", None),
                ("main", Some(CHANGES)),
            ]
        );
    }

    #[test]
    fn a_checked_out_branch_in_a_folder_shows_the_working_tree_changes() {
        let branches = branches();
        let expanded = set(&["fix"]);
        let tree = present_branch_tree(&BranchTreeInput {
            head: Some("fix/crash"),
            working_changes: Some(CHANGES),
            ..input(&branches, BranchLayout::Folders, &expanded)
        });
        let with_changes: Vec<_> = tree
            .items
            .iter()
            .filter(|item| item.working_changes.is_some())
            .map(|item| item.label.as_str())
            .collect();
        assert_eq!(with_changes, ["crash"]);
    }

    #[test]
    fn without_a_checked_out_branch_no_row_shows_changes() {
        let branches = branches();
        let expanded = BTreeSet::new();
        let tree = present_branch_tree(&BranchTreeInput {
            head: None,
            working_changes: Some(CHANGES),
            ..input(&branches, BranchLayout::Flat, &expanded)
        });
        assert!(tree.items.iter().all(|item| item.working_changes.is_none()));
    }

    #[test]
    fn the_selected_and_checked_out_branch_can_sit_in_a_folder() {
        let branches = branches();
        let expanded = set(&["fix"]);
        let tree = present_branch_tree(&BranchTreeInput {
            head: Some("fix/crash"),
            selected: Some("fix/crash"),
            ..input(&branches, BranchLayout::Folders, &expanded)
        });
        let crash = &tree.items[5];
        assert_eq!(crash.label, "crash");
        assert_eq!(crash.kind, SidebarItemKind::Head);
        assert!(crash.selected);
        assert!(!tree.items[6].selected);
        assert_eq!(tree.items[6].kind, SidebarItemKind::Branch);
    }

    #[test]
    fn upstream_counts_show_on_leaves() {
        let mut branches = branches();
        branches[0].upstream = UpstreamState::Tracking(AheadBehind {
            ahead: 2,
            behind: 1,
        });
        let expanded = set(&["feature"]);
        let tree = present_branch_tree(&input(&branches, BranchLayout::Folders, &expanded));
        assert_eq!(tree.items[3].label, "help");
        let counts = AheadBehind {
            ahead: 2,
            behind: 1,
        };
        assert_eq!(tree.items[3].upstream, counts);
        assert_eq!(tree.items[3].meta, "");
        // Folders carry no counts.
        assert_eq!(tree.items[0].upstream, AheadBehind::default());
    }

    #[test]
    fn branches_without_a_live_upstream_show_no_counts() {
        let mut branches = branches();
        branches[0].upstream = UpstreamState::Gone;
        let expanded = set(&["feature"]);
        let tree = present_branch_tree(&input(&branches, BranchLayout::Flat, &expanded));
        assert!(
            tree.items
                .iter()
                .all(|item| item.upstream == AheadBehind::default() && item.meta.is_empty())
        );
    }

    #[test]
    fn names_without_usable_parts_stay_as_they_are() {
        let branches = [branch("/"), branch("a//b")];
        let expanded = set(&["a"]);
        let tree = present_branch_tree(&input(&branches, BranchLayout::Folders, &expanded));
        assert_eq!(
            labels(&tree),
            [
                ("a".to_owned(), 0, false),
                ("b".to_owned(), 1, false),
                ("/".to_owned(), 0, false),
            ]
        );
    }

    fn remotes() -> Vec<RemoteBranch> {
        ["origin/feature/help", "origin/main", "upstream/main"]
            .into_iter()
            .map(|name| RemoteBranch {
                name: name.to_owned(),
                tip: "abc".to_owned(),
            })
            .collect()
    }

    fn remote_input<'a>(
        branches: &'a [RemoteBranch],
        layout: BranchLayout,
        expanded: &'a BTreeSet<String>,
    ) -> RemoteTreeInput<'a> {
        RemoteTreeInput {
            branches,
            selected: Some("origin/main"),
            layout,
            expanded,
        }
    }

    #[test]
    fn flat_remotes_list_every_remote_branch_by_full_name() {
        let remotes = remotes();
        let expanded = BTreeSet::new();
        let tree = present_remote_tree(&remote_input(&remotes, BranchLayout::Flat, &expanded));
        assert_eq!(
            labels(&tree),
            [
                ("origin/feature/help".to_owned(), 0, false),
                ("origin/main".to_owned(), 0, false),
                ("upstream/main".to_owned(), 0, false),
            ]
        );
        assert_eq!(tree.rows, (0..3).map(BranchRow::Branch).collect::<Vec<_>>());
        assert!(
            tree.items
                .iter()
                .all(|item| item.kind == SidebarItemKind::Remote)
        );
        assert!(
            tree.items
                .iter()
                .all(|item| item.tint == SidebarTint::Muted)
        );
        assert!(tree.items[1].selected);
        assert!(!tree.items[2].selected);
    }

    #[test]
    fn remote_folders_start_at_the_remote_and_hide_collapsed_contents() {
        let remotes = remotes();
        let expanded = set(&["origin"]);
        let tree = present_remote_tree(&remote_input(&remotes, BranchLayout::Folders, &expanded));
        assert_eq!(
            labels(&tree),
            [
                ("origin".to_owned(), 0, false),
                ("feature".to_owned(), 1, false),
                ("help".to_owned(), 2, true),
                ("main".to_owned(), 1, false),
                ("upstream".to_owned(), 0, false),
                ("main".to_owned(), 1, true),
            ]
        );
        assert_eq!(
            tree.rows,
            [
                BranchRow::Folder("origin".to_owned()),
                BranchRow::Folder("origin/feature".to_owned()),
                BranchRow::Branch(0),
                BranchRow::Branch(1),
                BranchRow::Folder("upstream".to_owned()),
                BranchRow::Branch(2),
            ]
        );
        let origin = &tree.items[0];
        assert_eq!(origin.kind, SidebarItemKind::Folder);
        assert_eq!(origin.meta, "2");
        assert_eq!(origin.expanded, Some(true));
        assert_eq!(tree.items[4].expanded, Some(false));
        assert_eq!(tree.items[3].kind, SidebarItemKind::Remote);
        assert!(tree.items[3].selected, "origin/main, not upstream/main");
        assert!(!tree.items[5].selected);
    }

    #[test]
    fn branch_folders_lists_the_enclosing_folders() {
        assert_eq!(branch_folders("feature/ui/menu"), ["feature", "feature/ui"]);
        assert!(branch_folders("main").is_empty());
    }
}
