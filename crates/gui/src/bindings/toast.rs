//! Toast view models ⇄ Slint values.

use slint::{ModelRc, VecModel};

use crate::ui::{
    ToastActionKind as SlintToastActionKind, ToastData, ToastIcon as SlintToastIcon,
    ToastMessage as SlintToastMessage,
};
use crate::view_models::{ToastActionKind, ToastIcon, ToastMessage, ToastViewModel};

/// The Slint row for `toast`.
pub(crate) fn toast_data(toast: &ToastViewModel) -> ToastData {
    ToastData {
        id: i32::try_from(toast.id).unwrap_or(i32::MAX),
        message: match toast.message {
            ToastMessage::BranchSwitched => SlintToastMessage::BranchSwitched,
            ToastMessage::BranchSwitchedAfterStash => SlintToastMessage::BranchSwitchedAfterStash,
            ToastMessage::BranchSwitchFailed => SlintToastMessage::BranchSwitchFailed,
            ToastMessage::BranchCheckFailed => SlintToastMessage::BranchCheckFailed,
            ToastMessage::Fetching => SlintToastMessage::Fetching,
            ToastMessage::Pulling => SlintToastMessage::Pulling,
            ToastMessage::Pushing => SlintToastMessage::Pushing,
            ToastMessage::Fetched => SlintToastMessage::Fetched,
            ToastMessage::FetchFailed => SlintToastMessage::FetchFailed,
            ToastMessage::AutoFetchFailed => SlintToastMessage::AutoFetchFailed,
            ToastMessage::PullUpToDate => SlintToastMessage::PullUpToDate,
            ToastMessage::Pulled => SlintToastMessage::Pulled,
            ToastMessage::PullDiverged => SlintToastMessage::PullDiverged,
            ToastMessage::PullFailed => SlintToastMessage::PullFailed,
            ToastMessage::Pushed => SlintToastMessage::Pushed,
            ToastMessage::PushRejected => SlintToastMessage::PushRejected,
            ToastMessage::PushToRejected => SlintToastMessage::PushToRejected,
            ToastMessage::PushFailed => SlintToastMessage::PushFailed,
            ToastMessage::NoPushRemote => SlintToastMessage::NoPushRemote,
            ToastMessage::AuthenticationFailed => SlintToastMessage::AuthenticationFailed,
            ToastMessage::Cancelled => SlintToastMessage::Cancelled,
            ToastMessage::BranchCreated => SlintToastMessage::BranchCreated,
            ToastMessage::BranchCreatedAndSwitched => SlintToastMessage::BranchCreatedAndSwitched,
            ToastMessage::BranchCreateFailed => SlintToastMessage::BranchCreateFailed,
            ToastMessage::RemoteAdded => SlintToastMessage::RemoteAdded,
            ToastMessage::RemoteAddFailed => SlintToastMessage::RemoteAddFailed,
            ToastMessage::Merged => SlintToastMessage::Merged,
            ToastMessage::MergeSquashed => SlintToastMessage::MergeSquashed,
            ToastMessage::MergeFailed => SlintToastMessage::MergeFailed,
            ToastMessage::Rebased => SlintToastMessage::Rebased,
            ToastMessage::RebaseFailed => SlintToastMessage::RebaseFailed,
            ToastMessage::UpToDate => SlintToastMessage::UpToDate,
            ToastMessage::Stashed => SlintToastMessage::Stashed,
            ToastMessage::StashFailed => SlintToastMessage::StashFailed,
            ToastMessage::Committed => SlintToastMessage::Committed,
            ToastMessage::Amended => SlintToastMessage::Amended,
            ToastMessage::CommitFailed => SlintToastMessage::CommitFailed,
            ToastMessage::StageFailed => SlintToastMessage::StageFailed,
            ToastMessage::DiscardFailed => SlintToastMessage::DiscardFailed,
            ToastMessage::HunkChanged => SlintToastMessage::HunkChanged,
            ToastMessage::DraftReplaced => SlintToastMessage::DraftReplaced,
            ToastMessage::DraftNothing => SlintToastMessage::DraftNothing,
            ToastMessage::DraftNoAnswer => SlintToastMessage::DraftNoAnswer,
            ToastMessage::DraftNotInstalled => SlintToastMessage::DraftNotInstalled,
            ToastMessage::DraftTimedOut => SlintToastMessage::DraftTimedOut,
            ToastMessage::DraftFailed => SlintToastMessage::DraftFailed,
            ToastMessage::TagCreated => SlintToastMessage::TagCreated,
            ToastMessage::TagCreatedAndPushed => SlintToastMessage::TagCreatedAndPushed,
            ToastMessage::TagCreateFailed => SlintToastMessage::TagCreateFailed,
            ToastMessage::TagPushRejected => SlintToastMessage::TagPushRejected,
            ToastMessage::TagPushFailed => SlintToastMessage::TagPushFailed,
            ToastMessage::BookmarkAdded => SlintToastMessage::BookmarkAdded,
            ToastMessage::BookmarkRemoved => SlintToastMessage::BookmarkRemoved,
            ToastMessage::BookmarkFailed => SlintToastMessage::BookmarkFailed,
            ToastMessage::BookmarkNotInHistory => SlintToastMessage::BookmarkNotInHistory,
            ToastMessage::BranchReset => SlintToastMessage::BranchReset,
            ToastMessage::ResetFailed => SlintToastMessage::ResetFailed,
            ToastMessage::Reverted => SlintToastMessage::Reverted,
            ToastMessage::RevertStaged => SlintToastMessage::RevertStaged,
            ToastMessage::RevertFailed => SlintToastMessage::RevertFailed,
            ToastMessage::CherryPicked => SlintToastMessage::CherryPicked,
            ToastMessage::CherryPickFailed => SlintToastMessage::CherryPickFailed,
            ToastMessage::PatchSaved => SlintToastMessage::PatchSaved,
            ToastMessage::PatchFailed => SlintToastMessage::PatchFailed,
            ToastMessage::ArchiveSaved => SlintToastMessage::ArchiveSaved,
            ToastMessage::ArchiveFailed => SlintToastMessage::ArchiveFailed,
            ToastMessage::WorktreeCreated => SlintToastMessage::WorktreeCreated,
            ToastMessage::WorktreeFailed => SlintToastMessage::WorktreeFailed,
            ToastMessage::WorktreeRemoved => SlintToastMessage::WorktreeRemoved,
            ToastMessage::WorktreeRemoveFailed => SlintToastMessage::WorktreeRemoveFailed,
            ToastMessage::BranchDeleted => SlintToastMessage::BranchDeleted,
            ToastMessage::BranchDeleteFailed => SlintToastMessage::BranchDeleteFailed,
            ToastMessage::DeletingRemoteBranch => SlintToastMessage::DeletingRemoteBranch,
            ToastMessage::RemoteBranchDeleted => SlintToastMessage::RemoteBranchDeleted,
            ToastMessage::RemoteBranchDeleteFailed => SlintToastMessage::RemoteBranchDeleteFailed,
            ToastMessage::Cloning => SlintToastMessage::Cloning,
            ToastMessage::Cloned => SlintToastMessage::Cloned,
            ToastMessage::CloneFailed => SlintToastMessage::CloneFailed,
            ToastMessage::AppUpToDate => SlintToastMessage::AppUpToDate,
            ToastMessage::UpdateCheckFailed => SlintToastMessage::UpdateCheckFailed,
            ToastMessage::UpdateUnsupported => SlintToastMessage::UpdateUnsupported,
            ToastMessage::UpdateDownloadFailed => SlintToastMessage::UpdateDownloadFailed,
            ToastMessage::UpdateInstallFailed => SlintToastMessage::UpdateInstallFailed,
            ToastMessage::StashPopped => SlintToastMessage::StashPopped,
            ToastMessage::PopFailed => SlintToastMessage::PopFailed,
            ToastMessage::StashApplied => SlintToastMessage::StashApplied,
            ToastMessage::StashEntryPopped => SlintToastMessage::StashEntryPopped,
            ToastMessage::StashApplyFailed => SlintToastMessage::StashApplyFailed,
            ToastMessage::StashDropped => SlintToastMessage::StashDropped,
            ToastMessage::StashDropFailed => SlintToastMessage::StashDropFailed,
            ToastMessage::ConflictsFound => SlintToastMessage::ConflictsFound,
            ToastMessage::ConflictsFinished => SlintToastMessage::ConflictsFinished,
            ToastMessage::ContinueFailed => SlintToastMessage::ContinueFailed,
            ToastMessage::Aborted => SlintToastMessage::Aborted,
            ToastMessage::AbortFailed => SlintToastMessage::AbortFailed,
            ToastMessage::ResolveFailed => SlintToastMessage::ResolveFailed,
            ToastMessage::RepoSettingsEnabled => SlintToastMessage::RepoSettingsEnabled,
            ToastMessage::RepoSettingsFailed => SlintToastMessage::RepoSettingsFailed,
            ToastMessage::TagFoldersFailed => SlintToastMessage::TagFoldersFailed,
            ToastMessage::RepoIconSaved => SlintToastMessage::RepoIconSaved,
            ToastMessage::RepoIconFailed => SlintToastMessage::RepoIconFailed,
            ToastMessage::RepoIconUnreadable => SlintToastMessage::RepoIconUnreadable,
            ToastMessage::LinkOpenFailed => SlintToastMessage::LinkOpenFailed,
            ToastMessage::FolderOpenFailed => SlintToastMessage::FolderOpenFailed,
            ToastMessage::RenameFailed => SlintToastMessage::RenameFailed,
            ToastMessage::PasteFailed => SlintToastMessage::PasteFailed,
            ToastMessage::PasteIntoItself => SlintToastMessage::PasteIntoItself,
            ToastMessage::TrashFailed => SlintToastMessage::TrashFailed,
            ToastMessage::RemoteUrlCopied => SlintToastMessage::RemoteUrlCopied,
            ToastMessage::RemoteUrlFailed => SlintToastMessage::RemoteUrlFailed,
            ToastMessage::RemoteOpenFailed => SlintToastMessage::RemoteOpenFailed,
            ToastMessage::HistoryChangeFailed => SlintToastMessage::HistoryChangeFailed,
        },
        arg: toast.arg.as_str().into(),
        icon: match toast.icon {
            ToastIcon::None => SlintToastIcon::None,
            ToastIcon::Info => SlintToastIcon::Info,
            ToastIcon::Success => SlintToastIcon::Success,
            ToastIcon::Warning => SlintToastIcon::Warning,
            ToastIcon::Error => SlintToastIcon::Error,
        },
        auto_dismiss: toast.auto_dismiss,
        actions: ModelRc::new(VecModel::from(
            toast
                .actions
                .iter()
                .map(|action| toast_action_to_slint(*action))
                .collect::<Vec<_>>(),
        )),
        leaving: toast.leaving,
    }
}

