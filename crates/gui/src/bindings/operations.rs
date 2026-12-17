//! Operation view models (banner, dialogs, conflict resolver) ⇄ Slint.

use slint::{ModelRc, SharedString, VecModel};

use super::main_area::{slint_int, update_in_place};
use crate::ui::{
    AddRemoteData, BranchNameProblem as SlintNameProblem, CommitAction as SlintCommitAction,
    CommitDialogBridge, CommitDialogKind as SlintCommitDialogKind,
    CommitNameProblem as SlintCommitNameProblem, ConfirmData, ConfirmKind as SlintConfirmKind,
    ConflictFileRowData, ConflictHunkData, ConflictKindData, ConflictResolverData,
    CreateBranchData, CredentialData, CredentialKindData, DropdownItem, HunkChoiceData,
    IntegrateDialogData, MainWindow, MergeModeChoice, OperationBannerData, OperationKindData,
    PushToBridge, RemoteProblem as SlintRemoteProblem, StashDialogData,
};
use crate::view_models::{
    AddRemoteViewModel, BranchNameProblem, CommitAction, CommitDialogKind, CommitDialogViewModel,
    CommitNameProblem, ConfirmKind, ConflictFileKind, ConflictResolverViewModel,
    CreateBranchViewModel, CredentialPromptKind, CredentialViewModel, HunkChoiceView,
    IntegrateDialogViewModel, IntegrateKind, OperationBannerViewModel, OperationKind,
    PushToViewModel, RemoteProblem, StashDialogViewModel,
};
use cherry_git_domain::{MergeMode, ResetMode};
use slint::ComponentHandle;

/// The Slint kind and rebase progress of `kind`.
fn operation_data(kind: Option<OperationKind>) -> (OperationKindData, i32, i32) {
    match kind {
        None => (OperationKindData::None, 0, 0),
        Some(OperationKind::Merge) => (OperationKindData::Merge, 0, 0),
        Some(OperationKind::Rebase { step, total }) => {
            (OperationKindData::Rebase, slint_int(step), slint_int(total))
        }
        Some(OperationKind::CherryPick) => (OperationKindData::CherryPick, 0, 0),
        Some(OperationKind::Revert) => (OperationKindData::Revert, 0, 0),
        Some(OperationKind::StashApply) => (OperationKindData::StashApply, 0, 0),
    }
}

/// The banner data (`kind: none` hides it).
pub(crate) fn banner_data(banner: Option<&OperationBannerViewModel>) -> OperationBannerData {
    let (kind, step, total) = operation_data(banner.map(|banner| banner.kind));
    OperationBannerData {
        kind,
        step,
        total,
        conflicted: banner.map_or(0, |banner| slint_int(banner.conflicted)),
    }
}

/// Shows the banner for `banner` (none hides it). `busy` disables its
/// buttons while Continue or Abort runs.
pub(crate) fn apply_banner(
    window: &MainWindow,
    banner: Option<&OperationBannerViewModel>,
    busy: bool,
) {
    window.set_operation_banner(banner_data(banner));
    window.set_operation_busy(busy);
}

fn dropdown(labels: impl IntoIterator<Item = String>) -> ModelRc<DropdownItem> {
    ModelRc::new(VecModel::from(
        labels
            .into_iter()
            .map(|label| DropdownItem {
                label: label.into(),
                enabled: true,
            })
            .collect::<Vec<_>>(),
    ))
}

fn name_problem(problem: BranchNameProblem) -> SlintNameProblem {
    match problem {
        BranchNameProblem::None => SlintNameProblem::None,
        BranchNameProblem::Empty => SlintNameProblem::Empty,
        BranchNameProblem::InvalidCharacter => SlintNameProblem::InvalidCharacter,
        BranchNameProblem::StartsWithDash => SlintNameProblem::StartsWithDash,
        BranchNameProblem::InvalidSequence => SlintNameProblem::InvalidSequence,
        BranchNameProblem::InvalidComponent => SlintNameProblem::InvalidComponent,
        BranchNameProblem::Exists => SlintNameProblem::Exists,
        BranchNameProblem::Clashes => SlintNameProblem::Clashes,
    }
}

