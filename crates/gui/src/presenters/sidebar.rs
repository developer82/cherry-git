//! Sidebar presenter: the repository card and menu, workspace entries, and
//! the repository's branches, remotes, tags, stashes, submodules, and
//! worktrees.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, SystemTime};

use cherry_git_domain::{
    Bookmarks, BranchLayout, FolderPath, RecentRepositories, RepositorySnapshot, TagFolderTree,
    repository_display_name,
};

use super::branch_tree::{
    BranchTreeInput, RemoteTreeInput, present_branch_tree, present_remote_tree,
};
use super::tag_tree::{folder_targets, present_tag_tree};

use crate::view_models::{
    RecentRepositoryItem, RepositoryErrorView, SidebarItem, SidebarItemKind, SidebarSection,
    SidebarSectionKind, SidebarTint, SidebarViewModel, SyncAge, WorkingChanges, WorkspaceItem,
    WorkspaceKind,
};

/// Length of abbreviated commit ids (submodules).
const SHORT_ID_LENGTH: usize = 7;

/// Which sidebar sections show their items. Presentation state kept across
/// renders (and repositories): the sections the user expanded or collapsed;
/// the others show as [`starts_expanded`] says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExpandedSections(Vec<(SidebarSectionKind, bool)>);

impl ExpandedSections {
    /// Whether `kind` shows its items; `default` applies until the user
    /// toggles it.
    #[must_use]
    pub fn is_expanded(&self, kind: SidebarSectionKind, default: bool) -> bool {
        self.0
            .iter()
            .find(|(shown, _)| *shown == kind)
            .map_or(default, |&(_, expanded)| expanded)
    }

    /// Expands `kind` if collapsed, collapses it if expanded (`default` as
    /// in [`Self::is_expanded`]).
    pub fn toggle(&mut self, kind: SidebarSectionKind, default: bool) {
        let expanded = !self.is_expanded(kind, default);
        self.0.retain(|(shown, _)| *shown != kind);
        self.0.push((kind, expanded));
    }
}

/// Whether section `kind` shows its items before the user toggles it:
/// Branches always, and Remotes while `snapshot` has no remotes (so the
/// way to add one is in view).
#[must_use]
pub fn starts_expanded(kind: SidebarSectionKind, snapshot: Option<&RepositorySnapshot>) -> bool {
    match kind {
        SidebarSectionKind::Branches => true,
        SidebarSectionKind::Remotes => snapshot.is_some_and(|snapshot| snapshot.remotes.is_empty()),
        _ => false,
    }
}

/// Everything the sidebar shows.
#[derive(Debug, Clone, Copy)]
pub struct SidebarInput<'a> {
    /// The open repository, if any.
    pub snapshot: Option<&'a RepositorySnapshot>,
    /// Recent repositories, most recent first.
    pub recent: &'a RecentRepositories,
    /// Branch of each recent repository (same order; may be shorter).
    pub recent_branches: &'a [Option<String>],
    /// Folder being opened, if any.
    pub opening: Option<&'a Path>,
    /// Why the last open failed, if it did.
    pub error: Option<&'a RepositoryErrorView>,
    /// Current time, for the time since the last fetch.
    pub now: SystemTime,
    /// Sections that show their items.
    pub expanded: &'a ExpandedSections,
    /// Branch or tag picked in the sidebar, if any. While one that exists is
    /// picked it is highlighted instead of the checked-out branch.
    pub picked: Option<&'a PickedRef>,
    /// The repository's tag folders.
    pub tag_folders: &'a TagFolderTree,
    /// Tag folders that show their contents.
    pub expanded_folders: &'a BTreeSet<FolderPath>,
    /// The workspace screen shown in the main content.
    pub active_view: WorkspaceKind,
    /// Whether the Readme entry is offered (the repository has a README
    /// and the user's setting shows it).
    pub readme: bool,
    /// Whether the user's setting shows the Dashboard entry.
    pub dashboard: bool,
    /// Whether the user's setting shows the Files entry.
    pub files: bool,
    /// How local and remote-tracking branches are listed.
    pub branch_layout: BranchLayout,
    /// Branch folders (full paths) that show their contents.
    pub expanded_branch_folders: &'a BTreeSet<String>,
    /// Remote branch folders (full paths, e.g. `origin/feature`) that show
    /// their contents.
    pub expanded_remote_folders: &'a BTreeSet<String>,
    /// The repository's commit bookmarks.
    pub bookmarks: &'a Bookmarks,
}

