//! View models for repository operations: toolbar availability, the
//! unfinished-operation banner, and the operation dialogs.

/// An unfinished operation, as shown to the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    /// A merge.
    Merge,
    /// A rebase at `step` of `total` (0 when unknown).
    Rebase {
        /// Commit being applied, 1-based.
        step: u32,
        /// Commits to apply.
        total: u32,
    },
    /// A cherry-pick.
    CherryPick,
    /// A revert.
    Revert,
    /// Applying a stash.
    StashApply,
}

/// Which toolbar repository actions can be used now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ToolbarActionStates {
    /// Fetch (needs a remote).
    pub fetch: bool,
    /// Pull (needs an upstream).
    pub pull: bool,
    /// Push (needs a branch and a remote).
    pub push: bool,
    /// Create a branch (needs a commit).
    pub create_branch: bool,
    /// Merge (needs a commit and another branch).
    pub merge: bool,
    /// Rebase (needs a branch and another branch).
    pub rebase: bool,
    /// Stash (needs uncommitted changes).
    pub stash: bool,
    /// Pop (needs a stash).
    pub pop: bool,
}

/// The banner shown while an operation is unfinished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OperationBannerViewModel {
    /// The operation.
    pub kind: OperationKind,
    /// Files still conflicted.
    pub conflicted: u32,
}

/// Why a new branch name cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchNameProblem {
    /// The name is usable.
    None,
    /// No name yet.
    Empty,
    /// A character git does not allow.
    InvalidCharacter,
    /// Starts with `-`.
    StartsWithDash,
    /// Contains `..`, `@{`, `//`, or is `@`.
    InvalidSequence,
    /// A part starts with `.` or ends with `.lock`, or the name ends with
    /// `/` or `.`.
    InvalidComponent,
    /// A local branch with this name exists.
    Exists,
}

/// A starting point offered for a new branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchBase {
    /// Shown in the list (a branch name, or a short id and subject).
    pub label: String,
    /// Revision passed to git.
    pub revision: String,
}

/// The create-branch dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateBranchViewModel {
    /// Starting points; the first is the checked-out commit.
    pub bases: Vec<BranchBase>,
    /// Selected starting point.
    pub base_index: usize,
    /// Problem with the typed name.
    pub problem: BranchNameProblem,
}

/// Why the add-remote dialog's name and URL cannot be used (the name is
/// checked first).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteProblem {
    /// Both are usable.
    None,
    /// No name yet.
    EmptyName,
    /// The name breaks git's rules for names.
    InvalidName,
    /// A remote with this name exists.
    NameExists,
    /// No URL yet.
    EmptyUrl,
    /// The URL starts with `-` or contains a control character.
    InvalidUrl,
}

/// The add-remote dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddRemoteViewModel {
    /// Name the dialog starts with: `origin` unless it is taken.
    pub default_name: String,
    /// Problem with the starting name and (empty) URL.
    pub problem: RemoteProblem,
}

/// The stash dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StashDialogViewModel {
    /// Changed files (including untracked).
    pub changed_files: u32,
    /// Untracked files.
    pub untracked_files: u32,
}

/// Merge or rebase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IntegrateKind {
    /// Merge a branch into the checked-out one.
    Merge,
    /// Rebase the checked-out branch onto another.
    Rebase,
}

/// The merge / rebase dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrateDialogViewModel {
    /// Merge or rebase.
    pub kind: IntegrateKind,
    /// The checked-out branch (or short commit id).
    pub current_branch: String,
    /// Branches to choose from (local, then remote-tracking).
    pub branches: Vec<String>,
    /// Uncommitted changes; non-zero requires stashing them around the
    /// operation.
    pub changed_files: u32,
}

/// What a confirmation dialog asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmKind {
    /// Force push `branch` (overwrites remote commits).
    ForcePush {
        /// The branch.
        branch: String,
    },
    /// Pull although there are `changed_files` uncommitted changes (they
    /// are stashed around the pull).
    PullWithChanges {
        /// Changed files.
        changed_files: u32,
    },
    /// Abort the unfinished operation, losing its conflict resolutions.
    AbortOperation(OperationKind),
    /// Discard the unstaged changes of the file `name` (deleting it when
    /// it is untracked).
    DiscardFile {
        /// File name.
        name: String,
    },
    /// Discard every unstaged change, deleting `count` files' worth of
    /// changes including untracked files.
    DiscardAll {
        /// Files with unstaged changes.
        count: usize,
    },
    /// Discard one hunk of the file `name`.
    DiscardHunk {
        /// File name.
        name: String,
    },
    /// Amend the last commit although it is already on the upstream branch
    /// (rewrites published history).
    AmendPushed,
    /// Delete the stash with `message` without applying it.
    DropStash {
        /// Stash message.
        message: String,
    },
}

/// What the credential dialog asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialPromptKind {
    /// A user name.
    Username,
    /// A password or token (hidden).
    Password,
    /// An SSH key passphrase (hidden).
    Passphrase,
    /// A yes/no question.
    Confirm,
}

/// The credential dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CredentialViewModel {
    /// What is asked.
    pub kind: CredentialPromptKind,
    /// The prompt git or ssh wrote, shown as is.
    pub prompt: String,
}