/// Opens the create-branch dialog for `dialog` with an empty name, or
/// closes it (`None`).
pub(crate) fn apply_create_branch(window: &MainWindow, dialog: Option<&CreateBranchViewModel>) {
    if let Some(dialog) = dialog {
        window.set_create_branch(CreateBranchData {
            bases: dropdown(dialog.bases.iter().map(|base| base.label.clone())),
            problem: name_problem(dialog.problem),
        });
        window.set_create_branch_name(SharedString::new());
        window.set_create_branch_base(slint_int(dialog.base_index));
        window.set_create_branch_switch(true);
    }
    window.set_create_branch_open(dialog.is_some());
}

/// Shows `problem` under the name field of the open create-branch dialog.
pub(crate) fn apply_branch_name_problem(window: &MainWindow, problem: BranchNameProblem) {
    let mut data = window.get_create_branch();
    data.problem = name_problem(problem);
    window.set_create_branch(data);
}

fn remote_problem(problem: RemoteProblem) -> SlintRemoteProblem {
    match problem {
        RemoteProblem::None => SlintRemoteProblem::None,
        RemoteProblem::EmptyName => SlintRemoteProblem::EmptyName,
        RemoteProblem::InvalidName => SlintRemoteProblem::InvalidName,
        RemoteProblem::NameExists => SlintRemoteProblem::NameExists,
        RemoteProblem::EmptyUrl => SlintRemoteProblem::EmptyUrl,
        RemoteProblem::InvalidUrl => SlintRemoteProblem::InvalidUrl,
    }
}

/// Opens the add-remote dialog with its suggested name and an empty URL,
/// or closes it (`None`).
pub(crate) fn apply_add_remote(window: &MainWindow, dialog: Option<&AddRemoteViewModel>) {
    if let Some(dialog) = dialog {
        window.set_add_remote(AddRemoteData {
            problem: remote_problem(dialog.problem),
        });
        window.set_add_remote_name(dialog.default_name.as_str().into());
        window.set_add_remote_url(SharedString::new());
    }
    window.set_add_remote_open(dialog.is_some());
}

/// Shows `problem` in the open add-remote dialog.
pub(crate) fn apply_remote_problem(window: &MainWindow, problem: RemoteProblem) {
    window.set_add_remote(AddRemoteData {
        problem: remote_problem(problem),
    });
}

/// Opens the stash dialog (empty message, untracked files included), or
/// closes it.
pub(crate) fn apply_stash_dialog(window: &MainWindow, dialog: Option<&StashDialogViewModel>) {
    if let Some(dialog) = dialog {
        window.set_stash_dialog(StashDialogData {
            changed_files: slint_int(dialog.changed_files),
            untracked_files: slint_int(dialog.untracked_files),
        });
        window.set_stash_message(SharedString::new());
        window.set_stash_include_untracked(true);
    }
    window.set_stash_open(dialog.is_some());
}

/// Opens the merge / rebase dialog (first branch, default mode, no
/// autostash), or closes it.
pub(crate) fn apply_integrate_dialog(
    window: &MainWindow,
    dialog: Option<&IntegrateDialogViewModel>,
) {
    if let Some(dialog) = dialog {
        window.set_integrate(IntegrateDialogData {
            rebase: dialog.kind == IntegrateKind::Rebase,
            current_branch: dialog.current_branch.as_str().into(),
            branches: dropdown(dialog.branches.iter().cloned()),
            changed_files: slint_int(dialog.changed_files),
        });
        window.set_integrate_branch(slint_int(dialog.selected));
        window.set_integrate_mode(0);
        window.set_integrate_autostash(false);
    }
    window.set_integrate_open(dialog.is_some());
}