/// A branch or tag the user picked in the sidebar, by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickedRef {
    /// A local branch.
    Branch(String),
    /// A remote-tracking branch, e.g. `origin/main`.
    Remote(String),
    /// A tag.
    Tag(String),
    /// A stash entry, by the id of its commit.
    Stash(String),
}

/// Builds the sidebar. Without a repository only the card and its menu have
/// content; the workspace and sections are empty.
#[must_use]
pub fn present_sidebar(input: &SidebarInput<'_>) -> SidebarViewModel {
    let shown_path = input
        .opening
        .or(input.snapshot.map(|snapshot| snapshot.root.as_path()));
    let repo_name = shown_path.map(repository_display_name).unwrap_or_default();
    let current_root = input.snapshot.map(|snapshot| snapshot.root.as_path());

    let recent = input
        .recent
        .iter()
        .enumerate()
        .map(|(index, path)| RecentRepositoryItem {
            name: repository_display_name(path),
            path: path.display().to_string(),
            branch: input
                .recent_branches
                .get(index)
                .cloned()
                .flatten()
                .unwrap_or_default(),
            current: Some(path) == current_root,
            pinned: input.recent.is_pinned(path),
            agent: crate::view_models::AgentTabStateView::None,
        })
        .collect();

    let (workspace, sections, sync) = match input.snapshot {
        Some(snapshot) => (
            workspace(snapshot, input),
            sections(snapshot, input),
            sync_age(snapshot.last_fetch, input.now),
        ),
        None => (Vec::new(), Vec::new(), SyncAge::Never),
    };

    SidebarViewModel {
        has_repository: input.snapshot.is_some(),
        files: input.files && input.snapshot.is_some(),
        // Reading the shown repository again (a refresh after a fetch or a
        // file change) is not opening: the card keeps its path.
        loading: input
            .opening
            .is_some_and(|opening| Some(opening) != current_root),
        repo_initials: repo_initials(&repo_name),
        repo_name,
        repo_path: shown_path
            .map(|path| path.display().to_string())
            .unwrap_or_default(),
        recent,
        error: input.error.cloned(),
        workspace,
        sections,
        sync,
        folder_targets: if input.snapshot.is_some() {
            folder_targets(input.tag_folders)
        } else {
            Vec::new()
        },
        current_branch: input
            .snapshot
            .and_then(|snapshot| snapshot.head.branch_name())
            .unwrap_or_default()
            .to_owned(),
        open_worktree: input.snapshot.and_then(|snapshot| {
            snapshot
                .worktrees
                .iter()
                .position(|worktree| worktree.path == snapshot.root)
        }),
    }
}

