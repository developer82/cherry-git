# ADR 0020: Changes screen, hunk staging, and the file watcher

- Status: Accepted
- Date: 2026-11-27

## Context

The sidebar listed **Changes** but only the history existed; the working
tree could only be viewed, as one diff against `HEAD`. Users need to prepare
commits in the app. Product decisions for this change:

- A dedicated Changes screen replaces the history in the main content (not
  the design mock's variant, which puts staging in the inspector).
- First version: stage and unstage files, commit, discard, amend, and stage,
  unstage, or discard single hunks.
- The screen follows changes made outside the app through a file watcher.

Constraints: git only through the installed CLI (ADR 0006), no blocking work
on the UI thread, every platform supported.

## Decision

- **Domain.** `WorkingTreeChanges` lists files with their staged (index vs
  `HEAD`) and unstaged (working tree vs index) state, so a partly staged
  file appears in both lists. `CommitMessage` rejects blank messages.
  `HunkId` names a hunk by its exact header and text.
- **Port.** A new `WorkingCopy` port (changes, side diffs, stage, unstage,
  discard, apply a hunk, commit, last message) instead of widening
  `GitRepository`, whose `ChangeTarget` matches stay untouched. Use cases
  (`ChangeFiles`, `ApplyHunk`, `CommitChanges`) re-read the changes and
  refuse conflicted files, blank messages, and empty commits before running
  git.
- **Git commands.** Per-file state comes from the existing
  `status --porcelain=v2 -z` call (its counts are now derived from the
  entries). Stage: `add -A`; unstage: `restore --staged` (`rm --cached`
  before the first commit, and both paths of a rename); discard:
  `restore --worktree` for tracked files and `clean -f` for the named
  untracked files only (never `-d`/`-x`). Commit: `commit -F -` with the
  message on standard input (no shell), so hooks run and their output is
  reported.
- **Hunks.** The diff is read again and split into raw hunks; the hunk whose
  header and text equal the `HunkId` is turned into a one-hunk patch (file
  header plus hunk) and piped to `git apply --cached` (stage),
  `--cached -R` (unstage), or `-R` (discard), with `--whitespace=nowarn`.
  When no hunk matches, `GitError::HunkChanged` is returned and nothing is
  applied. Hunks cut off by the 5,000-line display limit get no buttons.
- **GUI.** The active screen is presentation state in `RepositoryState`
  (the sidebar highlights it). A `ChangesBridge` Slint global carries the
  screen's state and intents. `ChangesController` reads on the repository
  worker and runs changes on the operation worker, one at a time; after each
  it reads the changes and the repository again.
- **Watcher.** A `RepositoryWatcher` port, implemented with the `notify`
  crate (FSEvents, inotify, ReadDirectoryChangesW). It watches the working
  tree and the git directories (including a linked worktree's common one),
  ignores git's object, log, and lock files, and coalesces bursts (300 ms
  quiet, 2 s at most) on its own thread. That thread also asks
  `git check-ignore` about the changed files and drops a burst in which git
  ignores every one; it remembers ignored folders until the index, a
  `.gitignore`, or `info/exclude` changes, so a build starts git once, not
  for every burst. Changes of the user's global ignore file are noticed at
  the next of those. Working-tree changes update the
  changes and the counts in place (`RepositoryController::update_working_tree`)
  so the history keeps its selection; changes to refs, `HEAD`, or an
  operation's state read the whole repository again. Reports are posted to
  the event loop through `ChangesBridge.files-changed`. If watching fails,
  the window activation reads the changes again.

## Alternatives considered

- **Staging in the inspector (the mock).** Less new UI, but too little room
  for two lists, a diff with hunk buttons, and a commit box.
- **Applying hunks with line numbers or `--recount` patches built from the
  shown lines.** Fragile with CRLF files and missing final newlines; exact
  raw hunks round-trip them and make staleness detection trivial.
- **libgit2 / gix for the index.** Rejected by ADR 0006 (one git, the user's
  configuration, hooks, and filters).
- **Polling `git status` on a timer.** No dependency, but slow to notice
  changes or wasteful on large repositories, and it never sleeps.
- **Reloading only when the window is activated.** Misses changes made while
  the app is visible next to an editor or terminal; kept as the fallback.
- **`notify-debouncer-*` crates.** Our coalescing is a few lines, needs no
  extra dependency, and classifies events (working tree vs repository).

## Consequences

- New dependency `notify` (CC0-1.0, infrastructure only). Linux users with
  many large repositories may reach the inotify watch limit; the app logs it
  and falls back to reading on activation.
- Watcher behavior differs per OS; its integration tests run on each CI
  runner with real notifications.
- Line-level staging, an AI commit message, and "reveal in file manager"
  are not part of this change.
