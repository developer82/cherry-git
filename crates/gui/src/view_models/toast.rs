//! View model for toast notifications.
//!
//! A toast's texts are not stored as strings: [`ToastMessage`] and
//! [`ToastActionKind`] name them, and the Slint side picks the translated
//! text (with `arg` filled in), so every message stays translatable.

/// Which text a toast shows (header and body).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastMessage {
    /// Switched to branch `arg`.
    BranchSwitched,
    /// Stashed the changes and switched to branch `arg`.
    BranchSwitchedAfterStash,
    /// git could not switch to branch `arg`.
    BranchSwitchFailed,
    /// The uncommitted changes could not be checked before switching to `arg`.
    BranchCheckFailed,
    /// A network fetch is running (offers Cancel).
    Fetching,
    /// A pull into branch `arg` is running (offers Cancel).
    Pulling,
    /// A push of branch `arg` is running (offers Cancel).
    Pushing,
    /// Fetched from every remote.
    Fetched,
    /// git could not fetch.
    FetchFailed,
    /// An automatic (background) fetch failed; shown once per failure
    /// streak.
    AutoFetchFailed,
    /// Branch `arg` was already up to date.
    PullUpToDate,
    /// Pulled new commits into branch `arg`.
    Pulled,
    /// Branch `arg` and its upstream diverged (offers Merge and Rebase).
    PullDiverged,
    /// git could not pull into branch `arg`.
    PullFailed,
    /// Pushed branch `arg`.
    Pushed,
    /// The remote rejected the push of `arg` (offers Pull and Force push).
    PushRejected,
    /// Remote branch `arg`, chosen in Push to…, has commits the pushed
    /// branch lacks (offers Force push).
    PushToRejected,
    /// git could not push branch `arg`.
    PushFailed,
    /// No remote to push branch `arg` to.
    NoPushRemote,
    /// The remote refused the credentials.
    AuthenticationFailed,
    /// The operation was cancelled.
    Cancelled,
    /// Created branch `arg`.
    BranchCreated,
    /// Created branch `arg` and switched to it.
    BranchCreatedAndSwitched,
    /// git could not create branch `arg`.
    BranchCreateFailed,
    /// Added remote `arg`.
    RemoteAdded,
    /// git could not add remote `arg`.
    RemoteAddFailed,
    /// Merged `arg`.
    Merged,
    /// Staged the squashed changes of `arg`.
    MergeSquashed,
    /// git could not merge `arg`.
    MergeFailed,
    /// Rebased onto `arg`.
    Rebased,
    /// git could not rebase onto `arg`.
    RebaseFailed,
    /// Already up to date with `arg`.
    UpToDate,
    /// Stashed the changes.
    Stashed,
    /// git could not stash the changes.
    StashFailed,
    /// Applied and dropped the latest stash.
    StashPopped,
    /// git could not apply the latest stash.
    PopFailed,
    /// Applied the stash with message `arg` and kept it.
    StashApplied,
    /// Applied and dropped the stash with message `arg`.
    StashEntryPopped,
    /// git could not apply the stash with message `arg`.
    StashApplyFailed,
    /// Deleted the stash with message `arg`.
    StashDropped,
    /// git could not delete the stash with message `arg`.
    StashDropFailed,
    /// An operation stopped with conflicts.
    ConflictsFound,
    /// The operation finished after its conflicts were resolved.
    ConflictsFinished,
    /// git could not continue the operation.
    ContinueFailed,
    /// The unfinished operation was aborted.
    Aborted,
    /// git could not abort the operation.
    AbortFailed,
    /// The resolution of file `arg` could not be saved.
    ResolveFailed,
    /// Repository settings were turned on (files created and staged).
    RepoSettingsEnabled,
    /// Repository settings could not be read or changed.
    RepoSettingsFailed,
    /// A tag folder change could not be saved.
    TagFoldersFailed,
    /// The repository icon was saved (and staged).
    RepoIconSaved,
    /// The repository icon could not be saved or removed.
    RepoIconFailed,
    /// The picked file is not a usable image.
    RepoIconUnreadable,
    /// The browser could not be started for link `arg`.
    LinkOpenFailed,
    /// The recent repositories list could not be changed.
    HistoryChangeFailed,
    /// The file manager could not be started for folder `arg`.
    FolderOpenFailed,
    /// The file tree entry `arg` could not be renamed.
    RenameFailed,
    /// The file tree entry `arg` could not be pasted (copied or moved).
    PasteFailed,
    /// Folder `arg` cannot be moved or copied into itself.
    PasteIntoItself,
    /// The file tree entry `arg` could not be moved to the Trash.
    TrashFailed,
    /// The web address of the file tree entry `arg` was copied.
    RemoteUrlCopied,
    /// No web address could be made for the file tree entry `arg` (the
    /// remote's host is unknown, or git failed).
    RemoteUrlFailed,
    /// No web address could be made to open the file tree entry `arg` on
    /// its remote.
    RemoteOpenFailed,
    /// Committed as `arg` (abbreviated id).
    Committed,
    /// Amended the last commit, now `arg`.
    Amended,
    /// git (or a hook) refused the commit; `arg` holds what it printed.
    CommitFailed,
    /// Files could not be staged or unstaged; `arg` holds git's message.
    StageFailed,
    /// Changes could not be discarded; `arg` holds git's message.
    DiscardFailed,
    /// A hunk was out of date: the file changed and its diff was reloaded.
    HunkChanged,
    /// The AI agent's commit message replaced the one being written
    /// (offers Undo).
    DraftReplaced,
    /// There are no changes for the AI agent to describe.
    DraftNothing,
    /// The AI agent's reply held no commit message.
    DraftNoAnswer,
    /// The AI agent is not installed (any more).
    DraftNotInstalled,
    /// The AI agent did not write a message in time.
    DraftTimedOut,
    /// The AI agent could not write a message; `arg` holds its error.
    DraftFailed,
    /// Created tag `arg`.
    TagCreated,
    /// Created tag `arg` and pushed it.
    TagCreatedAndPushed,
    /// git could not create tag `arg`.
    TagCreateFailed,
    /// Tag `arg` was created, but the remote has a different tag of that name.
    TagPushRejected,
    /// Tag `arg` was created, but git could not push it.
    TagPushFailed,
    /// Bookmarked a commit as `arg`.
    BookmarkAdded,
    /// Removed bookmark `arg`.
    BookmarkRemoved,
    /// The bookmarks could not be read or saved.
    BookmarkFailed,
    /// The commit of bookmark `arg` is not in the loaded history.
    BookmarkNotInHistory,
    /// Reset the checked-out branch to commit `arg`.
    BranchReset,
    /// git could not reset to commit `arg`.
    ResetFailed,
    /// Committed the reversal of commit `arg`.
    Reverted,
    /// Staged the reversal of commit `arg`.
    RevertStaged,
    /// git could not reverse commit `arg`.
    RevertFailed,
    /// Applied commit `arg` on the checked-out branch.
    CherryPicked,
    /// git could not cherry-pick commit `arg`.
    CherryPickFailed,
    /// Saved a patch as file `arg`.
    PatchSaved,
    /// git could not save the patch `arg`.
    PatchFailed,
    /// Saved an archive as file `arg`.
    ArchiveSaved,
    /// git could not save the archive `arg`.
    ArchiveFailed,
    /// Added the worktree in folder `arg`.
    WorktreeCreated,
    /// git could not add the worktree `arg`.
    WorktreeFailed,
    /// Deleted the worktree in folder `arg`.
    WorktreeRemoved,
    /// git could not delete the worktree `arg` (changes, or locked).
    WorktreeRemoveFailed,
    /// Deleted the local branch `arg`.
    BranchDeleted,
    /// git could not delete the local branch `arg`.
    BranchDeleteFailed,
    /// The remote branch `arg` (e.g. `origin/x`) is being deleted (offers
    /// Cancel).
    DeletingRemoteBranch,
    /// Deleted the remote branch `arg`.
    RemoteBranchDeleted,
    /// git could not delete the remote branch `arg` (offers Retry).
    RemoteBranchDeleteFailed,
    /// A clone into folder `arg` is running (offers Cancel).
    Cloning,
    /// Cloned the repository into folder `arg` (and opened it).
    Cloned,
    /// git could not clone; `arg` holds its error, or is empty.
    CloneFailed,
    /// A check the user asked for found no update; `arg` is the running
    /// version.
    AppUpToDate,
    /// The update server could not be reached.
    UpdateCheckFailed,
    /// This copy of the application cannot update itself.
    UpdateUnsupported,
    /// The update could not be downloaded or verified.
    UpdateDownloadFailed,
    /// The update could not be installed; `arg` is the folder that cannot
    /// be written, or empty.
    UpdateInstallFailed,
}