/// Converts a commit-row menu action picked in the UI.
pub(crate) fn commit_action_from_slint(action: SlintCommitAction) -> CommitAction {
    match action {
        SlintCommitAction::Branch => CommitAction::Branch,
        SlintCommitAction::Tag => CommitAction::Tag,
        SlintCommitAction::Bookmark => CommitAction::Bookmark,
        SlintCommitAction::Merge => CommitAction::Merge,
        SlintCommitAction::Rebase => CommitAction::Rebase,
        SlintCommitAction::CherryPick => CommitAction::CherryPick,
        SlintCommitAction::ContinueCherryPick => CommitAction::ContinueCherryPick,
        SlintCommitAction::AbortCherryPick => CommitAction::AbortCherryPick,
        SlintCommitAction::Reset => CommitAction::Reset,
        SlintCommitAction::Revert => CommitAction::Revert,
        SlintCommitAction::Patch => CommitAction::Patch,
        SlintCommitAction::Archive => CommitAction::Archive,
        SlintCommitAction::CopyFullSha => CommitAction::CopyFullSha,
        SlintCommitAction::CopyLink => CommitAction::CopyLink,
        SlintCommitAction::CreateWorktree => CommitAction::CreateWorktree,
        SlintCommitAction::CompareWithWorkingTree => CommitAction::CompareWithWorkingTree,
    }
}

fn commit_name_problem(problem: CommitNameProblem) -> SlintCommitNameProblem {
    match problem {
        CommitNameProblem::None => SlintCommitNameProblem::None,
        CommitNameProblem::Empty => SlintCommitNameProblem::Empty,
        CommitNameProblem::InvalidCharacter => SlintCommitNameProblem::InvalidCharacter,
        CommitNameProblem::StartsWithDash => SlintCommitNameProblem::StartsWithDash,
        CommitNameProblem::InvalidSequence => SlintCommitNameProblem::InvalidSequence,
        CommitNameProblem::InvalidComponent => SlintCommitNameProblem::InvalidComponent,
        CommitNameProblem::Exists => SlintCommitNameProblem::Exists,
        CommitNameProblem::TooLong => SlintCommitNameProblem::TooLong,
    }
}

/// Opens the commit dialog for `dialog` (resetting its fields: no message,
/// no push or stage-only, mixed reset), or closes it.
pub(crate) fn apply_commit_dialog(window: &MainWindow, dialog: Option<&CommitDialogViewModel>) {
    let bridge = window.global::<CommitDialogBridge>();
    if let Some(dialog) = dialog {
        bridge.set_kind(match dialog.kind {
            CommitDialogKind::Tag => SlintCommitDialogKind::Tag,
            CommitDialogKind::Bookmark => SlintCommitDialogKind::Bookmark,
            CommitDialogKind::Reset => SlintCommitDialogKind::Reset,
            CommitDialogKind::Revert => SlintCommitDialogKind::Revert,
        });
        bridge.set_commit_label(dialog.commit_label.as_str().into());
        bridge.set_branch(dialog.branch.as_str().into());
        bridge.set_changed_files(slint_int(dialog.changed_files));
        bridge.set_can_push(dialog.can_push);
        bridge.set_problem(commit_name_problem(dialog.problem));
        bridge.set_name(dialog.name.as_str().into());
        bridge.set_message(SharedString::new());
        bridge.set_option(false);
        bridge.set_mode_index(1);
    }
    bridge.set_open(dialog.is_some());
}

/// Shows `dialog` in the Push to… dialog (opening it if needed), or closes
/// it (`None`).
pub(crate) fn apply_push_to(window: &MainWindow, dialog: Option<&PushToViewModel>) {
    let bridge = window.global::<PushToBridge>();
    if let Some(dialog) = dialog {
        bridge.set_branch(dialog.branch.as_str().into());
        bridge.set_remotes(dropdown(dialog.remotes.iter().cloned()));
        bridge.set_remote_index(slint_int(dialog.remote_index));
        bridge.set_name(dialog.name.as_str().into());
        bridge.set_rows(ModelRc::new(VecModel::from(
            dialog
                .rows
                .iter()
                .map(SharedString::from)
                .collect::<Vec<_>>(),
        )));
        bridge.set_branch_count(slint_int(dialog.branch_count));
        bridge.set_problem(name_problem(dialog.problem));
        bridge.set_clash(dialog.clash.as_str().into());
        bridge.set_target(dialog.target.as_str().into());
        bridge.set_creates(dialog.creates);
        bridge.set_can_track(dialog.can_track);
        bridge.set_track(dialog.track);
    }
    bridge.set_open(dialog.is_some());
}

