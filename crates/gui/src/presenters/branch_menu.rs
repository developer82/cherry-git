//! Branch menu presenter: lists the open repository's branches, filtered by
//! the search text.

use cherry_git_domain::{BranchTarget, RepositorySnapshot, UpstreamState};

use crate::view_models::{BranchMenuRow, BranchMenuRowKind, BranchMenuViewModel};

/// The branch menu for `snapshot` filtered by `query`, and the branch each
/// row stands for (`None` for titles and notes), in the same order.
///
/// Branches match when their name contains the trimmed query, ignoring
/// case. Sections without matches are left out.
#[must_use]
pub fn present_branch_menu(
    snapshot: Option<&RepositorySnapshot>,
    query: &str,
) -> (BranchMenuViewModel, Vec<Option<BranchTarget>>) {
    let mut rows = Vec::new();
    let mut targets = Vec::new();
    let Some(snapshot) = snapshot else {
        return (BranchMenuViewModel::default(), targets);
    };
    let query = query.trim().to_lowercase();
    let matches = |name: &str| query.is_empty() || name.to_lowercase().contains(&query);
    let current = snapshot.head.branch_name();

    let locals: Vec<_> = snapshot
        .local_branches
        .iter()
        .filter(|branch| matches(&branch.name))
        .collect();
    if !locals.is_empty() {
        rows.push(note(BranchMenuRowKind::LocalHeader));
        targets.push(None);
        for branch in locals {
            rows.push(BranchMenuRow {
                kind: BranchMenuRowKind::Local,
                label: branch.name.clone(),
                meta: upstream_meta(branch.upstream),
                current: current == Some(branch.name.as_str()),
            });
            targets.push(Some(BranchTarget::Local(branch.name.clone())));
        }
    }

    let remotes: Vec<_> = snapshot
        .remote_branches
        .iter()
        .filter(|branch| matches(&branch.name))
        .collect();
    if !remotes.is_empty() {
        rows.push(note(BranchMenuRowKind::RemoteHeader));
        targets.push(None);
        for branch in remotes {
            rows.push(BranchMenuRow {
                kind: BranchMenuRowKind::Remote,
                label: branch.name.clone(),
                meta: String::new(),
                current: false,
            });
            targets.push(Some(BranchTarget::Remote(branch.name.clone())));
        }
    }

    if rows.is_empty() {
        let has_branches =
            !(snapshot.local_branches.is_empty() && snapshot.remote_branches.is_empty());
        rows.push(note(if has_branches {
            BranchMenuRowKind::NoMatches
        } else {
            BranchMenuRowKind::NoBranches
        }));
        targets.push(None);
    }
    (BranchMenuViewModel { rows }, targets)
}

fn note(kind: BranchMenuRowKind) -> BranchMenuRow {
    BranchMenuRow {
        kind,
        label: String::new(),
        meta: String::new(),
        current: false,
    }
}

/// Ahead/behind arrows for a local branch, e.g. `↑2 ↓1`; empty when in
/// sync or untracked.
fn upstream_meta(upstream: UpstreamState) -> String {
    let UpstreamState::Tracking(counts) = upstream else {
        return String::new();
    };
    let mut parts = Vec::new();
    if counts.ahead > 0 {
        parts.push(format!("↑{}", counts.ahead));
    }
    if counts.behind > 0 {
        parts.push(format!("↓{}", counts.behind));
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenters::fixtures::fixture_snapshot;
    use cherry_git_domain::{AheadBehind, LocalBranch, RemoteBranch};

    fn snapshot() -> RepositorySnapshot {
        let mut snapshot = fixture_snapshot();
        snapshot.head = cherry_git_domain::Head::Branch("main".into());
        snapshot.local_branches = vec![
            LocalBranch {
                name: "main".into(),
                tip: "1".into(),
                upstream: UpstreamState::Tracking(AheadBehind {
                    ahead: 2,
                    behind: 1,
                }),
            },
            LocalBranch {
                name: "Feature/Login".into(),
                tip: "2".into(),
                upstream: UpstreamState::None,
            },
        ];
        snapshot.remote_branches = vec![RemoteBranch {
            name: "origin/feature/login".into(),
            tip: "2".into(),
        }];
        snapshot
    }

    fn kinds(menu: &BranchMenuViewModel) -> Vec<BranchMenuRowKind> {
        menu.rows.iter().map(|row| row.kind).collect()
    }

    #[test]
    fn lists_local_then_remote_branches_with_titles() {
        let (menu, targets) = present_branch_menu(Some(&snapshot()), "");
        use BranchMenuRowKind::*;
        assert_eq!(
            kinds(&menu),
            vec![LocalHeader, Local, Local, RemoteHeader, Remote]
        );
        assert!(menu.rows[1].current);
        assert_eq!(menu.rows[1].meta, "↑2 ↓1");
        assert!(!menu.rows[2].current);
        assert_eq!(menu.rows[2].meta, "");
        assert_eq!(targets.len(), menu.rows.len());
        assert_eq!(targets[0], None);
        assert_eq!(
            targets[2],
            Some(BranchTarget::Local("Feature/Login".into()))
        );
        assert_eq!(
            targets[4],
            Some(BranchTarget::Remote("origin/feature/login".into()))
        );
    }

    #[test]
    fn search_ignores_case_and_surrounding_space() {
        let (menu, _) = present_branch_menu(Some(&snapshot()), "  LOGIN ");
        let labels: Vec<_> = menu.rows.iter().map(|row| row.label.as_str()).collect();
        assert_eq!(
            labels,
            vec!["", "Feature/Login", "", "origin/feature/login"]
        );
    }

    #[test]
    fn sections_without_matches_are_left_out() {
        let (menu, targets) = present_branch_menu(Some(&snapshot()), "main");
        assert_eq!(
            kinds(&menu),
            vec![BranchMenuRowKind::LocalHeader, BranchMenuRowKind::Local]
        );
        assert_eq!(targets[1], Some(BranchTarget::Local("main".into())));
    }

    #[test]
    fn no_match_and_no_branch_notes() {
        let (menu, targets) = present_branch_menu(Some(&snapshot()), "zzz");
        assert_eq!(kinds(&menu), vec![BranchMenuRowKind::NoMatches]);
        assert_eq!(targets, vec![None]);

        let mut empty = snapshot();
        empty.local_branches.clear();
        empty.remote_branches.clear();
        let (menu, _) = present_branch_menu(Some(&empty), "");
        assert_eq!(kinds(&menu), vec![BranchMenuRowKind::NoBranches]);
    }

    #[test]
    fn without_a_repository_the_menu_is_empty() {
        let (menu, targets) = present_branch_menu(None, "");
        assert!(menu.rows.is_empty());
        assert!(targets.is_empty());
    }

    #[test]
    fn behind_only_and_gone_upstreams() {
        let behind = UpstreamState::Tracking(AheadBehind {
            ahead: 0,
            behind: 3,
        });
        assert_eq!(upstream_meta(behind), "↓3");
        assert_eq!(upstream_meta(UpstreamState::Gone), "");
        assert_eq!(
            upstream_meta(UpstreamState::Tracking(AheadBehind::default())),
            ""
        );
    }
}
