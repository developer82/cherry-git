//! Presenters for repository operations: which toolbar actions are
//! available, the unfinished-operation banner, and the operation dialogs.

use cherry_git_domain::{
    BranchName, BranchNameError, Head, InProgressOperation, RemoteName, RemoteUrl, RemoteUrlError,
    RepositorySnapshot,
};

use crate::presenters::toolbar::branch_label;
use crate::view_models::{
    AddRemoteViewModel, BranchBase, BranchNameProblem, CreateBranchViewModel,
    IntegrateDialogViewModel, IntegrateKind, OperationBannerViewModel, OperationKind,
    RemoteProblem, StashDialogViewModel, ToolbarActionStates,
};

/// Length of abbreviated commit ids in labels.
const SHORT_ID_LENGTH: usize = 7;

/// The view of an unfinished operation.
#[must_use]
pub fn operation_kind(operation: &InProgressOperation) -> OperationKind {
    match *operation {
        InProgressOperation::Merge => OperationKind::Merge,
        InProgressOperation::Rebase { step, total } => OperationKind::Rebase { step, total },
        InProgressOperation::CherryPick => OperationKind::CherryPick,
        InProgressOperation::Revert => OperationKind::Revert,
        InProgressOperation::StashApply => OperationKind::StashApply,
    }
}

/// Branches other than the checked-out one: local, then remote-tracking
/// (without symbolic `<remote>/HEAD` entries).
fn other_branches(snapshot: &RepositorySnapshot) -> Vec<String> {
    let current = snapshot.head.branch_name();
    snapshot
        .local_branches
        .iter()
        .map(|branch| branch.name.as_str())
        .filter(|name| Some(*name) != current)
        .chain(
            snapshot
                .remote_branches
                .iter()
                .map(|branch| branch.name.as_str())
                .filter(|name| !name.ends_with("/HEAD")),
        )
        .map(str::to_owned)
        .collect()
}

/// Which repository actions make sense for `snapshot` (none without a
/// repository). While an operation is unfinished only Fetch is offered:
/// the banner offers continuing or aborting it.
#[must_use]
pub fn action_states(snapshot: Option<&RepositorySnapshot>) -> ToolbarActionStates {
    let Some(snapshot) = snapshot else {
        return ToolbarActionStates::default();
    };
    let has_remote = !snapshot.remotes.is_empty();
    let fetch = has_remote;
    if snapshot.operation.is_some() {
        return ToolbarActionStates {
            fetch,
            ..ToolbarActionStates::default()
        };
    }
    let has_commit = snapshot.head_commit.is_some();
    let on_branch = matches!(snapshot.head, Head::Branch(_));
    let has_other_branch = !other_branches(snapshot).is_empty();
    ToolbarActionStates {
        fetch,
        pull: on_branch && snapshot.upstream.is_some(),
        push: on_branch && has_remote,
        create_branch: has_commit,
        merge: has_commit && has_other_branch,
        rebase: on_branch && has_other_branch,
        stash: has_commit && !snapshot.working_tree.is_clean(),
        pop: !snapshot.stashes.is_empty(),
    }
}

/// The banner for `snapshot`'s unfinished operation, if any.
#[must_use]
pub fn present_banner(snapshot: Option<&RepositorySnapshot>) -> Option<OperationBannerViewModel> {
    let snapshot = snapshot?;
    let operation = snapshot.operation.as_ref()?;
    Some(OperationBannerViewModel {
        kind: operation_kind(operation),
        conflicted: snapshot.working_tree.conflicted,
    })
}

/// The checked-out branch, if a branch (not a detached commit) is checked
/// out.
#[must_use]
pub fn checked_out_branch(snapshot: &RepositorySnapshot) -> Option<String> {
    match &snapshot.head {
        Head::Branch(name) | Head::Unborn(name) => Some(name.clone()),
        Head::Detached(_) => None,
    }
}

