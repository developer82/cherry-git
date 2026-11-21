//! Sidebar presenter.
//!
//! Repositories cannot be opened yet, so [`mock_sidebar`] shows the
//! placeholder repository's branches, remotes, and other objects.

use super::mock_data::MOCK_REPO_PATH;
use super::status_bar::MOCK_CHANGED_FILES;
use super::title_bar::MOCK_REPO_NAME;
use super::toolbar::MOCK_BRANCH_NAME;
use crate::view_models::{
    SidebarItem, SidebarItemKind, SidebarSection, SidebarSectionKind, SidebarTint,
    SidebarViewModel, WorkspaceItem, WorkspaceKind,
};

/// Placeholder minutes since the last sync.
pub const MOCK_SYNCED_MINUTES_AGO: u32 = 2;

fn item(kind: SidebarItemKind, tint: SidebarTint, label: &str, meta: &str) -> SidebarItem {
    SidebarItem {
        kind,
        tint,
        label: label.to_owned(),
        meta: meta.to_owned(),
        selected: label == MOCK_BRANCH_NAME,
    }
}

fn section(kind: SidebarSectionKind, expanded: bool, items: Vec<SidebarItem>) -> SidebarSection {
    SidebarSection {
        kind,
        expanded,
        items,
    }
}

/// Builds the placeholder sidebar: History is the active view, and the
/// Branches and Pull requests sections are expanded.
#[must_use]
pub fn mock_sidebar() -> SidebarViewModel {
    use SidebarItemKind as Kind;
    use SidebarSectionKind as Section;
    use SidebarTint as Tint;

    SidebarViewModel {
        repo_name: MOCK_REPO_NAME.to_owned(),
        repo_path: MOCK_REPO_PATH.to_owned(),
        repo_initials: repo_initials(MOCK_REPO_NAME),
        workspace: vec![
            WorkspaceItem {
                kind: WorkspaceKind::Changes,
                count: Some(MOCK_CHANGED_FILES),
                selected: false,
            },
            WorkspaceItem {
                kind: WorkspaceKind::History,
                count: None,
                selected: true,
            },
        ],
        sections: vec![
            section(
                Section::Branches,
                true,
                vec![
                    item(Kind::Head, Tint::Lane(0), "main", "↑1"),
                    item(Kind::Branch, Tint::Lane(1), "feature/agent-panel", "↑3 ↓1"),
                    item(Kind::Branch, Tint::Lane(2), "fix/rebase-conflict", "merged"),
                    item(Kind::Branch, Tint::Lane(3), "release/2.4", ""),
                ],
            ),
            section(
                Section::Remotes,
                false,
                vec![
                    item(Kind::Remote, Tint::Muted, "origin/main", ""),
                    item(Kind::Remote, Tint::Muted, "origin/develop", ""),
                    item(Kind::Remote, Tint::Muted, "origin/feature/agent-panel", ""),
                ],
            ),
            section(
                Section::PullRequests,
                true,
                vec![
                    item(
                        Kind::PullRequest,
                        Tint::Green,
                        "Agent panel streaming",
                        "#231",
                    ),
                    item(
                        Kind::PullRequest,
                        Tint::Lane(2),
                        "Rebase conflict detection",
                        "#229",
                    ),
                ],
            ),
            section(
                Section::Tags,
                false,
                vec![
                    item(Kind::Tag, Tint::Amber, "v2.4.0", "Nov 14"),
                    item(Kind::Tag, Tint::Amber, "v2.3.1", "Nov 6"),
                ],
            ),
            section(
                Section::Stashes,
                false,
                vec![
                    item(Kind::Stash, Tint::Muted, "tweak lane colors", "{0}"),
                    item(Kind::Stash, Tint::Muted, "spike markdown", "{1}"),
                ],
            ),
            section(
                Section::Submodules,
                false,
                vec![
                    item(Kind::Submodule, Tint::Muted, "vendor/libgit2", "1.8.1"),
                    item(Kind::Submodule, Tint::Muted, "docs/theme", "a3c91e0"),
                ],
            ),
            section(
                Section::Worktrees,
                false,
                vec![item(
                    Kind::Worktree,
                    Tint::Muted,
                    "../orbit-api-hotfix",
                    "hotfix",
                )],
            ),
        ],
        synced_minutes_ago: MOCK_SYNCED_MINUTES_AGO,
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
    use super::*;

    #[test]
    fn repo_initials_use_first_two_words() {
        assert_eq!(repo_initials("orbit-api"), "OA");
        assert_eq!(repo_initials("design_tokens.v2"), "DT");
        assert_eq!(repo_initials("cherry"), "C");
        assert_eq!(repo_initials("--"), "");
    }

    #[test]
    fn history_is_the_active_workspace_view() {
        let sidebar = mock_sidebar();
        assert_eq!(sidebar.repo_initials, "OA");
        let selected: Vec<_> = sidebar
            .workspace
            .iter()
            .filter(|item| item.selected)
            .map(|item| item.kind)
            .collect();
        assert_eq!(selected, [WorkspaceKind::History]);
        assert_eq!(sidebar.workspace[0].count, Some(MOCK_CHANGED_FILES));
    }

    #[test]
    fn only_branches_and_pull_requests_are_expanded() {
        let expanded: Vec<_> = mock_sidebar()
            .sections
            .iter()
            .filter(|section| section.expanded)
            .map(|section| section.kind)
            .collect();
        assert_eq!(
            expanded,
            [
                SidebarSectionKind::Branches,
                SidebarSectionKind::PullRequests
            ]
        );
    }

    #[test]
    fn checked_out_branch_is_the_only_selected_item() {
        let sidebar = mock_sidebar();
        let selected: Vec<_> = sidebar
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .filter(|item| item.selected)
            .collect();
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].label, MOCK_BRANCH_NAME);
        assert_eq!(selected[0].kind, SidebarItemKind::Head);
    }
}
