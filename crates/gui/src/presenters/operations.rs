//! Presenters for repository operations: which toolbar actions are
//! available, the unfinished-operation banner, and the operation dialogs.

use cherry_git_domain::{
    BookmarkNameProblem, BranchName, BranchNameError, Commit, Head, InProgressOperation,
    RemoteName, RemoteUrl, RemoteUrlError, RepositorySnapshot, TagName, bookmark_name,
};

use crate::presenters::toolbar::branch_label;
use crate::view_models::{
    AddRemoteViewModel, BranchBase, BranchNameProblem, CommitDialogKind, CommitDialogViewModel,
    CommitNameProblem, CreateBranchViewModel, IntegrateDialogViewModel, IntegrateKind,
    OperationBannerViewModel, OperationKind, RemoteProblem, StashDialogViewModel,
    ToolbarActionStates,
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
/// commit). The name starts empty. With `start_at_commit`, the selected
/// commit (the checked-out one when it is that commit) is the starting
/// point picked; otherwise the checked-out commit is.
#[must_use]
pub fn present_create_branch(
    snapshot: &RepositorySnapshot,
    selected_commit: Option<&str>,
    start_at_commit: bool,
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
    let mut base_index = 0;
    if let Some(commit) = selected {
        bases.push(BranchBase {
            label: commit_label(commit),
            revision: commit.id.clone(),
        });
        if start_at_commit {
            base_index = bases.len() - 1;
        }
    }
    CreateBranchViewModel {
        bases,
        base_index,
        problem: BranchNameProblem::Empty,
    }
}

/// Short id and subject of `commit`, as shown in dialogs.
#[must_use]
pub fn commit_label(commit: &Commit) -> String {
    let short: String = commit.id.chars().take(SHORT_ID_LENGTH).collect();
    format!("{short} {}", commit.subject)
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

/// The merge or rebase dialog. With `commit` (picked in the history), that
/// commit is listed first and picked; otherwise the first branch is.
#[must_use]
pub fn present_integrate_dialog(
    kind: IntegrateKind,
    snapshot: &RepositorySnapshot,
    commit: Option<&str>,
) -> IntegrateDialogViewModel {
    let branches = other_branches(snapshot);
    let mut revisions = branches.clone();
    let mut labels = branches;
    if let Some(commit) = commit.and_then(|id| snapshot.commits.iter().find(|c| c.id == id)) {
        labels.insert(0, commit_label(commit));
        revisions.insert(0, commit.id.clone());
    }
    IntegrateDialogViewModel {
        kind,
        current_branch: branch_label(&snapshot.head),
        branches: labels,
        revisions,
        selected: 0,
        changed_files: snapshot.working_tree.changed,
    }
}

/// What is wrong with `text` as the name of a new tag in `snapshot`.
#[must_use]
pub fn tag_name_problem(text: &str, snapshot: Option<&RepositorySnapshot>) -> CommitNameProblem {
    match TagName::parse(text) {
        Ok(name) => {
            let exists = snapshot
                .is_some_and(|snapshot| snapshot.tags.iter().any(|tag| tag.name == name.as_str()));
            if exists {
                CommitNameProblem::Exists
            } else {
                CommitNameProblem::None
            }
        }
        Err(BranchNameError::Empty) => CommitNameProblem::Empty,
        Err(BranchNameError::InvalidCharacter) => CommitNameProblem::InvalidCharacter,
        Err(BranchNameError::StartsWithDash) => CommitNameProblem::StartsWithDash,
        Err(BranchNameError::InvalidSequence) => CommitNameProblem::InvalidSequence,
        Err(BranchNameError::InvalidComponent) => CommitNameProblem::InvalidComponent,
    }
}

/// What is wrong with `text` as a bookmark name.
#[must_use]
pub fn bookmark_name_problem(text: &str) -> CommitNameProblem {
    match bookmark_name(text) {
        Ok(_) => CommitNameProblem::None,
        Err(BookmarkNameProblem::Empty) => CommitNameProblem::Empty,
        Err(BookmarkNameProblem::InvalidCharacter) => CommitNameProblem::InvalidCharacter,
        Err(BookmarkNameProblem::TooLong) => CommitNameProblem::TooLong,
    }
}

/// The commit dialog of `kind` for the commit `commit_id` in `snapshot`.
/// A bookmark starts named after the commit's subject (or its existing
/// bookmark name, `bookmark`); a tag starts unnamed. `None` when the commit
/// is not in the loaded history.
#[must_use]
pub fn present_commit_dialog(
    kind: CommitDialogKind,
    snapshot: &RepositorySnapshot,
    commit_id: &str,
    bookmark: Option<&str>,
) -> Option<CommitDialogViewModel> {
    let commit = snapshot
        .commits
        .iter()
        .find(|commit| commit.id == commit_id)?;
    let name = match kind {
        CommitDialogKind::Bookmark => {
            bookmark.map_or_else(|| commit.subject.chars().take(60).collect(), str::to_owned)
        }
        _ => String::new(),
    };
    let problem = match kind {
        CommitDialogKind::Tag => tag_name_problem(&name, Some(snapshot)),
        CommitDialogKind::Bookmark => bookmark_name_problem(&name),
        CommitDialogKind::Reset | CommitDialogKind::Revert => CommitNameProblem::None,
    };
    Some(CommitDialogViewModel {
        kind,
        commit_label: commit_label(commit),
        branch: branch_label(&snapshot.head),
        changed_files: snapshot.working_tree.changed,
        can_push: !snapshot.remotes.is_empty(),
        name,
        problem,
    })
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
        let dialog = present_create_branch(&snapshot, Some(&other.id), false);
        assert_eq!(dialog.base_index, 0);
        let picked = present_create_branch(&snapshot, Some(&other.id), true);
        assert_eq!(picked.base_index, picked.bases.len() - 1);
        assert_eq!(dialog.bases[0].label, "main");
        assert_eq!(dialog.bases[0].revision, "HEAD");
        assert!(dialog.bases.iter().all(|base| base.label != "origin/HEAD"));
        assert!(!dialog.bases[1..].iter().any(|base| base.label == "main"));
        let last = dialog.bases.last().unwrap();
        assert_eq!(last.revision, other.id);
        assert!(last.label.ends_with(&other.subject));
        assert_eq!(dialog.problem, BranchNameProblem::Empty);
        let head = snapshot.head_commit.clone().unwrap();
        let without = present_create_branch(&snapshot, Some(&head), true);
        assert_eq!(without.bases.len(), dialog.bases.len() - 1);
        assert_eq!(without.base_index, 0, "the checked-out commit is first");
    }

    #[test]
    fn stash_and_integrate_dialogs_show_the_changes() {
        let snapshot = fixture_snapshot();
        let stash = present_stash_dialog(&snapshot);
        assert_eq!(stash.changed_files, snapshot.working_tree.changed);
        let merge = present_integrate_dialog(IntegrateKind::Rebase, &snapshot, None);
        assert_eq!(merge.branches, merge.revisions);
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

    #[test]
    fn integrating_a_commit_lists_it_first() {
        let snapshot = fixture_snapshot();
        let commit = snapshot.commits[3].clone();
        let dialog = present_integrate_dialog(IntegrateKind::Merge, &snapshot, Some(&commit.id));
        assert_eq!(dialog.revisions[0], commit.id);
        assert_eq!(dialog.branches[0], commit_label(&commit));
        assert_eq!(dialog.selected, 0);
        assert_eq!(dialog.branches.len(), dialog.revisions.len());
        let unknown = present_integrate_dialog(IntegrateKind::Merge, &snapshot, Some("nope"));
        assert_eq!(unknown.branches, unknown.revisions);
    }

    #[test]
    fn tag_names_follow_git_rules_and_must_be_new() {
        let mut snapshot = fixture_snapshot();
        snapshot.tags.push(cherry_git_domain::Tag {
            name: "v1".into(),
            target: "x".into(),
            date: String::new(),
        });
        for (text, problem) in [
            ("v2", CommitNameProblem::None),
            ("v1", CommitNameProblem::Exists),
            ("", CommitNameProblem::Empty),
            ("a b", CommitNameProblem::InvalidCharacter),
            ("-v", CommitNameProblem::StartsWithDash),
            ("a..b", CommitNameProblem::InvalidSequence),
            ("v.lock", CommitNameProblem::InvalidComponent),
        ] {
            assert_eq!(tag_name_problem(text, Some(&snapshot)), problem, "{text}");
        }
        assert_eq!(tag_name_problem("v1", None), CommitNameProblem::None);
    }

    #[test]
    fn bookmark_names_are_checked() {
        assert_eq!(bookmark_name_problem(" Good "), CommitNameProblem::None);
        assert_eq!(bookmark_name_problem("  "), CommitNameProblem::Empty);
        assert_eq!(
            bookmark_name_problem("a\u{7}"),
            CommitNameProblem::InvalidCharacter
        );
        assert_eq!(
            bookmark_name_problem(&"x".repeat(500)),
            CommitNameProblem::TooLong
        );
    }

    #[test]
    fn commit_dialogs_describe_the_commit() {
        let snapshot = fixture_snapshot();
        let commit = snapshot.commits[2].clone();
        let tag =
            present_commit_dialog(CommitDialogKind::Tag, &snapshot, &commit.id, None).unwrap();
        assert_eq!(tag.commit_label, commit_label(&commit));
        assert_eq!(tag.branch, "main");
        assert_eq!(tag.name, "");
        assert_eq!(tag.problem, CommitNameProblem::Empty);
        assert_eq!(tag.can_push, !snapshot.remotes.is_empty());
        let bookmark =
            present_commit_dialog(CommitDialogKind::Bookmark, &snapshot, &commit.id, None).unwrap();
        assert!(commit.subject.starts_with(&bookmark.name));
        let renamed = present_commit_dialog(
            CommitDialogKind::Bookmark,
            &snapshot,
            &commit.id,
            Some("Mine"),
        )
        .unwrap();
        assert_eq!(renamed.name, "Mine");
        assert_eq!(renamed.problem, CommitNameProblem::None);
        let reset =
            present_commit_dialog(CommitDialogKind::Reset, &snapshot, &commit.id, None).unwrap();
        assert_eq!(reset.problem, CommitNameProblem::None);
        assert_eq!(reset.changed_files, snapshot.working_tree.changed);
        assert!(present_commit_dialog(CommitDialogKind::Revert, &snapshot, "nope", None).is_none());
    }
}
