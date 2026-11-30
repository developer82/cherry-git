# ADR 0028: Cloning repositories

- Status: Accepted
- Date: 2026-11-30

## Context

The repository menu's **Clone…** item was shown disabled. Cloning differs
from the other repository operations (ADR 0011): there is no open
repository to run git in, it can take minutes, it may need credentials, and
a failure can leave a half-written folder on disk.

## Decision

- **Domain.** `CloneDirectoryName` validates the new folder's name with
  rules that hold on every supported system (no path separators or
  Windows-reserved characters, not `.`/`..`, no surrounding spaces, no
  trailing dot) and derives git's default name from a URL
  (`CloneDirectoryName::from_url`). The URL reuses `RemoteUrl`.
- **Application.** A new port, `RepositoryCloner`, with one method
  (`clone_repository(url, destination, cancel)`), and a command,
  `CloneRepository`, that clones into `parent/name` and returns the new
  folder. Opening it stays with `OpenRepository`, so the recent list and
  the window update exactly as for **Open repository…**. The port is
  separate from `RemoteSync`, whose methods all act on an existing
  repository.
- **Infrastructure.** `GitCli` runs `git clone -- <url> <name>` in the
  parent folder with the operation environment and askpass (credential
  prompts work as for fetch) and the cancellation token. Git removes its
  partial clone when it fails, but not when it is killed on cancel, so the
  adapter removes the destination after a failed or cancelled clone — only
  if the folder did not exist before the clone started.
- **GUI.** `CloneController` owns the dialog's form (URL, location, name;
  the name follows the URL until the user types one) and exposes it through
  a `CloneBridge` global, so the menu and dialog need no window-level
  properties. Clones run on their own single-thread `clone-worker`, apart
  from the repository and operation workers, so a long clone never delays
  the open repository; further clones queue. Progress, success, and failure
  are toasts (Cancel on progress, Retry on failure reopening the dialog with
  the same values).

## Alternatives considered

- **Progress inside the dialog** (keeping it open while cloning). Blocks
  the window for minutes and duplicates the toast pattern every other
  network operation uses. Rejected.
- **Checking the destination before cloning.** Git already refuses a
  non-empty folder with a clear message (shown in the failure toast); a
  separate check would race with the clone anyway.
- **A clone method on `RemoteSync`.** Mixes an operation without a
  repository into a port whose every method takes one.

## Consequences

- Clone options (branch, depth, submodules recursion) are not offered;
  git's defaults apply.
- The default location is remembered only while the app runs.
- Git's progress percentage is not shown; the toast only says a clone is
  running.
