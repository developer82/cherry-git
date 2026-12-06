//! The Tags section as a tree: tag folders (from the shared `.gitconfig`)
//! with their subfolders and tags, then the tags in no folder.
//!
//! Rows inside a collapsed folder are kept but marked hidden, so the
//! sidebar can animate them closed and the row order stays stable.

use std::collections::{BTreeSet, HashMap};

use cherry_git_domain::{FolderPath, Tag, TagFolderTree};

use crate::view_models::{SidebarItem, SidebarItemKind, SidebarTint, SyncAge};

/// What a row of the Tags section shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagRow {
    /// A folder.
    Folder(FolderPath),
    /// The tag at this index of the repository's tags.
    Tag(usize),
}

/// The Tags section rows and what each one is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TagTree {
    /// Rows in display order.
    pub items: Vec<SidebarItem>,
    /// What each row of `items` is.
    pub rows: Vec<TagRow>,
}

/// Lays out `tags` in `folders`. Folders in `expanded` show their contents;
/// the tag named `selected` is highlighted.
#[must_use]
pub fn present_tag_tree(
    tags: &[Tag],
    folders: &TagFolderTree,
    expanded: &BTreeSet<FolderPath>,
    selected: Option<&str>,
) -> TagTree {
    let names: Vec<&str> = tags.iter().map(|tag| tag.name.as_str()).collect();
    let mut by_folder: HashMap<Option<FolderPath>, Vec<usize>> = HashMap::new();
    for (index, (_, folder)) in folders.resolve(&names).into_iter().enumerate() {
        by_folder.entry(folder).or_default().push(index);
    }
    let mut tree = TagTree::default();
    let builder = Builder {
        tags,
        folders,
        expanded,
        selected,
        by_folder: &by_folder,
    };
    builder.emit(&mut tree, None, 0, false);
    tree
}

struct Builder<'a> {
    tags: &'a [Tag],
    folders: &'a TagFolderTree,
    expanded: &'a BTreeSet<FolderPath>,
    selected: Option<&'a str>,
    by_folder: &'a HashMap<Option<FolderPath>, Vec<usize>>,
}

impl Builder<'_> {
    /// Tags in `folder` and all its subfolders.
    fn count(&self, folder: &FolderPath) -> usize {
        self.by_folder
            .iter()
            .filter(|(path, _)| path.as_ref().is_some_and(|path| path.is_within(folder)))
            .map(|(_, tags)| tags.len())
            .sum()
    }

    fn emit(&self, tree: &mut TagTree, parent: Option<&FolderPath>, depth: usize, hidden: bool) {
        for folder in self.folders.children(parent) {
            let open = self.expanded.contains(&folder.path);
            tree.items.push(SidebarItem {
                kind: SidebarItemKind::Folder,
                tint: SidebarTint::Muted,
                label: folder.path.name().to_owned(),
                meta: self.count(&folder.path).to_string(),
                selected: false,
                depth,
                expanded: Some(open),
                hidden,
                age: SyncAge::Never,
                upstream: cherry_git_domain::AheadBehind::default(),
                working_changes: None,
            });
            tree.rows.push(TagRow::Folder(folder.path.clone()));
            self.emit(tree, Some(&folder.path), depth + 1, hidden || !open);
        }
        let key = parent.cloned();
        for &index in self.by_folder.get(&key).into_iter().flatten() {
            let tag = &self.tags[index];
            tree.items.push(SidebarItem {
                kind: SidebarItemKind::Tag,
                tint: SidebarTint::Amber,
                label: tag.name.clone(),
                meta: tag.date.clone(),
                selected: Some(tag.name.as_str()) == self.selected,
                depth,
                expanded: None,
                hidden,
                age: SyncAge::Never,
                upstream: cherry_git_domain::AheadBehind::default(),
                working_changes: None,
            });
            tree.rows.push(TagRow::Tag(index));
        }
    }
}

/// Every folder as "Parent / Child", in tree order.
#[must_use]
pub fn folder_targets(folders: &TagFolderTree) -> Vec<String> {
    let mut targets = Vec::new();
    collect_targets(folders, None, &mut targets);
    targets
}