/// Icon shown at the reading start of a toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastIcon {
    /// No icon.
    None,
    /// Neutral information.
    Info,
    /// Something finished successfully.
    Success,
    /// Something needs attention.
    Warning,
    /// Something failed.
    Error,
}

/// A button on a toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastActionKind {
    /// Try the failed operation again.
    Retry,
    /// Close the toast without doing anything.
    Dismiss,
    /// Stop the running operation.
    Cancel,
    /// Merge (e.g. after a pull found diverged branches).
    Merge,
    /// Rebase (e.g. after a pull found diverged branches).
    Rebase,
    /// Pull (e.g. after a rejected push).
    Pull,
    /// Force push, after confirmation.
    ForcePush,
    /// Ask the AI agent about the failure.
    AskAgent,
    /// Put back what was there before.
    Undo,
}

/// One toast notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToastViewModel {
    /// Identifies the toast while it is shown (assigned when shown).
    pub id: u64,
    /// Which text to show.
    pub message: ToastMessage,
    /// Value inserted into the text, e.g. a branch name; may be empty.
    pub arg: String,
    /// Icon at the reading start.
    pub icon: ToastIcon,
    /// Whether the toast closes on its own after a while. Never set when
    /// the toast has actions.
    pub auto_dismiss: bool,
    /// Buttons; the user must pick one to close the toast.
    pub actions: Vec<ToastActionKind>,
    /// Whether the toast is playing its exit animation.
    pub leaving: bool,
}