/// What is wrong with `text` as a new branch name in `snapshot`.
#[must_use]
pub fn branch_name_problem(text: &str, snapshot: Option<&RepositorySnapshot>) -> BranchNameProblem {
    match BranchName::parse(text) {
        Ok(name) => {
            let exists = snapshot.is_some_and(|snapshot| {
                snapshot
                    .local_branches
                    .iter()
                    .any(|branch| branch.name == name.as_str())
            });
            if exists {
                BranchNameProblem::Exists
            } else {
                BranchNameProblem::None
            }
        }
        Err(BranchNameError::Empty) => BranchNameProblem::Empty,
        Err(BranchNameError::InvalidCharacter) => BranchNameProblem::InvalidCharacter,
        Err(BranchNameError::StartsWithDash) => BranchNameProblem::StartsWithDash,
        Err(BranchNameError::InvalidSequence) => BranchNameProblem::InvalidSequence,
        Err(BranchNameError::InvalidComponent) => BranchNameProblem::InvalidComponent,
    }
}

/// The create-branch dialog: the checked-out commit first, then the other
/// branches, then the commit selected in the history (if it is another
/// commit). The name starts empty.
#[must_use]
pub fn present_create_branch(
    snapshot: &RepositorySnapshot,
    selected_commit: Option<&str>,
) -> CreateBranchViewModel {
    let mut bases = vec![BranchBase {
        label: branch_label(&snapshot.head),
        revision: "HEAD".to_owned(),
    }];
    bases.extend(other_branches(snapshot).into_iter().map(|name| BranchBase {
        label: name.clone(),
        revision: name,
    }));
    let selected = selected_commit
        .filter(|id| snapshot.head_commit.as_deref() != Some(*id))
        .and_then(|id| snapshot.commits.iter().find(|commit| commit.id == id));
    if let Some(commit) = selected {
        let short: String = commit.id.chars().take(SHORT_ID_LENGTH).collect();
        bases.push(BranchBase {
            label: format!("{short} {}", commit.subject),
            revision: commit.id.clone(),
        });
    }
    CreateBranchViewModel {
        bases,
        base_index: 0,
        problem: BranchNameProblem::Empty,
    }
}

/// Name the add-remote dialog suggests when it is free.
const DEFAULT_REMOTE_NAME: &str = "origin";

/// What is wrong with `name` and `url` for a new remote of `snapshot`.
#[must_use]
pub fn remote_problem(
    name: &str,
    url: &str,
    snapshot: Option<&RepositorySnapshot>,
) -> RemoteProblem {
    match RemoteName::parse(name) {
        Err(BranchNameError::Empty) => return RemoteProblem::EmptyName,
        Err(_) => return RemoteProblem::InvalidName,
        Ok(name) => {
            if snapshot.is_some_and(|snapshot| snapshot.remotes.iter().any(|r| r == name.as_str()))
            {
                return RemoteProblem::NameExists;
            }
        }
    }
    match RemoteUrl::parse(url) {
        Ok(_) => RemoteProblem::None,
        Err(RemoteUrlError::Empty) => RemoteProblem::EmptyUrl,
        Err(RemoteUrlError::Invalid) => RemoteProblem::InvalidUrl,
    }
}

/// The add-remote dialog: named `origin` unless the repository has one,
/// with an empty URL.
#[must_use]
pub fn present_add_remote(snapshot: &RepositorySnapshot) -> AddRemoteViewModel {
    let taken = snapshot.remotes.iter().any(|r| r == DEFAULT_REMOTE_NAME);
    let default_name = if taken { "" } else { DEFAULT_REMOTE_NAME }.to_owned();
    let problem = remote_problem(&default_name, "", Some(snapshot));
    AddRemoteViewModel {
        default_name,
        problem,
    }
}

