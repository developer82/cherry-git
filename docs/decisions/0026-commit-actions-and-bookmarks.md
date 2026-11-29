# ADR 0026: Commit row actions and bookmarks

- Status: Accepted
- Date: 2026-11-29

## Context

The history's commit-row context menu offered only Copy, Checkout, and the
AI items. Users asked for the usual commit actions: Merge, Rebase, Tag,
Bookmark, Archive, Branch, Reset, Reverse (revert), Create Patch, Cherry
Pick with Continue / Abort, and Copy full SHA-1, grouped with dividers.
Git has no "bookmark" concept, so its meaning had to be chosen; Reset,
Tag, and Archive needed a choice of options.

## Decision

- **Git through the CLI, like every other operation.** `RepositoryOperations`
  gains `create_tag`, `reset`, `revert`, `cherry_pick`, `archive`, and
  `create_patch`; `RemoteSync` gains `push_tag`. `GitCli` runs `git tag`,
  `reset -q --soft|--mixed|--hard`, `revert --no-edit [-m 1] [--no-commit]`,
  `cherry-pick [-m 1]` (merge commits use their first parent), `archive
  --format=zip|tar.gz --output=<path>` (the path passed as an OS string),
  and `format-patch -1 --stdout` written atomically. Commit ids starting
  with `-` are refused. Conflicts from cherry-pick and revert reuse the
  existing unfinished-operation banner and resolver.
- **Bookmarks are app data, per repository.** `Bookmarks` (domain) holds
  named commit ids, one per commit. The `BookmarkStore` port is implemented
  by `TomlBookmarkStore`: a versioned `bookmarks.toml` in the per-user data
  directory keyed by repository root, written atomically, malformed files
  treated as empty; an in-memory store is used when the OS has no data
  directory. A sidebar **Bookmarks** section lists them.
- **One dialog bridge for the commit dialogs.** Tag and Bookmark share a
  name dialog; Reset and Reverse share a confirmation dialog. Both are
  driven by the `CommitDialogBridge` global instead of more `MainWindow`
  properties. Branch, Merge, and Rebase reuse the toolbar's dialogs with
  the commit preselected.
- **Menu intent through `HistoryBridge.commit-action(action, index)`**, one
  enum-plus-index callback, like `StashBridge.action`, rather than thirteen
  callbacks threaded through the screens. `HistoryBridge` also tells the
  menu the checked-out branch and whether an operation (or a cherry-pick)
  is unfinished.
- **A save-file port.** `SaveFilePicker` (implemented with `rfd`'s save
  dialog, polled on the UI thread) asks where patches and archives go;
  filter names come from translated Slint properties.
- Commit actions run through `OperationController::run` (one operation at
  a time, toasts, reload), in its `commit_actions` submodule.

## Alternatives considered

- **Bookmarks as git refs (`refs/bookmarks/*`).** Survive reinstalling and
  could be pushed, but other tools would show or prune unknown refs, and a
  user preference would change the repository. Rejected.
- **Bookmarks as branches (Mercurial-style).** Duplicates **Branch…**.
- **Hard-coded reset mode.** Simpler, but mixed-only loses a common use
  (soft reset to squash), and hard-only is too destructive by default.

## Consequences

- Bookmarks are not shared between clones or machines; moving the
  repository folder loses its bookmarks.
- A bookmark whose commit is gone (rewritten history) stays listed until
  removed; picking it says the commit is not in the loaded history.
- The data file holds repository paths in plain text (no secrets).