impl ToastViewModel {
    /// A toast showing `message` with `arg`. `dismissable` toasts close on
    /// their own; others stay until the user closes them.
    #[must_use]
    pub fn new(message: ToastMessage, arg: impl Into<String>, icon: ToastIcon) -> Self {
        Self {
            id: 0,
            message,
            arg: arg.into(),
            icon,
            auto_dismiss: false,
            actions: Vec::new(),
            leaving: false,
        }
    }

    /// Makes the toast close on its own (ignored when it has actions).
    #[must_use]
    pub fn dismissable(mut self) -> Self {
        self.auto_dismiss = self.actions.is_empty();
        self
    }

    /// Adds buttons. A toast with actions never closes on its own.
    #[must_use]
    pub fn with_actions(mut self, actions: Vec<ToastActionKind>) -> Self {
        if !actions.is_empty() {
            self.auto_dismiss = false;
        }
        self.actions = actions;
        self
    }

    /// Whether the toast shows a close button (only toasts without actions;
    /// with actions, the user closes it by picking one).
    #[must_use]
    pub fn has_close_button(&self) -> bool {
        self.actions.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toasts_stay_until_closed_by_default() {
        let toast = ToastViewModel::new(ToastMessage::BranchSwitched, "dev", ToastIcon::Success);
        assert!(!toast.auto_dismiss);
        assert!(toast.has_close_button());
        assert_eq!(toast.arg, "dev");
    }

    #[test]
    fn dismissable_toasts_close_on_their_own() {
        let toast =
            ToastViewModel::new(ToastMessage::BranchSwitched, "", ToastIcon::None).dismissable();
        assert!(toast.auto_dismiss);
    }

    #[test]
    fn toasts_with_actions_never_close_on_their_own() {
        let actions = vec![ToastActionKind::Retry, ToastActionKind::Dismiss];
        let before = ToastViewModel::new(ToastMessage::BranchSwitchFailed, "", ToastIcon::Error)
            .dismissable()
            .with_actions(actions.clone());
        let after = ToastViewModel::new(ToastMessage::BranchSwitchFailed, "", ToastIcon::Error)
            .with_actions(actions)
            .dismissable();
        for toast in [before, after] {
            assert!(!toast.auto_dismiss);
            assert!(!toast.has_close_button());
        }
    }
}
