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
    /// Another remote branch is a folder of this name, or inside it (Push
    /// to… only): git cannot have both `a` and `a/b`.
    Clashes,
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

/// The Push to… dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushToViewModel {
    /// The local branch to push.
    pub branch: String,
    /// Remotes to choose from.
    pub remotes: Vec<String>,
    /// The chosen remote.
    pub remote_index: usize,
    /// Name of the remote branch.
    pub name: String,
    /// Existing branches listed (those matching a typed name).
    pub rows: Vec<String>,
    /// How many branches the remote has (sizes the list, so it keeps its
    /// height while typing filters it).
    pub branch_count: usize,
    /// Problem with the name.
    pub problem: BranchNameProblem,
    /// The branch the name clashes with ([`BranchNameProblem::Clashes`]).
    pub clash: String,
    /// The remote branch's full name, e.g. `origin/main`.
    pub target: String,
    /// The remote branch does not exist yet.
    pub creates: bool,
    /// Tracking can be chosen (the destination is not tracked already).
    pub can_track: bool,
    /// Whether the destination becomes the upstream.
    pub track: bool,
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
    /// Labels of the revisions to choose from: a commit picked in the
    /// history first (when there is one), then the branches (local, then
    /// remote-tracking).
    pub branches: Vec<String>,
    /// What git is given for each of `branches` (a commit id or a branch
    /// name).
    pub revisions: Vec<String>,
    /// Entry selected when the dialog opens.
    pub selected: usize,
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
    /// Move the file or folder `name` to the system Trash.
    TrashEntry {
        /// File or folder name.
        name: String,
        /// Whether it is a folder (with everything inside).
        folder: bool,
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
    /// Delete the linked worktree `path` (its folder).
    RemoveWorktree {
        /// Worktree location, as shown.
        path: String,
    },
    /// Delete local branch `branch`; when it tracks `remote` (e.g.
    /// `origin/x`), a checkbox offers deleting that too.
    DeleteBranch {
        /// Local branch name.
        branch: String,
        /// The tracked remote branch, as shown.
        remote: Option<String>,
    },
    /// Delete branch `branch` (e.g. `origin/x`) on its remote.
    DeleteRemoteBranch {
        /// Remote-tracking name, as shown.
        branch: String,
    },
    /// Delete local branch `branch` although it has unmerged commits.
    ForceDeleteBranch {
        /// Local branch name.
        branch: String,
    },
    /// Remove the `count` unpinned repositories from the recent list.
    ClearRecentHistory {
        /// Unpinned repositories.
        count: usize,
    },
}

/// An action chosen in a commit row's context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitAction {
    /// Create a branch at the commit.
    Branch,
    /// Tag the commit.
    Tag,
    /// Bookmark the commit.
    Bookmark,
    /// Merge the commit into the checked-out branch.
    Merge,
    /// Rebase the checked-out branch onto the commit.
    Rebase,
    /// Apply the commit on top of the checked-out branch.
    CherryPick,
    /// Continue the unfinished cherry-pick.
    ContinueCherryPick,
    /// Abort the unfinished cherry-pick.
    AbortCherryPick,
    /// Move the checked-out branch to the commit.
    Reset,
    /// Undo the commit with a new one.
    Revert,
    /// Save the commit as a patch file.
    Patch,
    /// Save the commit's files as an archive.
    Archive,
    /// Copy the commit's full id.
    CopyFullSha,
    /// Copy the web address of the commit on the remote's site.
    CopyLink,
    /// Add a linked worktree with the commit checked out.
    CreateWorktree,
    /// Show the working directory compared with the commit.
    CompareWithWorkingTree,
}

/// What the commit dialog asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitDialogKind {
    /// A tag name, an optional message, and whether to push it.
    Tag,
    /// A bookmark name.
    Bookmark,
    /// How to reset the checked-out branch.
    Reset,
    /// Whether to commit the revert or only stage it.
    Revert,
}

/// Why a typed tag or bookmark name cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitNameProblem {
    /// The name is usable.
    None,
    /// No name yet.
    Empty,
    /// A character that is not allowed.
    InvalidCharacter,
    /// Starts with `-` (tags).
    StartsWithDash,
    /// Contains `..`, `@{`, `//`, or is `@` (tags).
    InvalidSequence,
    /// A part starts with `.` or ends with `.lock`, or the name ends with
    /// `/` or `.` (tags).
    InvalidComponent,
    /// A tag with this name exists.
    Exists,
    /// Longer than allowed (bookmarks).
    TooLong,
}

/// The commit dialog (tag, bookmark, reset, or revert).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitDialogViewModel {
    /// What it asks.
    pub kind: CommitDialogKind,
    /// Short id and subject of the commit.
    pub commit_label: String,
    /// The checked-out branch (or short commit id when detached).
    pub branch: String,
    /// Uncommitted changes.
    pub changed_files: u32,
    /// Whether the repository has a remote to push a tag to.
    pub can_push: bool,
    /// Name the dialog starts with.
    pub name: String,
    /// Problem with that name.
    pub problem: CommitNameProblem,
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