/// The folders in the same order as [`folder_targets`].
#[must_use]
pub fn folder_target_paths(folders: &TagFolderTree) -> Vec<FolderPath> {
    let mut paths = Vec::new();
    collect_paths(folders, None, &mut paths);
    paths
}

fn collect_paths(folders: &TagFolderTree, parent: Option<&FolderPath>, out: &mut Vec<FolderPath>) {
    for folder in folders.children(parent) {
        out.push(folder.path.clone());
        collect_paths(folders, Some(&folder.path), out);
    }
}

fn collect_targets(folders: &TagFolderTree, parent: Option<&FolderPath>, out: &mut Vec<String>) {
    for folder in folders.children(parent) {
        out.push(folder.path.segments().join(" / "));
        collect_targets(folders, Some(&folder.path), out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(name: &str) -> Tag {
        Tag {
            name: name.to_owned(),
            target: "abc".to_owned(),
            date: "1 day ago".to_owned(),
        }
    }

    fn path(text: &str) -> FolderPath {
        FolderPath::parse(text).expect("path")
    }

    fn folders() -> TagFolderTree {
        let mut tree = TagFolderTree::default();
        let releases = tree.create(None, "Releases").expect("create");
        let year = tree.create(Some(&releases), "2026").expect("create");
        tree.create(None, "Empty").expect("create");
        tree.file_tag("v1", Some(&releases)).expect("file");
        tree.file_tag("v2", Some(&year)).expect("file");
        tree
    }

    fn labels(tree: &TagTree) -> Vec<(String, usize, bool)> {
        tree.items
            .iter()
            .map(|item| (item.label.clone(), item.depth, item.hidden))
            .collect()
    }

    #[test]
    fn without_folders_tags_are_listed_flat() {
        let tags = [tag("v1"), tag("v2")];
        let tree = present_tag_tree(
            &tags,
            &TagFolderTree::default(),
            &BTreeSet::new(),
            Some("v2"),
        );
        assert_eq!(tree.rows, [TagRow::Tag(0), TagRow::Tag(1)]);
        assert!(tree.items[1].selected);
        assert!(!tree.items[0].selected);
        assert_eq!(tree.items[0].expanded, None);
    }

    #[test]
    fn collapsed_folders_hide_their_contents() {
        let tags = [tag("v1"), tag("v2"), tag("loose")];
        let tree = present_tag_tree(&tags, &folders(), &BTreeSet::new(), None);
        assert_eq!(
            labels(&tree),
            [
                ("Releases".to_owned(), 0, false),
                ("2026".to_owned(), 1, true),
                ("v2".to_owned(), 2, true),
                ("v1".to_owned(), 1, true),
                ("Empty".to_owned(), 0, false),
                ("loose".to_owned(), 0, false),
            ]
        );
        assert_eq!(tree.items[0].meta, "2");
        assert_eq!(tree.items[0].expanded, Some(false));
        assert_eq!(tree.items[0].kind, SidebarItemKind::Folder);
        assert_eq!(tree.items[4].meta, "0");
        assert_eq!(
            tree.rows,
            [
                TagRow::Folder(path("Releases")),
                TagRow::Folder(path("Releases/2026")),
                TagRow::Tag(1),
                TagRow::Tag(0),
                TagRow::Folder(path("Empty")),
                TagRow::Tag(2),
            ]
        );
    }

    #[test]
    fn expanded_folders_show_contents_down_to_collapsed_ones() {
        let tags = [tag("v1"), tag("v2")];
        let expanded: BTreeSet<FolderPath> = [path("Releases")].into_iter().collect();
        let tree = present_tag_tree(&tags, &folders(), &expanded, Some("v1"));
        let hidden: Vec<bool> = tree.items.iter().map(|item| item.hidden).collect();
        assert_eq!(hidden, [false, false, true, false, false]);
        assert!(tree.items[3].selected);
    }

    #[test]
    fn folder_targets_follow_tree_order() {
        let tree = folders();
        assert_eq!(
            folder_targets(&tree),
            ["Releases", "Releases / 2026", "Empty"]
        );
        assert_eq!(
            folder_target_paths(&tree),
            [path("Releases"), path("Releases/2026"), path("Empty")]
        );
    }
}
