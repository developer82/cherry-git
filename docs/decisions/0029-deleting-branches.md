# ADR 0029: Deleting branches

- Status: Accepted
- Date: 2026-12-01

## Context

The sidebar's local-branch context menu offered Checkout and Merge but no
way to delete a branch. Other git clients agree on the basics: the item is
disabled for the checked-out branch, a dialog confirms, git's safe delete
(`git branch -d`) runs first, and a branch with unmerged commits needs a
second, explicit confirmation before it is force deleted. Several clients
(Fork, Tower, GitHub Desktop) also offer deleting the tracked remote branch
from the same dialog; we do too.

Constraints: no git on the UI thread; remote deletion is a network command
that may need credentials and must be cancellable; the confirmation dialog
(ADR 0011) had no way to return a choice.

## Decision

- **Ports.** `RepositoryOperations::delete_branch(root, name, force)`
  returns `BranchDeletion::{Deleted, NotFullyMerged}`; the unmerged refusal
  is an expected outcome, not a `GitError` variant, like
  `IntegrationResult::Conflicts`. `RemoteSync::delete_remote_branch` deletes
  a branch on a remote.
- **Application.** `DeleteBranch` and `DeleteRemoteBranch` commands, and a
  `PrepareBranchDeletion` query that finds the tracked remote branch
  (`RemoteBranchRef`) from `branch.<name>.remote` / `.merge`, reusing
  `RemoteSync::push_config`. A remote of `.` (a local upstream) or a non
  `refs/heads/` merge ref offers nothing.
- **Infrastructure.** `git branch -d|-D -- <name>` with English messages;
  "not fully merged" in its error output means `NotFullyMerged`.
  `git push --porcelain <remote> --delete refs/heads/<branch>` with the
  askpass helper and cancellation, classified like other pushes. Names
  starting with `-` are rejected.
- **GUI.** The query runs on the worker only for branches whose upstream is
  tracked (not gone). The shared `ConfirmDialog` gained an optional
  checkbox (`ConfirmData.option`, unchecked whenever the dialog opens) and
  `Confirmations::ask_with_option`, whose action receives the choice. The
  local branch is deleted first; `NotFullyMerged` asks again
  (`ConfirmKind::ForceDeleteBranch`) through the new `Next::Then` outcome,
  which shows no toast. The remote branch is deleted only after the local
  one, with a progress toast (Cancel) and Retry on failure.
- **Remote branches.** Remote-tracking rows under Remotes get their own
  **Delete…** item (`ConfirmKind::DeleteRemoteBranch`), reusing the same
  remote deletion. `RemoteBranchRef::from_tracking_name` splits
  `origin/x` into remote and branch with the snapshot's remote names,
  longest match first, because remote names may contain `/`.

## Alternatives considered

- **Store the upstream's remote and branch in the repository snapshot.**
  The dialog could open without a git call, but every `LocalBranch` user and
  fixture would change for one menu item.
- **A `GitError::NotFullyMerged` variant.** Every error match would gain a
  case that only one command can produce.
- **Force delete by default, or a "force" checkbox.** Easier to lose work;
  asking only when git refuses keeps the common case one click.
- **Delete the remote branch first.** A failure there would leave the user
  unsure what happened locally; local first matches the order of intent.

## Consequences

- Deleting a remote branch that is already gone succeeds (git treats it as
  done), so Retry after a lost connection is safe.
- The confirm dialog's checkbox can serve future confirmations with one
  extra choice.
- A branch checked out in another worktree is refused by git and reported
  as a failure; the menu does not detect it in advance.