fn workspace(snapshot: &RepositorySnapshot, input: &SidebarInput<'_>) -> Vec<WorkspaceItem> {
    let active = input.active_view;
    let changed = snapshot.working_tree.changed;
    let readme = input.readme.then_some(WorkspaceItem {
        kind: WorkspaceKind::Readme,
        count: None,
        selected: active == WorkspaceKind::Readme,
    });
    let dashboard = input.dashboard.then_some(WorkspaceItem {
        kind: WorkspaceKind::Dashboard,
        count: None,
        selected: active == WorkspaceKind::Dashboard,
    });
    [
        dashboard,
        readme,
        Some(WorkspaceItem {
            kind: WorkspaceKind::Changes,
            count: (changed > 0).then_some(changed),
            selected: active == WorkspaceKind::Changes,
        }),
        Some(WorkspaceItem {
            kind: WorkspaceKind::History,
            count: None,
            selected: active == WorkspaceKind::History,
        }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn item(kind: SidebarItemKind, tint: SidebarTint, label: String, meta: String) -> SidebarItem {
    SidebarItem {
        kind,
        tint,
        label,
        meta,
        selected: false,
        depth: 0,
        expanded: None,
        hidden: false,
        age: SyncAge::Never,
        upstream: cherry_git_domain::AheadBehind::default(),
        working_changes: None,
    }
}

/// Non-empty sections, plus Remotes when no remote is configured (it then
/// offers to add one), expanded as `expanded` says. The picked branch or
/// tag is highlighted if it exists; otherwise the checked-out branch is.
fn sections(snapshot: &RepositorySnapshot, input: &SidebarInput<'_>) -> Vec<SidebarSection> {
    use SidebarItemKind as Kind;
    use SidebarSectionKind as Section;
    use SidebarTint as Tint;

    let expanded = input.expanded;
    let picked = input.picked.filter(|picked| match picked {
        PickedRef::Branch(name) => snapshot.local_branches.iter().any(|b| b.name == *name),
        PickedRef::Remote(name) => snapshot.remote_branches.iter().any(|b| b.name == *name),
        PickedRef::Tag(name) => snapshot.tags.iter().any(|tag| tag.name == *name),
        PickedRef::Stash(id) => snapshot.stashes.iter().any(|stash| stash.id == *id),
    });
    let selected_tag = match picked {
        Some(PickedRef::Tag(name)) => Some(name.as_str()),
        _ => None,
    };

    let head = snapshot.head.branch_name();
    let selected_branch = match picked {
        Some(PickedRef::Branch(name)) => Some(name.as_str()),
        Some(_) => None,
        None => head,
    };
    let branches = present_branch_tree(&BranchTreeInput {
        branches: &snapshot.local_branches,
        head,
        selected: selected_branch,
        layout: input.branch_layout,
        expanded: input.expanded_branch_folders,
        working_changes: WorkingChanges::from_status(&snapshot.working_tree),
    })
    .items;
    let remotes = present_remote_tree(&RemoteTreeInput {
        branches: &snapshot.remote_branches,
        selected: match picked {
            Some(PickedRef::Remote(name)) => Some(name.as_str()),
            _ => None,
        },
        layout: input.branch_layout,
        expanded: input.expanded_remote_folders,
    })
    .items;
    let tags = present_tag_tree(
        &snapshot.tags,
        input.tag_folders,
        input.expanded_folders,
        selected_tag,
    )
    .items;
    let stashes = snapshot
        .stashes
        .iter()
        .map(|stash| SidebarItem {
            selected: matches!(picked, Some(PickedRef::Stash(id)) if *id == stash.id),
            age: sync_age(stash.created, input.now),
            ..item(
                Kind::Stash,
                Tint::Muted,
                stash.message.clone(),
                String::new(),
            )
        })
        .collect();
    let submodules = snapshot
        .submodules
        .iter()
        .map(|submodule| {
            item(
                Kind::Submodule,
                Tint::Muted,
                submodule.path.clone(),
                submodule.commit.chars().take(SHORT_ID_LENGTH).collect(),
            )
        })
        .collect();
    let worktrees = snapshot
        .worktrees
        .iter()
        .map(|worktree| {
            item(
                Kind::Worktree,
                Tint::Muted,
                worktree.path.display().to_string(),
                worktree.branch.clone().unwrap_or_default(),
            )
        })
        .collect();

    let bookmarks = input
        .bookmarks
        .entries()
        .iter()
        .map(|bookmark| {
            item(
                Kind::Bookmark,
                Tint::Amber,
                bookmark.name.clone(),
                bookmark.commit_id.chars().take(SHORT_ID_LENGTH).collect(),
            )
        })
        .collect();

    [
        (Section::Branches, branches),
        (Section::Remotes, remotes),
        (Section::Tags, tags),
        (Section::Bookmarks, bookmarks),
        (Section::Stashes, stashes),
        (Section::Submodules, submodules),
        (Section::Worktrees, worktrees),
    ]
    .into_iter()
    .filter_map(|(kind, items): (_, Vec<SidebarItem>)| {
        let no_remotes = kind == Section::Remotes && snapshot.remotes.is_empty();
        (no_remotes || !items.is_empty()).then(|| SidebarSection {
            kind,
            expanded: expanded.is_expanded(kind, starts_expanded(kind, Some(snapshot))),
            items,
            no_remotes,
        })
    })
    .collect()
}

/// Time since `last_fetch`, rounded down to minutes, hours, or days. A
/// fetch time in the future (clock changes) counts as just now.
#[must_use]
pub fn sync_age(last_fetch: Option<SystemTime>, now: SystemTime) -> SyncAge {
    let Some(last_fetch) = last_fetch else {
        return SyncAge::Never;
    };
    let elapsed = now.duration_since(last_fetch).unwrap_or(Duration::ZERO);
    let minutes = elapsed.as_secs() / 60;
    let whole = |value: u64| u32::try_from(value).unwrap_or(u32::MAX);
    if minutes < 60 {
        SyncAge::Minutes(whole(minutes))
    } else if minutes < 24 * 60 {
        SyncAge::Hours(whole(minutes / 60))
    } else {
        SyncAge::Days(whole(minutes / (24 * 60)))
    }
}

/// Up to two uppercase initials from a repository name's words, split on
/// `-`, `_`, `.` and spaces (e.g. "orbit-api" → "OA").
#[must_use]
pub fn repo_initials(name: &str) -> String {
    name.split(['-', '_', '.', ' '])
        .filter_map(|word| word.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::presenters::fixtures::{FIXTURE_BRANCH, FIXTURE_CHANGED_FILES, fixture_snapshot};
    use crate::view_models::RepositoryErrorKind;
    use SidebarItemKind as Kind;

    fn now() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(10_000_000)
    }

    fn input<'a>(
        snapshot: Option<&'a RepositorySnapshot>,
        recent: &'a RecentRepositories,
    ) -> SidebarInput<'a> {
        SidebarInput {
            snapshot,
            recent,
            recent_branches: &[],
            opening: None,
            error: None,
            now: now(),
            // Leaked so the helper can return a borrowed input; tests only.
            expanded: Box::leak(Box::default()),
            picked: None,
            tag_folders: Box::leak(Box::default()),
            expanded_folders: Box::leak(Box::default()),
            active_view: WorkspaceKind::History,
            readme: false,
            dashboard: true,
            files: true,
            branch_layout: BranchLayout::Flat,
            expanded_branch_folders: Box::leak(Box::default()),
            expanded_remote_folders: Box::leak(Box::default()),
            bookmarks: Box::leak(Box::default()),
        }
    }

    #[test]
    fn the_active_view_is_the_selected_workspace_entry() {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let sidebar = present_sidebar(&SidebarInput {
            active_view: WorkspaceKind::Changes,
            ..input(Some(&snapshot), &recent)
        });
        let selected: Vec<_> = sidebar
            .workspace
            .iter()
            .map(|item| (item.kind, item.selected))
            .collect();
        assert_eq!(
            selected,
            [
                (WorkspaceKind::Dashboard, false),
                (WorkspaceKind::Changes, true),
                (WorkspaceKind::History, false)
            ]
        );
    }

    #[test]
    fn readme_entry_follows_dashboard_when_offered() {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let sidebar = present_sidebar(&SidebarInput {
            active_view: WorkspaceKind::Readme,
            readme: true,
            ..input(Some(&snapshot), &recent)
        });
        let selected: Vec<_> = sidebar
            .workspace
            .iter()
            .map(|item| (item.kind, item.selected, item.count))
            .collect();
        assert_eq!(
            selected[..2],
            [
                (WorkspaceKind::Dashboard, false, None),
                (WorkspaceKind::Readme, true, None),
            ]
        );
        assert_eq!(selected.len(), 4);
        let hidden = present_sidebar(&input(Some(&snapshot), &recent));
        assert!(
            hidden
                .workspace
                .iter()
                .all(|item| item.kind != WorkspaceKind::Readme)
        );
    }

    #[test]
    fn hidden_dashboard_and_files_entries_are_not_offered() {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let shown = present_sidebar(&input(Some(&snapshot), &recent));
        assert!(shown.files);
        assert_eq!(shown.workspace[0].kind, WorkspaceKind::Dashboard);
        let hidden = present_sidebar(&SidebarInput {
            dashboard: false,
            files: false,
            readme: true,
            ..input(Some(&snapshot), &recent)
        });
        assert!(!hidden.files);
        let kinds: Vec<_> = hidden.workspace.iter().map(|item| item.kind).collect();
        assert_eq!(
            kinds,
            [
                WorkspaceKind::Readme,
                WorkspaceKind::Changes,
                WorkspaceKind::History
            ]
        );
        assert!(!present_sidebar(&input(None, &recent)).files);
    }

    #[test]
    fn repo_initials_use_first_two_words() {
        assert_eq!(repo_initials("orbit-api"), "OA");
        assert_eq!(repo_initials("design_tokens.v2"), "DT");
        assert_eq!(repo_initials("cherry"), "C");
        assert_eq!(repo_initials("--"), "");
        assert_eq!(repo_initials(""), "");
    }

    #[test]
    fn open_repository_fills_card_and_workspace() {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let sidebar = present_sidebar(&input(Some(&snapshot), &recent));
        assert!(sidebar.has_repository);
        assert!(!sidebar.loading);
        assert_eq!(sidebar.repo_name, "orbit-api");
        assert_eq!(sidebar.repo_initials, "OA");
        assert_eq!(sidebar.repo_path, snapshot.root.display().to_string());
        let selected: Vec<_> = sidebar
            .workspace
            .iter()
            .filter(|item| item.selected)
            .map(|item| item.kind)
            .collect();
        assert_eq!(selected, [WorkspaceKind::History]);
        // Dashboard first (no count), then Changes with the changed files.
        assert_eq!(sidebar.workspace[0].kind, WorkspaceKind::Dashboard);
        assert_eq!(sidebar.workspace[0].count, None);
        assert_eq!(sidebar.workspace[1].count, Some(FIXTURE_CHANGED_FILES));
        assert_eq!(sidebar.sync, SyncAge::Never);
    }

    #[test]
    fn current_branch_names_the_checked_out_branch() {
        let recent = RecentRepositories::default();
        let mut snapshot = fixture_snapshot();
        let sidebar = present_sidebar(&input(Some(&snapshot), &recent));
        assert_eq!(sidebar.current_branch, FIXTURE_BRANCH);
        snapshot.head = cherry_git_domain::Head::Detached("5d02e7a".into());
        let sidebar = present_sidebar(&input(Some(&snapshot), &recent));
        assert_eq!(sidebar.current_branch, "");
        let sidebar = present_sidebar(&input(None, &recent));
        assert_eq!(sidebar.current_branch, "");
    }

    #[test]
    fn checked_out_branch_shows_the_working_tree_changes() {
        let mut snapshot = fixture_snapshot();
        snapshot.working_tree.lines = cherry_git_domain::LineCounts {
            added: 128,
            deleted: 34,
        };
        let recent = RecentRepositories::default();
        let sidebar = present_sidebar(&input(Some(&snapshot), &recent));
        let shown: Vec<_> = sidebar.sections[0]
            .items
            .iter()
            .map(|item| (item.kind, item.working_changes))
            .collect();
        let changes = WorkingChanges {
            files: FIXTURE_CHANGED_FILES,
            added: 128,
            deleted: 34,
        };
        assert!(shown.contains(&(Kind::Head, Some(changes))));
        assert_eq!(
            shown
                .iter()
                .filter(|(_, changes)| changes.is_some())
                .count(),
            1
        );
    }

    #[test]
    fn clean_working_tree_shows_no_changes_on_the_branch() {
        let mut snapshot = fixture_snapshot();
        snapshot.working_tree = cherry_git_domain::WorkingTreeStatus::default();
        let recent = RecentRepositories::default();
        let sidebar = present_sidebar(&input(Some(&snapshot), &recent));
        assert!(
            sidebar.sections[0]
                .items
                .iter()
                .all(|item| item.working_changes.is_none())
        );
    }

    #[test]
    fn clean_working_tree_hides_change_count() {
        let mut snapshot = fixture_snapshot();
        snapshot.working_tree = cherry_git_domain::WorkingTreeStatus::default();
        let recent = RecentRepositories::default();
        let sidebar = present_sidebar(&input(Some(&snapshot), &recent));
        assert_eq!(sidebar.workspace[0].count, None);
    }

    #[test]
    fn expanded_sections_follow_defaults_until_toggled() {
        let mut expanded = ExpandedSections::default();
        assert!(expanded.is_expanded(SidebarSectionKind::Branches, true));
        assert!(!expanded.is_expanded(SidebarSectionKind::Tags, false));
        expanded.toggle(SidebarSectionKind::Tags, false);
        expanded.toggle(SidebarSectionKind::Branches, true);
        assert!(expanded.is_expanded(SidebarSectionKind::Tags, false));
        assert!(!expanded.is_expanded(SidebarSectionKind::Branches, true));
        // A toggled section no longer follows its default.
        assert!(!expanded.is_expanded(SidebarSectionKind::Branches, false));
        expanded.toggle(SidebarSectionKind::Tags, false);
        assert!(!expanded.is_expanded(SidebarSectionKind::Tags, false));
    }

    #[test]
    fn branches_and_remote_less_remotes_start_expanded() {
        let mut snapshot = fixture_snapshot();
        assert!(starts_expanded(SidebarSectionKind::Branches, None));
        assert!(!starts_expanded(SidebarSectionKind::Remotes, None));
        assert!(!starts_expanded(
            SidebarSectionKind::Remotes,
            Some(&snapshot)
        ));
        assert!(!starts_expanded(SidebarSectionKind::Tags, Some(&snapshot)));
        snapshot.remotes.clear();
        assert!(starts_expanded(
            SidebarSectionKind::Remotes,
            Some(&snapshot)
        ));
    }

    #[test]
    fn remotes_section_without_remotes_offers_to_add_one_and_collapses() {
        let mut snapshot = fixture_snapshot();
        snapshot.remotes.clear();
        snapshot.remote_branches.clear();
        let recent = RecentRepositories::default();
        let remotes = |expanded: &ExpandedSections| {
            present_sidebar(&SidebarInput {
                expanded,
                ..input(Some(&snapshot), &recent)
            })
            .sections
            .into_iter()
            .find(|section| section.kind == SidebarSectionKind::Remotes)
            .unwrap()
        };
        let mut expanded = ExpandedSections::default();
        let section = remotes(&expanded);
        assert!(section.no_remotes);
        assert!(section.expanded);
        assert!(section.items.is_empty());
        expanded.toggle(SidebarSectionKind::Remotes, true);
        assert!(!remotes(&expanded).expanded);
    }

    #[test]
    fn sections_follow_expanded_sections() {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let mut expanded = ExpandedSections::default();
        expanded.toggle(SidebarSectionKind::Branches, true);
        expanded.toggle(SidebarSectionKind::Remotes, false);
        let sidebar = present_sidebar(&SidebarInput {
            expanded: &expanded,
            ..input(Some(&snapshot), &recent)
        });
        let shown: Vec<_> = sidebar
            .sections
            .iter()
            .filter(|section| section.expanded)
            .map(|section| section.kind)
            .collect();
        assert_eq!(shown, [SidebarSectionKind::Remotes]);
        // Collapsed sections keep their items (the count is still shown).
        assert!(
            sidebar
                .sections
                .iter()
                .all(|section| !section.items.is_empty())
        );
    }

    #[test]
    fn bookmarks_are_listed_with_their_short_ids() {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let bookmarks = Bookmarks::from_entries([cherry_git_domain::Bookmark {
            name: "Good build".into(),
            commit_id: "0123456789abcdef".into(),
        }]);
        let sidebar = present_sidebar(&SidebarInput {
            bookmarks: &bookmarks,
            ..input(Some(&snapshot), &recent)
        });
        let section = sidebar
            .sections
            .iter()
            .find(|section| section.kind == SidebarSectionKind::Bookmarks)
            .expect("a Bookmarks section");
        assert!(!section.expanded);
        assert_eq!(section.items.len(), 1);
        assert_eq!(section.items[0].kind, SidebarItemKind::Bookmark);
        assert_eq!(section.items[0].label, "Good build");
        assert_eq!(section.items[0].meta, "0123456");
        // Without bookmarks the section is left out.
        let plain = present_sidebar(&input(Some(&snapshot), &recent));
        assert!(
            plain
                .sections
                .iter()
                .all(|section| section.kind != SidebarSectionKind::Bookmarks)
        );
    }

    #[test]
    fn sections_list_repository_objects_and_only_branches_expand() {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let sidebar = present_sidebar(&input(Some(&snapshot), &recent));
        let kinds: Vec<_> = sidebar
            .sections
            .iter()
            .map(|section| (section.kind, section.expanded, section.items.len()))
            .collect();
        assert_eq!(
            kinds,
            [
                (SidebarSectionKind::Branches, true, 4),
                (SidebarSectionKind::Remotes, false, 3),
                (SidebarSectionKind::Tags, false, 2),
                (SidebarSectionKind::Stashes, false, 2),
                (SidebarSectionKind::Submodules, false, 1),
                (SidebarSectionKind::Worktrees, false, 1),
            ]
        );
        let branches = &sidebar.sections[0].items;
        let counts: Vec<_> = branches
            .iter()
            .map(|item| {
                (
                    item.meta.as_str(),
                    item.upstream.ahead,
                    item.upstream.behind,
                )
            })
            .collect();
        assert_eq!(counts, [("", 3, 1), ("", 0, 0), ("", 1, 0), ("", 0, 0)]);
        assert_eq!(sidebar.sections[3].items[1].meta, "");
        assert_eq!(sidebar.sections[4].items[0].meta, "a3c91e0");
        assert_eq!(sidebar.sections[5].items[0].meta, "hotfix");
        assert_eq!(sidebar.sections[2].items[0].meta, "2026-11-14");
    }

    #[test]
    fn checked_out_branch_is_the_only_selected_item() {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let sidebar = present_sidebar(&input(Some(&snapshot), &recent));
        let selected: Vec<_> = sidebar
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .filter(|item| item.selected)
            .collect();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].label, FIXTURE_BRANCH);
        assert_eq!(selected[0].kind, SidebarItemKind::Head);
    }

    #[test]
    fn selected_tag_is_highlighted_instead_of_the_checked_out_branch() {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let sidebar = present_sidebar(&SidebarInput {
            picked: Some(&PickedRef::Tag("v2.3.1".into())),
            ..input(Some(&snapshot), &recent)
        });
        let selected: Vec<_> = sidebar
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .filter(|item| item.selected)
            .map(|item| (item.kind, item.label.as_str()))
            .collect();
        assert_eq!(selected, [(SidebarItemKind::Tag, "v2.3.1")]);
    }

    fn picked_items(picked: &PickedRef) -> Vec<(SidebarItemKind, String)> {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let sidebar = present_sidebar(&SidebarInput {
            picked: Some(picked),
            ..input(Some(&snapshot), &recent)
        });
        sidebar
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .filter(|item| item.selected)
            .map(|item| (item.kind, item.label.clone()))
            .collect()
    }

    #[test]
    fn picked_branch_is_highlighted_and_the_checked_out_branch_keeps_its_check() {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let picked = PickedRef::Branch("release/2.4".into());
        let sidebar = present_sidebar(&SidebarInput {
            picked: Some(&picked),
            ..input(Some(&snapshot), &recent)
        });
        let branches = &sidebar.sections[0].items;
        let head: Vec<_> = branches
            .iter()
            .filter(|item| item.kind == SidebarItemKind::Head)
            .map(|item| item.label.as_str())
            .collect();
        assert_eq!(head, [FIXTURE_BRANCH]);
        assert_eq!(
            picked_items(&picked),
            [(SidebarItemKind::Branch, "release/2.4".to_owned())]
        );
    }

    #[test]
    fn picked_remote_branch_is_highlighted() {
        assert_eq!(
            picked_items(&PickedRef::Remote("origin/develop".into())),
            [(SidebarItemKind::Remote, "origin/develop".to_owned())]
        );
    }

    #[test]
    fn picked_stash_is_highlighted_instead_of_the_checked_out_branch() {
        let id = fixture_snapshot().stashes[1].id.clone();
        assert_eq!(
            picked_items(&PickedRef::Stash(id)),
            [(SidebarItemKind::Stash, "spike markdown".to_owned())]
        );
    }

    #[test]
    fn stashes_show_their_age_instead_of_their_index() {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let created = snapshot.stashes[0].created.expect("fixture time");
        let sidebar = present_sidebar(&SidebarInput {
            now: created + Duration::from_secs(2 * 86_400 + 60),
            ..input(Some(&snapshot), &recent)
        });
        let stashes = sidebar
            .sections
            .iter()
            .find(|section| section.kind == SidebarSectionKind::Stashes)
            .expect("stashes section");
        let shown: Vec<_> = stashes
            .items
            .iter()
            .map(|item| (item.meta.as_str(), item.age))
            .collect();
        // The second stash has no time: no age.
        assert_eq!(shown, [("", SyncAge::Days(2)), ("", SyncAge::Never)]);
    }

    #[test]
    fn unknown_picked_ref_falls_back_to_the_checked_out_branch() {
        for picked in [
            PickedRef::Tag("deleted-tag".into()),
            PickedRef::Branch("deleted-branch".into()),
            PickedRef::Remote("origin/gone".into()),
            PickedRef::Stash("dropped-stash".into()),
        ] {
            assert_eq!(
                picked_items(&picked),
                [(SidebarItemKind::Head, FIXTURE_BRANCH.to_owned())]
            );
        }
    }

    #[test]
    fn the_open_worktree_is_named_so_it_cannot_be_deleted() {
        let recent = RecentRepositories::default();
        let mut snapshot = fixture_snapshot();
        let sidebar = present_sidebar(&input(Some(&snapshot), &recent));
        assert_eq!(sidebar.open_worktree, None, "the main worktree is open");
        snapshot.root = snapshot.worktrees[0].path.clone();
        let sidebar = present_sidebar(&input(Some(&snapshot), &recent));
        assert_eq!(sidebar.open_worktree, Some(0));
        assert_eq!(present_sidebar(&input(None, &recent)).open_worktree, None);
    }

    #[test]
    fn empty_sections_are_left_out() {
        let mut snapshot = fixture_snapshot();
        snapshot.remote_branches.clear();
        snapshot.stashes.clear();
        snapshot.submodules.clear();
        snapshot.worktrees.clear();
        snapshot.tags.clear();
        let recent = RecentRepositories::default();
        let sidebar = present_sidebar(&input(Some(&snapshot), &recent));
        assert_eq!(sidebar.sections.len(), 1);
        assert!(!sidebar.sections[0].no_remotes);
        // Without remotes, Remotes stays to offer adding one.
        snapshot.remotes.clear();
        let sidebar = present_sidebar(&input(Some(&snapshot), &recent));
        let kinds: Vec<_> = sidebar
            .sections
            .iter()
            .map(|section| section.kind)
            .collect();
        assert_eq!(
            kinds,
            [SidebarSectionKind::Branches, SidebarSectionKind::Remotes]
        );
    }

    #[test]
    fn welcome_sidebar_lists_recent_repositories_only() {
        let recent = RecentRepositories::from_paths([
            PathBuf::from("/code/alpha"),
            PathBuf::from("/x/beta"),
        ]);
        let branches = [Some("main".to_owned())];
        let error = RepositoryErrorView {
            kind: RepositoryErrorKind::MissingDirectory,
            path: "/gone".into(),
        };
        let sidebar = present_sidebar(&SidebarInput {
            recent_branches: &branches,
            error: Some(&error),
            ..input(None, &recent)
        });
        assert!(!sidebar.has_repository);
        assert_eq!(sidebar.repo_name, "");
        assert_eq!(sidebar.repo_initials, "");
        assert!(sidebar.workspace.is_empty());
        assert!(sidebar.sections.is_empty());
        assert_eq!(sidebar.error, Some(error));
        let recent: Vec<_> = sidebar
            .recent
            .iter()
            .map(|item| (item.name.as_str(), item.branch.as_str(), item.current))
            .collect();
        assert_eq!(recent, [("alpha", "main", false), ("beta", "", false)]);
    }

    #[test]
    fn pinned_recent_repositories_are_listed_first_and_marked() {
        let recent =
            RecentRepositories::from_entries([PathBuf::from("/p")], [PathBuf::from("/a")], None);
        let sidebar = present_sidebar(&input(None, &recent));
        let listed: Vec<_> = sidebar
            .recent
            .iter()
            .map(|item| (item.name.as_str(), item.pinned))
            .collect();
        assert_eq!(listed, [("p", true), ("a", false)]);
    }

    #[test]
    fn open_repository_is_checked_in_recent_list() {
        let snapshot = fixture_snapshot();
        let recent =
            RecentRepositories::from_paths([PathBuf::from("/other"), snapshot.root.clone()]);
        let sidebar = present_sidebar(&input(Some(&snapshot), &recent));
        let current: Vec<_> = sidebar.recent.iter().map(|item| item.current).collect();
        assert_eq!(current, [false, true]);
    }

    #[test]
    fn opening_shows_the_repository_being_opened() {
        let recent = RecentRepositories::default();
        let target = PathBuf::from("/code/next-repo");
        let sidebar = present_sidebar(&SidebarInput {
            opening: Some(&target),
            ..input(None, &recent)
        });
        assert!(sidebar.loading);
        assert!(!sidebar.has_repository);
        assert_eq!(sidebar.repo_name, "next-repo");
        assert_eq!(sidebar.repo_initials, "NR");
    }

    #[test]
    fn reloading_the_open_repository_does_not_show_loading() {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let sidebar = present_sidebar(&SidebarInput {
            opening: Some(&snapshot.root),
            ..input(Some(&snapshot), &recent)
        });
        assert!(!sidebar.loading);
        assert_eq!(sidebar.repo_path, snapshot.root.display().to_string());
    }

    #[test]
    fn opening_another_repository_shows_loading() {
        let snapshot = fixture_snapshot();
        let recent = RecentRepositories::default();
        let target = PathBuf::from("/code/next-repo");
        let sidebar = present_sidebar(&SidebarInput {
            opening: Some(&target),
            ..input(Some(&snapshot), &recent)
        });
        assert!(sidebar.loading);
        assert_eq!(sidebar.repo_name, "next-repo");
    }

    #[test]
    fn sync_age_rounds_down_to_the_largest_unit() {
        let at = |secs: u64| Some(now() - Duration::from_secs(secs));
        assert_eq!(sync_age(None, now()), SyncAge::Never);
        assert_eq!(sync_age(at(59), now()), SyncAge::Minutes(0));
        assert_eq!(sync_age(at(5 * 60 + 30), now()), SyncAge::Minutes(5));
        assert_eq!(sync_age(at(3 * 3600 + 10), now()), SyncAge::Hours(3));
        assert_eq!(sync_age(at(2 * 86_400 + 5), now()), SyncAge::Days(2));
        assert_eq!(
            sync_age(Some(now() + Duration::from_secs(60)), now()),
            SyncAge::Minutes(0)
        );
    }
}