/// Asks (above the Push to… dialog) whether to create the remote branch, or
/// stops asking.
pub(crate) fn apply_push_to_create(window: &MainWindow, ask: bool) {
    window.global::<PushToBridge>().set_create_open(ask);
}

/// Shows `problem` under the name field of the open commit dialog.
pub(crate) fn apply_commit_name_problem(window: &MainWindow, problem: CommitNameProblem) {
    window
        .global::<CommitDialogBridge>()
        .set_problem(commit_name_problem(problem));
}

/// What the user entered in the open commit dialog: name, message, the
/// option (push a tag / only stage a revert), and the reset mode.
pub(crate) fn commit_dialog_values(window: &MainWindow) -> (String, String, bool, ResetMode) {
    let bridge = window.global::<CommitDialogBridge>();
    let mode = match bridge.get_mode_index() {
        0 => ResetMode::Soft,
        2 => ResetMode::Hard,
        _ => ResetMode::Mixed,
    };
    (
        bridge.get_name().into(),
        bridge.get_message().into(),
        bridge.get_option(),
        mode,
    )
}

/// The Slint data of a confirmation.
pub(crate) fn confirm_data(kind: &ConfirmKind) -> ConfirmData {
    match kind {
        ConfirmKind::ForcePush { branch } => ConfirmData {
            kind: SlintConfirmKind::ForcePush,
            arg: branch.as_str().into(),
            operation: OperationKindData::None,
            ..ConfirmData::default()
        },
        ConfirmKind::PullWithChanges { changed_files } => ConfirmData {
            kind: SlintConfirmKind::PullWithChanges,
            arg: changed_files.to_string().into(),
            operation: OperationKindData::None,
            ..ConfirmData::default()
        },
        ConfirmKind::AbortOperation(operation) => ConfirmData {
            kind: SlintConfirmKind::AbortOperation,
            arg: SharedString::new(),
            operation: operation_data(Some(*operation)).0,
            ..ConfirmData::default()
        },
        ConfirmKind::DiscardFile { name } => ConfirmData {
            kind: SlintConfirmKind::DiscardFile,
            arg: name.as_str().into(),
            operation: OperationKindData::None,
            ..ConfirmData::default()
        },
        ConfirmKind::TrashEntry { name, folder } => ConfirmData {
            kind: if *folder {
                SlintConfirmKind::TrashFolder
            } else {
                SlintConfirmKind::TrashFile
            },
            arg: name.as_str().into(),
            operation: OperationKindData::None,
            ..ConfirmData::default()
        },
        ConfirmKind::DiscardAll { count } => ConfirmData {
            kind: SlintConfirmKind::DiscardAll,
            arg: count.to_string().into(),
            operation: OperationKindData::None,
            ..ConfirmData::default()
        },
        ConfirmKind::DiscardHunk { name } => ConfirmData {
            kind: SlintConfirmKind::DiscardHunk,
            arg: name.as_str().into(),
            operation: OperationKindData::None,
            ..ConfirmData::default()
        },
        ConfirmKind::AmendPushed => ConfirmData {
            kind: SlintConfirmKind::AmendPushed,
            arg: SharedString::new(),
            operation: OperationKindData::None,
            ..ConfirmData::default()
        },
        ConfirmKind::DropStash { message } => ConfirmData {
            kind: SlintConfirmKind::DropStash,
            arg: message.as_str().into(),
            operation: OperationKindData::None,
            ..ConfirmData::default()
        },
        ConfirmKind::DeleteBranch { branch, remote } => ConfirmData {
            kind: SlintConfirmKind::DeleteBranch,
            arg: branch.as_str().into(),
            option: remote.as_deref().unwrap_or_default().into(),
            ..ConfirmData::default()
        },
        ConfirmKind::DeleteRemoteBranch { branch } => ConfirmData {
            kind: SlintConfirmKind::DeleteRemoteBranch,
            arg: branch.as_str().into(),
            ..ConfirmData::default()
        },
        ConfirmKind::ForceDeleteBranch { branch } => ConfirmData {
            kind: SlintConfirmKind::ForceDeleteBranch,
            arg: branch.as_str().into(),
            ..ConfirmData::default()
        },
        ConfirmKind::ClearRecentHistory { count } => ConfirmData {
            kind: SlintConfirmKind::ClearRecentHistory,
            arg: count.to_string().into(),
            ..ConfirmData::default()
        },
        ConfirmKind::RemoveWorktree { path } => ConfirmData {
            kind: SlintConfirmKind::RemoveWorktree,
            arg: path.as_str().into(),
            operation: OperationKindData::None,
            ..ConfirmData::default()
        },
    }
}

