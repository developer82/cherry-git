# ADR 0011: Repository operations, in-app credentials, and conflict resolution

- Status: Accepted
- Date: 2026-11-22

## Context

The toolbar's Fetch, Pull, Push, Branch, Merge, Rebase, Stash, and Pop
buttons only logged a message. They should behave as in familiar git
clients. Product decisions made for this change:

- Merge and Rebase open a dialog (branch dropdown and options: merge mode
  fast-forward-if-possible / no-ff / ff-only / squash; autostash). With
  uncommitted changes they continue only if the user agrees to stash them
  around the operation.
- Conflicts are resolved in the app with a full resolver (per-conflict
  choice of current / incoming / both in either order, editable result,
  whole-file choices), then Continue or Abort.
- Pull follows the user's `pull.rebase` / `pull.ff`; when neither is set it
  only fast-forwards and offers Merge or Rebase when the branches diverged.
- Push without an upstream pushes to the push remote and sets the upstream;
  a rejected push offers Pull or a confirmed force push with lease.
- Credentials are asked for in the app (not only through credential helpers).
- Stash has a dialog (message, include untracked); Pop applies the latest
  stash. New branch has a dialog (name with live validation, starting point,
  switch). Fetch is `--all --prune --tags`.
- Network operations show progress with Cancel; read-only browsing stays
  usable meanwhile.

Constraints: git through the installed CLI only (ADR 0006), no blocking work
on the UI thread, no `unsafe`, every user-facing string translatable.

## Decision

- **Ports.** `GitRepository` stays read-only. New ports in `application`:
  `RemoteSync` (fetch, pull, push, their configuration), `RepositoryOperations`
  (create branch, merge, rebase, stash push/pop/drop, unstage, in-progress
  operation, continue, abort), `ConflictResolution` (conflicted files, read,
  resolve with text or a side), and `CredentialPrompt`. Results that are
  normal outcomes are values (`IntegrationResult::{UpToDate, Completed,
  Conflicts}`, `PullOutcome::Diverged`, `PushOutcome::Rejected`); `GitError`
  gained `Cancelled`, `AuthenticationFailed`, `Rejected`, and `Diverged`.
  Push destination and pull strategy are decided in the application/domain
  (`choose_push_remote`, `PullStrategy::for_config`) from configuration the
  port reads.
- **Domain.** `BranchName` implements `git check-ref-format --branch` rules
  so the dialog validates on every keystroke without starting git.
  `ConflictDocument` parses `merge`, `diff3`, and `zdiff3` markers into
  common text and hunks and renders a result from a `HunkChoice` per hunk.
  `RepositorySnapshot` now has `remotes`, `operation`
  (`InProgressOperation`), and untracked/conflicted counts.
- **Infrastructure.** `GitCli` implements the ports. Repository-changing
  commands run with `LANGUAGE=en` (messages are classified by a pure
  `classify` module), `GIT_EDITOR=true`, `GIT_SEQUENCE_EDITOR=true`,
  `GIT_MERGE_AUTOEDIT=no` (git never waits for an editor). Where git offers
  locale-independent signals they are used instead of text: unmerged index
  entries (`ls-files -u`) mean conflicts, `HEAD` before/after means up to
  date, `push --porcelain` `!` lines mean rejected, ahead/behind counts mean
  diverged. In-progress operations come from `rev-parse --git-path`
  (`MERGE_HEAD`, `rebase-merge`, `rebase-apply`, `CHERRY_PICK_HEAD`,
  `REVERT_HEAD`); unmerged files without any of them mean a stash apply.
  Conflict file paths from git are confined to the repository (no absolute
  paths or `..`).
- **Cancellation.** `CancellationToken` (an `Arc<AtomicBool>`) is passed to
  network port calls. The runner then spawns git with piped output read on
  helper threads, polls `try_wait` every 50 ms, and kills git when the token
  is set.
- **Askpass.** The app executable is git's `GIT_ASKPASS` and `SSH_ASKPASS`
  (`SSH_ASKPASS_REQUIRE=force`) for network commands. Started that way
  (`CHERRY_GIT_ASKPASS_ENDPOINT` set), `main` runs the askpass client before
  any logging or UI: it sends the prompt to the `AskpassServer` in the
  running app over `127.0.0.1` with length-prefixed frames, and prints the
  answer. The server checks a random 256-bit token (from `getrandom`,
  already in the dependency graph) in constant time, bounds frame sizes and
  request time, and never logs answers. `GuiCredentialPrompt` shows the
  dialog with `upgrade_in_event_loop` and waits on a channel (5-minute
  timeout). Credential helpers and ssh-agent are still tried first by git.
- **GUI.** A second single-thread worker, `operation-worker`, runs
  operations so reads on `repository-worker` are not queued behind a long
  fetch. `OperationController` (toolbar actions, dialogs, toasts) and
  `ConflictController` (banner, resolver, continue/abort) live on the UI
  thread; `Confirmations` is shared by both for force push, pull with
  changes, and abort. `ConflictSession` is pure state with generation
  numbers for file loads. The resolver closes when a snapshot shows the
  operation ended, but only after one showed it running (a stale snapshot
  must not close a resolver that just opened). Because git shows a stash
  apply only through its conflicts, resolving the last file of one finishes
  it right away (unstage; drop the stash if the app popped it).
- **UI.** `ModalFrame` is the shared dialog shell (scrim, card, Escape /
  outside click, Enter, present/dismiss animation); Slint does not allow
  `@children` in a conditional element, so the frame is hidden with
  `visible` instead of being destroyed. The resolver body uses
  `Locale.rtl`-aware absolute positions because wrapped text in a flexbox
  row is a binding loop (as in ADR 0010). Toolbar buttons get a spinning
  busy icon; the banner slides open and closed; durations are theme tokens.

## Alternatives considered

- **libgit2 / gitoxide for network operations.** Rejected as in ADR 0006;
  the CLI also brings the user's credential helpers, hooks, and SSH config.
- **Credential helpers and ssh-agent only.** Simpler, but users without a
  helper (or with a passphrase-protected key and no agent) could not sign
  in without leaving the app.
- **A separate askpass helper binary.** Needs packaging and locating a
  second executable on every OS; reusing the app binary avoids both.
- **Unix sockets / named pipes for askpass.** Tighter permissions, but needs
  per-OS code (named pipes need a new dependency or `unsafe` on Windows);
  loopback TCP with a secret token works everywhere with `std`.
- **Auto-abort on conflicts.** Never leaves a half-finished repository, but
  makes merging conflicting branches impossible in the app.
- **One write port.** `RepositoryOperations` and `ConflictResolution` could
  be one trait; they are separate so the resolver's fakes stay small.

## Consequences

- Git 2.30+ is needed for force push (`--force-if-includes`); 2.27+ for
  merge `--autostash`. OpenSSH 8.4+ honors `SSH_ASKPASS_REQUIRE`; older
  versions only use the askpass helper without a terminal.
- On Windows, Cancel kills `git.exe`; helper processes it started (for
  example `git-remote-https`) may linger briefly. The askpass client writes
  to the pipe git gives it, which works for the GUI-subsystem release
  binary; this and Linux `SSH_ASKPASS` behavior must be verified on those
  systems.
- Classification of authentication failures relies on English messages
  (`LANGUAGE=en`); a git build without gettext is English anyway.
- Interactive rebase, cherry-pick/revert from the UI, choosing which stash
  to pop, and committing are follow-up work. The resolver shows one file's
  result as a single text editor (no three-way view of the base).