/// The stash dialog.
#[must_use]
pub fn present_stash_dialog(snapshot: &RepositorySnapshot) -> StashDialogViewModel {
    StashDialogViewModel {
        changed_files: snapshot.working_tree.changed,
        untracked_files: snapshot.working_tree.untracked,
    }
}

/// The merge or rebase dialog.
#[must_use]
pub fn present_integrate_dialog(
    kind: IntegrateKind,
    snapshot: &RepositorySnapshot,
) -> IntegrateDialogViewModel {
    IntegrateDialogViewModel {
        kind,
        current_branch: branch_label(&snapshot.head),
        branches: other_branches(snapshot),
        changed_files: snapshot.working_tree.changed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenters::fixtures::fixture_snapshot;
    use cherry_git_domain::{RemoteBranch, WorkingTreeStatus};

    #[test]
    fn add_remote_suggests_origin_unless_taken() {
        let mut snapshot = fixture_snapshot();
        snapshot.remotes.clear();
        let dialog = present_add_remote(&snapshot);
        assert_eq!(dialog.default_name, "origin");
        assert_eq!(dialog.problem, RemoteProblem::EmptyUrl);
        snapshot.remotes = vec!["origin".to_owned()];
        let dialog = present_add_remote(&snapshot);
        assert_eq!(dialog.default_name, "");
        assert_eq!(dialog.problem, RemoteProblem::EmptyName);
    }

    #[test]
    fn remote_problems_check_the_name_then_the_url() {
        let snapshot = fixture_snapshot();
        let url = "https://example.com/r.git";
        let cases = [
            ("", url, RemoteProblem::EmptyName),
            ("my remote", url, RemoteProblem::InvalidName),
            ("-x", "", RemoteProblem::InvalidName),
            ("origin", url, RemoteProblem::NameExists),
            ("upstream", "  ", RemoteProblem::EmptyUrl),
            ("upstream", "--upload-pack=x", RemoteProblem::InvalidUrl),
            ("upstream", url, RemoteProblem::None),
        ];
        for (name, url, problem) in cases {
            assert_eq!(
                remote_problem(name, url, Some(&snapshot)),
                problem,
                "{name:?} {url:?}"
            );
        }
        assert_eq!(remote_problem("origin", url, None), RemoteProblem::None);
    }

    #[test]
    fn no_repository_offers_nothing() {
        assert_eq!(action_states(None), ToolbarActionStates::default());
        assert_eq!(present_banner(None), None);
    }

    #[test]
    fn fixture_repository_offers_every_action() {
        let states = action_states(Some(&fixture_snapshot()));
        assert_eq!(
            states,
            ToolbarActionStates {
                fetch: true,
                pull: true,
                push: true,
                create_branch: true,
                merge: true,
                rebase: true,
                stash: true,
                pop: true,
            }
        );
    }

    #[test]
    fn actions_need_their_preconditions() {
        let mut snapshot = fixture_snapshot();
        snapshot.remotes.clear();
        snapshot.upstream = None;
        snapshot.stashes.clear();
        snapshot.working_tree = WorkingTreeStatus::default();
        let states = action_states(Some(&snapshot));
        assert!(!states.fetch && !states.pull && !states.push);
        assert!(!states.stash && !states.pop);
        assert!(states.merge && states.create_branch);

        snapshot.head = Head::Detached("5d02e7a".into());
        let states = action_states(Some(&snapshot));
        assert!(!states.rebase && !states.push);
        assert!(states.merge, "merging into a detached HEAD is allowed");

        snapshot.head = Head::Unborn("main".into());
        snapshot.head_commit = None;
        snapshot.local_branches.clear();
        snapshot.remote_branches.clear();
        let states = action_states(Some(&snapshot));
        assert!(!states.create_branch && !states.merge && !states.rebase);
    }

    #[test]
    fn unfinished_operation_offers_only_fetch_and_a_banner() {
        let mut snapshot = fixture_snapshot();
        snapshot.operation = Some(InProgressOperation::Rebase { step: 2, total: 3 });
        snapshot.working_tree.conflicted = 2;
        assert_eq!(
            action_states(Some(&snapshot)),
            ToolbarActionStates {
                fetch: true,
                ..ToolbarActionStates::default()
            }
        );
        assert_eq!(
            present_banner(Some(&snapshot)),
            Some(OperationBannerViewModel {
                kind: OperationKind::Rebase { step: 2, total: 3 },
                conflicted: 2,
            })
        );
    }

    #[test]
    fn every_operation_has_a_view() {
        assert_eq!(
            operation_kind(&InProgressOperation::Merge),
            OperationKind::Merge
        );
        assert_eq!(
            operation_kind(&InProgressOperation::CherryPick),
            OperationKind::CherryPick
        );
        assert_eq!(
            operation_kind(&InProgressOperation::Revert),
            OperationKind::Revert
        );
        assert_eq!(
            operation_kind(&InProgressOperation::StashApply),
            OperationKind::StashApply
        );
    }

    #[test]
    fn branch_names_are_checked_against_rules_and_existing_branches() {
        let snapshot = fixture_snapshot();
        let problem = |text| branch_name_problem(text, Some(&snapshot));
        assert_eq!(problem("new/thing"), BranchNameProblem::None);
        assert_eq!(problem(""), BranchNameProblem::Empty);
        assert_eq!(problem("a b"), BranchNameProblem::InvalidCharacter);
        assert_eq!(problem("-a"), BranchNameProblem::StartsWithDash);
        assert_eq!(problem("a..b"), BranchNameProblem::InvalidSequence);
        assert_eq!(problem("a.lock"), BranchNameProblem::InvalidComponent);
        assert_eq!(problem("main"), BranchNameProblem::Exists);
        assert_eq!(branch_name_problem("main", None), BranchNameProblem::None);
    }

    #[test]
    fn create_branch_bases_start_at_head_and_end_with_the_selected_commit() {
        let mut snapshot = fixture_snapshot();
        snapshot.remote_branches.push(RemoteBranch {
            name: "origin/HEAD".into(),
            tip: "x".into(),
        });
        let other = snapshot.commits[5].clone();
        let dialog = present_create_branch(&snapshot, Some(&other.id));
        assert_eq!(dialog.bases[0].label, "main");
        assert_eq!(dialog.bases[0].revision, "HEAD");
        assert!(dialog.bases.iter().all(|base| base.label != "origin/HEAD"));
        assert!(!dialog.bases[1..].iter().any(|base| base.label == "main"));
        let last = dialog.bases.last().unwrap();
        assert_eq!(last.revision, other.id);
        assert!(last.label.ends_with(&other.subject));
        assert_eq!(dialog.problem, BranchNameProblem::Empty);
        let head = snapshot.head_commit.clone().unwrap();
        let without = present_create_branch(&snapshot, Some(&head));
        assert_eq!(without.bases.len(), dialog.bases.len() - 1);
    }

    #[test]
    fn stash_and_integrate_dialogs_show_the_changes() {
        let snapshot = fixture_snapshot();
        let stash = present_stash_dialog(&snapshot);
        assert_eq!(stash.changed_files, snapshot.working_tree.changed);
        let merge = present_integrate_dialog(IntegrateKind::Rebase, &snapshot);
        assert_eq!(merge.kind, IntegrateKind::Rebase);
        assert_eq!(merge.current_branch, "main");
        assert!(!merge.branches.contains(&"main".to_owned()));
        assert!(merge.branches.contains(&"origin/main".to_owned()));
        assert_eq!(merge.changed_files, snapshot.working_tree.changed);
        assert_eq!(checked_out_branch(&snapshot).as_deref(), Some("main"));
        let mut detached = snapshot;
        detached.head = Head::Detached("abc".into());
        assert_eq!(checked_out_branch(&detached), None);
    }
}