/// Opens the confirmation dialog for `kind`, or closes it.
pub(crate) fn apply_confirm(window: &MainWindow, kind: Option<&ConfirmKind>) {
    if let Some(kind) = kind {
        window.set_confirm(confirm_data(kind));
    }
    window.set_confirm_open(kind.is_some());
}

/// Opens the credential dialog for `prompt` or closes it; the answer field
/// is cleared either way so no secret stays in the UI.
pub(crate) fn apply_credential(window: &MainWindow, prompt: Option<&CredentialViewModel>) {
    if let Some(prompt) = prompt {
        window.set_credential(CredentialData {
            kind: match prompt.kind {
                CredentialPromptKind::Username => CredentialKindData::Username,
                CredentialPromptKind::Password => CredentialKindData::Password,
                CredentialPromptKind::Passphrase => CredentialKindData::Passphrase,
                CredentialPromptKind::Confirm => CredentialKindData::Confirm,
            },
            prompt: prompt.prompt.as_str().into(),
        });
    }
    window.set_credential_answer(SharedString::new());
    window.set_credential_open(prompt.is_some());
}

/// Converts a merge mode picked in the UI.
pub(crate) fn merge_mode_from_slint(mode: MergeModeChoice) -> MergeMode {
    match mode {
        MergeModeChoice::FastForwardIfPossible => MergeMode::FastForwardIfPossible,
        MergeModeChoice::NoFastForward => MergeMode::NoFastForward,
        MergeModeChoice::FastForwardOnly => MergeMode::FastForwardOnly,
        MergeModeChoice::Squash => MergeMode::Squash,
    }
}

fn hunk_choice_data(choice: HunkChoiceView) -> HunkChoiceData {
    match choice {
        HunkChoiceView::Unresolved => HunkChoiceData::Unresolved,
        HunkChoiceView::Ours => HunkChoiceData::Ours,
        HunkChoiceView::Theirs => HunkChoiceData::Theirs,
        HunkChoiceView::OursThenTheirs => HunkChoiceData::OursThenTheirs,
        HunkChoiceView::TheirsThenOurs => HunkChoiceData::TheirsThenOurs,
    }
}

/// Converts a hunk choice picked in the UI.
pub(crate) fn hunk_choice_from_slint(choice: HunkChoiceData) -> HunkChoiceView {
    match choice {
        HunkChoiceData::Unresolved => HunkChoiceView::Unresolved,
        HunkChoiceData::Ours => HunkChoiceView::Ours,
        HunkChoiceData::Theirs => HunkChoiceView::Theirs,
        HunkChoiceData::OursThenTheirs => HunkChoiceView::OursThenTheirs,
        HunkChoiceData::TheirsThenOurs => HunkChoiceView::TheirsThenOurs,
    }
}