/// Converts a view-model action into the Slint type.
fn toast_action_to_slint(action: ToastActionKind) -> SlintToastActionKind {
    match action {
        ToastActionKind::Retry => SlintToastActionKind::Retry,
        ToastActionKind::Dismiss => SlintToastActionKind::Dismiss,
        ToastActionKind::Cancel => SlintToastActionKind::Cancel,
        ToastActionKind::Merge => SlintToastActionKind::Merge,
        ToastActionKind::Rebase => SlintToastActionKind::Rebase,
        ToastActionKind::Pull => SlintToastActionKind::Pull,
        ToastActionKind::ForcePush => SlintToastActionKind::ForcePush,
        ToastActionKind::AskAgent => SlintToastActionKind::AskAgent,
        ToastActionKind::Undo => SlintToastActionKind::Undo,
    }
}

/// Converts an action picked in the UI into the view-model type.
pub(crate) fn toast_action_from_slint(action: SlintToastActionKind) -> ToastActionKind {
    match action {
        SlintToastActionKind::Retry => ToastActionKind::Retry,
        SlintToastActionKind::Dismiss => ToastActionKind::Dismiss,
        SlintToastActionKind::Cancel => ToastActionKind::Cancel,
        SlintToastActionKind::Merge => ToastActionKind::Merge,
        SlintToastActionKind::Rebase => ToastActionKind::Rebase,
        SlintToastActionKind::Pull => ToastActionKind::Pull,
        SlintToastActionKind::ForcePush => ToastActionKind::ForcePush,
        SlintToastActionKind::AskAgent => ToastActionKind::AskAgent,
        SlintToastActionKind::Undo => ToastActionKind::Undo,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    #[test]
    fn toast_maps_to_slint_data() {
        let toast = ToastViewModel {
            id: 7,
            ..ToastViewModel::new(ToastMessage::BranchSwitchFailed, "dev", ToastIcon::Error)
                .with_actions(vec![ToastActionKind::Retry, ToastActionKind::Dismiss])
        };
        let data = toast_data(&toast);
        assert_eq!(data.id, 7);
        assert_eq!(data.message, SlintToastMessage::BranchSwitchFailed);
        assert_eq!(data.arg, "dev");
        assert_eq!(data.icon, SlintToastIcon::Error);
        assert!(!data.auto_dismiss);
        assert!(!data.leaving);
        assert_eq!(
            data.actions.iter().collect::<Vec<_>>(),
            vec![SlintToastActionKind::Retry, SlintToastActionKind::Dismiss]
        );
    }

    #[test]
    fn every_message_and_icon_maps() {
        let messages = [
            (
                ToastMessage::BranchSwitched,
                SlintToastMessage::BranchSwitched,
            ),
            (
                ToastMessage::BranchSwitchedAfterStash,
                SlintToastMessage::BranchSwitchedAfterStash,
            ),
            (
                ToastMessage::BranchCheckFailed,
                SlintToastMessage::BranchCheckFailed,
            ),
            (ToastMessage::Fetching, SlintToastMessage::Fetching),
            (ToastMessage::Pulling, SlintToastMessage::Pulling),
            (ToastMessage::Pushing, SlintToastMessage::Pushing),
            (ToastMessage::Fetched, SlintToastMessage::Fetched),
            (ToastMessage::FetchFailed, SlintToastMessage::FetchFailed),
            (
                ToastMessage::AutoFetchFailed,
                SlintToastMessage::AutoFetchFailed,
            ),
            (ToastMessage::PullUpToDate, SlintToastMessage::PullUpToDate),
            (ToastMessage::Pulled, SlintToastMessage::Pulled),
            (ToastMessage::PullDiverged, SlintToastMessage::PullDiverged),
            (ToastMessage::PullFailed, SlintToastMessage::PullFailed),
            (ToastMessage::Pushed, SlintToastMessage::Pushed),
            (ToastMessage::PushRejected, SlintToastMessage::PushRejected),
            (
                ToastMessage::PushToRejected,
                SlintToastMessage::PushToRejected,
            ),
            (ToastMessage::PushFailed, SlintToastMessage::PushFailed),
            (ToastMessage::NoPushRemote, SlintToastMessage::NoPushRemote),
            (
                ToastMessage::AuthenticationFailed,
                SlintToastMessage::AuthenticationFailed,
            ),
            (ToastMessage::Cancelled, SlintToastMessage::Cancelled),
            (
                ToastMessage::BranchCreated,
                SlintToastMessage::BranchCreated,
            ),
            (
                ToastMessage::BranchCreatedAndSwitched,
                SlintToastMessage::BranchCreatedAndSwitched,
            ),
            (
                ToastMessage::BranchCreateFailed,
                SlintToastMessage::BranchCreateFailed,
            ),
            (ToastMessage::RemoteAdded, SlintToastMessage::RemoteAdded),
            (
                ToastMessage::RemoteAddFailed,
                SlintToastMessage::RemoteAddFailed,
            ),
            (ToastMessage::Merged, SlintToastMessage::Merged),
            (
                ToastMessage::MergeSquashed,
                SlintToastMessage::MergeSquashed,
            ),
            (ToastMessage::MergeFailed, SlintToastMessage::MergeFailed),
            (ToastMessage::Rebased, SlintToastMessage::Rebased),
            (ToastMessage::RebaseFailed, SlintToastMessage::RebaseFailed),
            (ToastMessage::UpToDate, SlintToastMessage::UpToDate),
            (ToastMessage::Stashed, SlintToastMessage::Stashed),
            (ToastMessage::StashFailed, SlintToastMessage::StashFailed),
            (ToastMessage::Committed, SlintToastMessage::Committed),
            (ToastMessage::Amended, SlintToastMessage::Amended),
            (ToastMessage::CommitFailed, SlintToastMessage::CommitFailed),
            (ToastMessage::StageFailed, SlintToastMessage::StageFailed),
            (
                ToastMessage::DiscardFailed,
                SlintToastMessage::DiscardFailed,
            ),
            (ToastMessage::HunkChanged, SlintToastMessage::HunkChanged),
            (
                ToastMessage::DraftReplaced,
                SlintToastMessage::DraftReplaced,
            ),
            (ToastMessage::DraftNothing, SlintToastMessage::DraftNothing),
            (
                ToastMessage::DraftNoAnswer,
                SlintToastMessage::DraftNoAnswer,
            ),
            (
                ToastMessage::DraftNotInstalled,
                SlintToastMessage::DraftNotInstalled,
            ),
            (
                ToastMessage::DraftTimedOut,
                SlintToastMessage::DraftTimedOut,
            ),
            (ToastMessage::DraftFailed, SlintToastMessage::DraftFailed),
            (ToastMessage::TagCreated, SlintToastMessage::TagCreated),
            (
                ToastMessage::TagCreatedAndPushed,
                SlintToastMessage::TagCreatedAndPushed,
            ),
            (
                ToastMessage::TagCreateFailed,
                SlintToastMessage::TagCreateFailed,
            ),
            (
                ToastMessage::TagPushRejected,
                SlintToastMessage::TagPushRejected,
            ),
            (
                ToastMessage::TagPushFailed,
                SlintToastMessage::TagPushFailed,
            ),
            (
                ToastMessage::BookmarkAdded,
                SlintToastMessage::BookmarkAdded,
            ),
            (
                ToastMessage::BookmarkRemoved,
                SlintToastMessage::BookmarkRemoved,
            ),
            (
                ToastMessage::BookmarkFailed,
                SlintToastMessage::BookmarkFailed,
            ),
            (
                ToastMessage::BookmarkNotInHistory,
                SlintToastMessage::BookmarkNotInHistory,
            ),
            (ToastMessage::BranchReset, SlintToastMessage::BranchReset),
            (ToastMessage::ResetFailed, SlintToastMessage::ResetFailed),
            (ToastMessage::Reverted, SlintToastMessage::Reverted),
            (ToastMessage::RevertStaged, SlintToastMessage::RevertStaged),
            (ToastMessage::RevertFailed, SlintToastMessage::RevertFailed),
            (ToastMessage::CherryPicked, SlintToastMessage::CherryPicked),
            (
                ToastMessage::CherryPickFailed,
                SlintToastMessage::CherryPickFailed,
            ),
            (ToastMessage::PatchSaved, SlintToastMessage::PatchSaved),
            (ToastMessage::PatchFailed, SlintToastMessage::PatchFailed),
            (ToastMessage::ArchiveSaved, SlintToastMessage::ArchiveSaved),
            (
                ToastMessage::ArchiveFailed,
                SlintToastMessage::ArchiveFailed,
            ),
            (
                ToastMessage::WorktreeCreated,
                SlintToastMessage::WorktreeCreated,
            ),
            (
                ToastMessage::WorktreeFailed,
                SlintToastMessage::WorktreeFailed,
            ),
            (
                ToastMessage::WorktreeRemoved,
                SlintToastMessage::WorktreeRemoved,
            ),
            (
                ToastMessage::WorktreeRemoveFailed,
                SlintToastMessage::WorktreeRemoveFailed,
            ),
            (
                ToastMessage::BranchDeleted,
                SlintToastMessage::BranchDeleted,
            ),
            (
                ToastMessage::BranchDeleteFailed,
                SlintToastMessage::BranchDeleteFailed,
            ),
            (
                ToastMessage::DeletingRemoteBranch,
                SlintToastMessage::DeletingRemoteBranch,
            ),
            (
                ToastMessage::RemoteBranchDeleted,
                SlintToastMessage::RemoteBranchDeleted,
            ),
            (
                ToastMessage::RemoteBranchDeleteFailed,
                SlintToastMessage::RemoteBranchDeleteFailed,
            ),
            (ToastMessage::Cloning, SlintToastMessage::Cloning),
            (ToastMessage::Cloned, SlintToastMessage::Cloned),
            (ToastMessage::CloneFailed, SlintToastMessage::CloneFailed),
            (ToastMessage::AppUpToDate, SlintToastMessage::AppUpToDate),
            (
                ToastMessage::UpdateCheckFailed,
                SlintToastMessage::UpdateCheckFailed,
            ),
            (
                ToastMessage::UpdateUnsupported,
                SlintToastMessage::UpdateUnsupported,
            ),
            (
                ToastMessage::UpdateDownloadFailed,
                SlintToastMessage::UpdateDownloadFailed,
            ),
            (
                ToastMessage::UpdateInstallFailed,
                SlintToastMessage::UpdateInstallFailed,
            ),
            (ToastMessage::StashPopped, SlintToastMessage::StashPopped),
            (ToastMessage::PopFailed, SlintToastMessage::PopFailed),
            (ToastMessage::StashApplied, SlintToastMessage::StashApplied),
            (
                ToastMessage::StashEntryPopped,
                SlintToastMessage::StashEntryPopped,
            ),
            (
                ToastMessage::StashApplyFailed,
                SlintToastMessage::StashApplyFailed,
            ),
            (ToastMessage::StashDropped, SlintToastMessage::StashDropped),
            (
                ToastMessage::StashDropFailed,
                SlintToastMessage::StashDropFailed,
            ),
            (
                ToastMessage::ConflictsFound,
                SlintToastMessage::ConflictsFound,
            ),
            (
                ToastMessage::ConflictsFinished,
                SlintToastMessage::ConflictsFinished,
            ),
            (
                ToastMessage::ContinueFailed,
                SlintToastMessage::ContinueFailed,
            ),
            (ToastMessage::Aborted, SlintToastMessage::Aborted),
            (ToastMessage::AbortFailed, SlintToastMessage::AbortFailed),
            (
                ToastMessage::ResolveFailed,
                SlintToastMessage::ResolveFailed,
            ),
            (
                ToastMessage::RepoSettingsEnabled,
                SlintToastMessage::RepoSettingsEnabled,
            ),
            (
                ToastMessage::RepoSettingsFailed,
                SlintToastMessage::RepoSettingsFailed,
            ),
            (
                ToastMessage::TagFoldersFailed,
                SlintToastMessage::TagFoldersFailed,
            ),
            (
                ToastMessage::RepoIconSaved,
                SlintToastMessage::RepoIconSaved,
            ),
            (
                ToastMessage::RepoIconFailed,
                SlintToastMessage::RepoIconFailed,
            ),
            (
                ToastMessage::RepoIconUnreadable,
                SlintToastMessage::RepoIconUnreadable,
            ),
            (
                ToastMessage::HistoryChangeFailed,
                SlintToastMessage::HistoryChangeFailed,
            ),
            (
                ToastMessage::LinkOpenFailed,
                SlintToastMessage::LinkOpenFailed,
            ),
            (
                ToastMessage::FolderOpenFailed,
                SlintToastMessage::FolderOpenFailed,
            ),
            (ToastMessage::RenameFailed, SlintToastMessage::RenameFailed),
            (ToastMessage::PasteFailed, SlintToastMessage::PasteFailed),
            (
                ToastMessage::PasteIntoItself,
                SlintToastMessage::PasteIntoItself,
            ),
            (ToastMessage::TrashFailed, SlintToastMessage::TrashFailed),
            (
                ToastMessage::RemoteUrlCopied,
                SlintToastMessage::RemoteUrlCopied,
            ),
            (
                ToastMessage::RemoteUrlFailed,
                SlintToastMessage::RemoteUrlFailed,
            ),
            (
                ToastMessage::RemoteOpenFailed,
                SlintToastMessage::RemoteOpenFailed,
            ),
        ];
        for (message, expected) in messages {
            let data = toast_data(&ToastViewModel::new(message, "", ToastIcon::None));
            assert_eq!(data.message, expected);
        }
        let icons = [
            (ToastIcon::None, SlintToastIcon::None),
            (ToastIcon::Info, SlintToastIcon::Info),
            (ToastIcon::Success, SlintToastIcon::Success),
            (ToastIcon::Warning, SlintToastIcon::Warning),
        ];
        for (icon, expected) in icons {
            let data = toast_data(
                &ToastViewModel::new(ToastMessage::BranchSwitched, "", icon).dismissable(),
            );
            assert_eq!(data.icon, expected);
            assert!(data.auto_dismiss);
        }
    }

    #[test]
    fn every_action_maps_both_ways() {
        for action in [
            ToastActionKind::Retry,
            ToastActionKind::Dismiss,
            ToastActionKind::Cancel,
            ToastActionKind::Merge,
            ToastActionKind::Rebase,
            ToastActionKind::Pull,
            ToastActionKind::ForcePush,
            ToastActionKind::AskAgent,
            ToastActionKind::Undo,
        ] {
            assert_eq!(
                toast_action_from_slint(toast_action_to_slint(action)),
                action
            );
        }
    }

    #[test]
    fn slint_actions_map_back() {
        assert_eq!(
            toast_action_from_slint(SlintToastActionKind::Retry),
            ToastActionKind::Retry
        );
        assert_eq!(
            toast_action_from_slint(SlintToastActionKind::Dismiss),
            ToastActionKind::Dismiss
        );
    }
}
