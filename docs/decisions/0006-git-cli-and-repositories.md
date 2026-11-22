# ADR 0006: Git through the installed CLI, and repository workflows

- Status: Accepted
- Date: 2026-11-21

## Context

Cherry Git must show real repositories: open one from a folder chosen with
the native OS dialog, keep a most-recently-used list, and show the
repository in the sidebar, history (with graph), inspector, toolbar, status
bar, and title. The product requirement is to use the Git client already
installed on the computer for all Git work. Reading a repository can be slow
(large histories) and must never block the Slint UI thread.

## Decision

- **Git CLI adapter.** `application` defines the `GitRepository` port
  (`resolve_root`, `snapshot`, `current_branch`, `change_details`,
  `file_diff`) with a typed `GitError` (`GitNotFound`, `MissingDirectory`,
  `NotARepository`, `CommandFailed`, `UnexpectedOutput`, `Io`).
  `infrastructure::git::GitCli` implements it by running `git` with
  `std::process::Command` (arguments only, never a shell) and parsing
  machine-readable output: `status --porcelain=v2 --branch -z`,
  `for-each-ref` with a `%1f`-separated format, `log -z` with a fixed
  format and `--date=format-local:%Y-%m-%d %H:%M`, `stash list -z`,
  `worktree list --porcelain`, `.gitmodules` + `ls-files --stage`, and
  `diff --name-status/--numstat -z` plus unified diffs. Parsers are pure
  functions with unit tests; integration tests run the real `git` against
  temporary repositories.
- **Safe, non-interactive invocation.** Every command uses
  `--literal-pathspecs`, `GIT_TERMINAL_PROMPT=0`, `GIT_OPTIONAL_LOCKS=0`
  (reads never take the index lock), `core.quotepath=off`, no colors, no
  external diff, and stdin closed. On Windows, `platform::configure_background_command`
  sets `CREATE_NO_WINDOW` so no console window flashes.
- **Domain model.** `RepositorySnapshot` (head, upstream, branches, remotes,
  tags with peeled targets, stashes, submodules, worktrees, commits,
  working-tree counts, last fetch), `ChangeDetails`/`FileChange`/`DiffLine`,
  `RecentRepositories` (MRU, de-duplicated, max 10), and `StartupView`.
  Dates are formatted by git in local time, so no date crate is needed.
- **Use cases.** `OpenRepository` resolves the root, takes a snapshot of up
  to 2,000 commits, and moves the root to the front of the recent list
  (a failed save is logged, not fatal; an unreadable list is not
  overwritten). Queries: `LoadRecentRepositories`, `LoadRecentBranches`,
  `LoadChangeDetails`, `LoadFileDiff`.
- **Recent list storage.** `recent_repositories.toml` next to the settings
  file, versioned (`version = 1`, `[[repository]] path = …`), written
  atomically (shared `atomic_file` helper). A malformed file loads as an
  empty list. Non-UTF-8 paths are skipped (TOML strings are UTF-8).
- **Folder chooser.** `FolderPicker` port returning a non-`Send` future;
  `infrastructure::dialogs::RfdFolderPicker` uses `rfd::AsyncFileDialog`
  (default features: XDG desktop portal on Linux, so no GTK build
  dependency). The future is polled on the UI thread with
  `slint::spawn_local`, which satisfies macOS's main-thread requirement.
- **Threading.** A single `repository-worker` thread runs repository jobs in
  order (`gui::repository_worker`). `run()` returns a future resolved by the
  job; the UI thread awaits it via `slint::spawn_local`, so results update
  UI state on the Slint thread with no locks or `invoke_from_event_loop`
  plumbing. Panicking jobs resolve to `None` and the worker continues.
  Shutdown joins the worker after the event loop ends.
- **Presentation state.** `gui::state::repository::RepositoryState` holds
  the snapshot, recent list, selection, and details, with pure transitions
  (`begin_open`/`finish_open`, `select_row`/`finish_details`,
  `select_file`/`finish_diff`). Requests carry generation numbers; stale
  results are dropped, and queued detail loads for an outdated selection
  skip their git work. `RepositoryController` wires it to the worker, the
  folder picker, and the window; spawner, clock, and worker are injected,
  so tests run synchronously with fakes.
- **Startup.** `UserSettings.startup` (`welcome` default,
  `latest-repository`) is a new optional settings key (schema stays
  version 1, like `language`). With `latest-repository`, the most recent
  repository is reopened in the background at startup; on failure the
  Welcome screen shows with an error note and the entry stays in the list.

## Alternatives considered

- **libgit2 (`git2`) or gitoxide (`gix`).** Faster for some reads and no
  process spawning, but the requirement is to use the installed Git, which
  also guarantees identical behavior to the user's command line (config,
  hooks, credential helpers for later network operations). A C dependency
  (libgit2) would also complicate cross-platform builds.
- **`invoke_from_event_loop` callbacks instead of futures.** Would need the
  UI state in a thread-local or global to be reachable from `Send`
  closures; futures keep ownership on the UI thread explicitly.
- **GTK file dialog on Linux (`rfd` `gtk3` feature).** Needs GTK
  development packages to build; the portal works across desktops.
- **Relative dates ("12 min ago").** Need localized plural strings and a
  clock in the presenter; deferred in favor of git-formatted absolute dates.

## Consequences

- Git must be installed and on the `PATH`. macOS apps started from Finder
  get a minimal `PATH`, so `/usr/bin/git` (Xcode Command Line Tools) is the
  one found; a missing Git shows a clear error note.
- Each snapshot spawns about seven short git processes; histories beyond
  2,000 commits are truncated (pagination is follow-up work).
- The `rfd` adapter shows a real dialog and is not covered by automated
  tests; the folder-picking workflow is tested through the port with a fake.
- Opening, details, and diffs are read-only. Branch switching and stashing
  were added through a separate write port (see ADR 0010); fetch, pull,
  push, branches, merge, rebase, stash, and conflict resolution through
  further ports (see ADR 0011). Committing remains follow-up work.