fn conflict_kind_data(kind: ConflictFileKind) -> ConflictKindData {
    match kind {
        ConflictFileKind::Content => ConflictKindData::Content,
        ConflictFileKind::DeletedByUs => ConflictKindData::DeletedByUs,
        ConflictFileKind::DeletedByThem => ConflictKindData::DeletedByThem,
        ConflictFileKind::Binary => ConflictKindData::Binary,
    }
}

/// The resolver's summary data.
pub(crate) fn resolver_data(view: &ConflictResolverViewModel) -> ConflictResolverData {
    ConflictResolverData {
        operation: operation_data(view.operation).0,
        ours_label: view.ours_label.as_str().into(),
        theirs_label: view.theirs_label.as_str().into(),
        has_file: view.file_kind.is_some(),
        file_kind: conflict_kind_data(view.file_kind.unwrap_or(ConflictFileKind::Content)),
        busy: view.busy,
        edited: view.edited,
        markers_left: view.markers_left,
        can_mark_resolved: view.can_mark_resolved,
        resolved_count: slint_int(view.resolved_count),
        total_count: slint_int(view.files.len()),
        all_resolved: view.all_resolved,
    }
}

/// Shows the resolver for `view`, or hides it (`None`). Rows are updated in
/// place so cards keep their animation state; the result text is only set
/// when it differs, so the editor keeps its cursor while the user types.
pub(crate) fn apply_resolver(window: &MainWindow, view: Option<&ConflictResolverViewModel>) {
    let Some(view) = view else {
        window.set_resolver_open(false);
        return;
    };
    window.set_resolver(resolver_data(view));
    let files: Vec<ConflictFileRowData> = view
        .files
        .iter()
        .map(|file| ConflictFileRowData {
            path: file.path.as_str().into(),
            kind: conflict_kind_data(file.kind),
            resolved: file.resolved,
            selected: file.selected,
        })
        .collect();
    let hunks: Vec<ConflictHunkData> = view
        .hunks
        .iter()
        .map(|hunk| ConflictHunkData {
            ours: hunk.ours.as_str().into(),
            theirs: hunk.theirs.as_str().into(),
            choice: hunk_choice_data(hunk.choice),
        })
        .collect();
    window.set_resolver_files(update_in_place(
        window.get_resolver_files(),
        ModelRc::new(VecModel::from(files)),
    ));
    window.set_resolver_hunks(update_in_place(
        window.get_resolver_hunks(),
        ModelRc::new(VecModel::from(hunks)),
    ));
    if window.get_resolver_result() != view.result.as_str() {
        window.set_resolver_result(view.result.as_str().into());
    }
    window.set_resolver_open(true);
}

/// Number of rows in the resolver's hunk model (for tests).
#[cfg(test)]
pub(crate) fn resolver_hunk_count(window: &MainWindow) -> usize {
    slint::Model::row_count(&window.get_resolver_hunks())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_models::{BranchBase, ConflictFileRow, ConflictHunkView};
    use slint::Model;

    #[test]
    fn banner_maps_kind_and_progress() {
        let data = banner_data(Some(&OperationBannerViewModel {
            kind: OperationKind::Rebase { step: 2, total: 5 },
            conflicted: 3,
        }));
        assert_eq!(data.kind, OperationKindData::Rebase);
        assert_eq!((data.step, data.total, data.conflicted), (2, 5, 3));
        assert_eq!(banner_data(None).kind, OperationKindData::None);
        for (kind, expected) in [
            (OperationKind::Merge, OperationKindData::Merge),
            (OperationKind::CherryPick, OperationKindData::CherryPick),
            (OperationKind::Revert, OperationKindData::Revert),
            (OperationKind::StashApply, OperationKindData::StashApply),
        ] {
            assert_eq!(operation_data(Some(kind)).0, expected);
        }
    }

    #[test]
    fn confirmations_carry_their_argument() {
        let force = confirm_data(&ConfirmKind::ForcePush {
            branch: "main".into(),
        });
        assert_eq!(force.kind, SlintConfirmKind::ForcePush);
        assert_eq!(force.arg, "main");
        let pull = confirm_data(&ConfirmKind::PullWithChanges { changed_files: 4 });
        assert_eq!(pull.arg, "4");
        let abort = confirm_data(&ConfirmKind::AbortOperation(OperationKind::Merge));
        assert_eq!(abort.operation, OperationKindData::Merge);
        assert_eq!(abort.option, "");
    }

    #[test]
    fn branch_deletion_offers_the_remote_branch_only_when_tracked() {
        let tracked = confirm_data(&ConfirmKind::DeleteBranch {
            branch: "topic".into(),
            remote: Some("origin/topic".into()),
        });
        assert_eq!(tracked.kind, SlintConfirmKind::DeleteBranch);
        assert_eq!(
            (tracked.arg.as_str(), tracked.option.as_str()),
            ("topic", "origin/topic")
        );
        let local = confirm_data(&ConfirmKind::DeleteBranch {
            branch: "topic".into(),
            remote: None,
        });
        assert_eq!(local.option, "");
        let force = confirm_data(&ConfirmKind::ForceDeleteBranch {
            branch: "topic".into(),
        });
        assert_eq!(force.kind, SlintConfirmKind::ForceDeleteBranch);
        assert_eq!((force.arg.as_str(), force.option.as_str()), ("topic", ""));
        let remote = confirm_data(&ConfirmKind::DeleteRemoteBranch {
            branch: "origin/topic".into(),
        });
        assert_eq!(remote.kind, SlintConfirmKind::DeleteRemoteBranch);
        assert_eq!(
            (remote.arg.as_str(), remote.option.as_str()),
            ("origin/topic", "")
        );
    }

    #[test]
    fn slint_choices_map_back() {
        for (data, view) in [
            (HunkChoiceData::Unresolved, HunkChoiceView::Unresolved),
            (HunkChoiceData::Ours, HunkChoiceView::Ours),
            (HunkChoiceData::Theirs, HunkChoiceView::Theirs),
            (
                HunkChoiceData::OursThenTheirs,
                HunkChoiceView::OursThenTheirs,
            ),
            (
                HunkChoiceData::TheirsThenOurs,
                HunkChoiceView::TheirsThenOurs,
            ),
        ] {
            assert_eq!(hunk_choice_from_slint(data), view);
            assert_eq!(hunk_choice_data(view), data);
        }
        assert_eq!(
            merge_mode_from_slint(MergeModeChoice::Squash),
            MergeMode::Squash
        );
        assert_eq!(
            merge_mode_from_slint(MergeModeChoice::NoFastForward),
            MergeMode::NoFastForward
        );
        assert_eq!(
            merge_mode_from_slint(MergeModeChoice::FastForwardOnly),
            MergeMode::FastForwardOnly
        );
        assert_eq!(
            merge_mode_from_slint(MergeModeChoice::FastForwardIfPossible),
            MergeMode::FastForwardIfPossible
        );
    }

    fn window() -> MainWindow {
        crate::toast_controller::tests::window()
    }

    #[test]
    fn dialogs_open_reset_and_close() {
        let window = window();
        window.set_create_branch_name("old".into());
        let dialog = CreateBranchViewModel {
            bases: vec![BranchBase {
                label: "main".into(),
                revision: "HEAD".into(),
            }],
            base_index: 0,
            problem: BranchNameProblem::Empty,
        };
        apply_create_branch(&window, Some(&dialog));
        assert!(window.get_create_branch_open());
        assert_eq!(window.get_create_branch_name(), "");
        assert_eq!(window.get_create_branch().bases.row_count(), 1);
        apply_branch_name_problem(&window, BranchNameProblem::Exists);
        assert_eq!(window.get_create_branch().problem, SlintNameProblem::Exists);
        for problem in [
            BranchNameProblem::None,
            BranchNameProblem::InvalidCharacter,
            BranchNameProblem::StartsWithDash,
            BranchNameProblem::InvalidSequence,
            BranchNameProblem::InvalidComponent,
        ] {
            apply_branch_name_problem(&window, problem);
        }
        apply_create_branch(&window, None);
        assert!(!window.get_create_branch_open());

        apply_stash_dialog(
            &window,
            Some(&StashDialogViewModel {
                changed_files: 3,
                untracked_files: 1,
            }),
        );
        assert!(window.get_stash_open() && window.get_stash_include_untracked());
        assert_eq!(window.get_stash_dialog().untracked_files, 1);
        apply_stash_dialog(&window, None);
        assert!(!window.get_stash_open());

        apply_integrate_dialog(
            &window,
            Some(&IntegrateDialogViewModel {
                kind: IntegrateKind::Rebase,
                current_branch: "main".into(),
                branches: vec!["abc1234 Fix".into(), "dev".into()],
                revisions: vec!["abc1234".into(), "dev".into()],
                selected: 1,
                changed_files: 0,
            }),
        );
        assert!(window.get_integrate().rebase && window.get_integrate_open());
        assert_eq!(window.get_integrate_branch(), 1);
        apply_integrate_dialog(&window, None);
        assert!(!window.get_integrate_open());

        apply_confirm(
            &window,
            Some(&ConfirmKind::PullWithChanges { changed_files: 1 }),
        );
        assert!(window.get_confirm_open());
        apply_confirm(&window, None);
        assert!(!window.get_confirm_open());
    }

    #[test]
    fn credential_answers_are_cleared() {
        let window = window();
        for kind in [
            CredentialPromptKind::Username,
            CredentialPromptKind::Passphrase,
            CredentialPromptKind::Confirm,
            CredentialPromptKind::Password,
        ] {
            apply_credential(
                &window,
                Some(&CredentialViewModel {
                    kind,
                    prompt: "Password for 'https://x': ".into(),
                }),
            );
        }
        assert_eq!(window.get_credential().kind, CredentialKindData::Password);
        window.set_credential_answer("secret".into());
        apply_credential(&window, None);
        assert_eq!(window.get_credential_answer(), "");
        assert!(!window.get_credential_open());
    }

    #[test]
    fn resolver_updates_rows_in_place_and_keeps_edited_text() {
        let window = window();
        let mut view = ConflictResolverViewModel {
            operation: Some(OperationKind::Merge),
            ours_label: "main".into(),
            theirs_label: "dev".into(),
            files: vec![ConflictFileRow {
                path: "a.txt".into(),
                kind: ConflictFileKind::Content,
                resolved: false,
                selected: true,
            }],
            file_kind: Some(ConflictFileKind::DeletedByThem),
            busy: false,
            hunks: vec![ConflictHunkView {
                ours: "a".into(),
                theirs: "b".into(),
                choice: HunkChoiceView::Unresolved,
            }],
            result: "x".into(),
            edited: false,
            markers_left: false,
            can_mark_resolved: false,
            resolved_count: 0,
            all_resolved: false,
        };
        apply_resolver(&window, Some(&view));
        assert!(window.get_resolver_open());
        let hunks = window.get_resolver_hunks();
        view.hunks[0].choice = HunkChoiceView::Ours;
        apply_resolver(&window, Some(&view));
        assert_eq!(
            window.get_resolver_hunks(),
            hunks,
            "same model, updated in place"
        );
        assert_eq!(
            window.get_resolver_hunks().row_data(0).unwrap().choice,
            HunkChoiceData::Ours
        );
        assert_eq!(resolver_hunk_count(&window), 1);
        assert_eq!(
            window.get_resolver().file_kind,
            ConflictKindData::DeletedByThem
        );
        assert_eq!(window.get_resolver_result(), "x");
        view.file_kind = None;
        apply_resolver(&window, Some(&view));
        assert!(!window.get_resolver().has_file);
        apply_resolver(&window, None);
        assert!(!window.get_resolver_open());
    }
}
