# ADR 0030: Application updates from GitHub releases

- Status: Accepted
- Date: 2026-12-03

## Context

Cherry Git had no way to learn about, download, or install a newer
version. Releases are published on the project's GitHub repository
(`developer82/cherry-git`, public). We want:

- **Check for updates…** in the menus: macOS menu bar, and a Help menu in
  the title bar on Windows and Linux (which also gets **About**).
- Automatic, quiet checks.
- The update state in the title bar, at the end: "Checking for updates…"
  with a spinner, an **Update** button, "Downloading update… NN%", and
  **Update Now**, which installs the update and restarts.
- A downloaded but not installed update survives a restart.
- An opt-in setting for beta (prerelease) versions, off by default.

Constraints: no new crates unless needed (`ureq`, `serde_json`, `sha2`,
and `toml` are already used); `unsafe` is forbidden; no network or file
work on the UI thread; there is no release pipeline yet, and only macOS
has a packaging script.

Slint 1.19 builds the macOS application menu from fixed roles only (About,
Settings, Services, Hide, Quit; see `create_app_menu` in
`i-slint-backend-winit`'s `muda.rs`), so a custom item cannot be placed in
the **Cherry Git** menu without forking Slint.

## Decision

### Release convention

Releases are uploaded by hand and must follow this convention:

- Tag `vX.Y.Z` or `vX.Y.Z-<prerelease>` (for example `v1.3.0-beta.2`).
  GitHub's **prerelease** flag (or a prerelease version) marks a beta.
  Drafts are ignored.
- One archive per operating system and processor:

  | OS      | Asset                                   | Contents           |
  | ------- | --------------------------------------- | ------------------ |
  | macOS   | `cherry-git-<ver>-macos-<arch>.zip`     | `Cherry Git.app` (made with `ditto -c -k --keepParent`) |
  | Windows | `cherry-git-<ver>-windows-<arch>.zip`   | `cherry-git.exe`   |
  | Linux   | `cherry-git-<ver>-linux-<arch>.tar.gz`  | `cherry-git`       |

  `<ver>` is the version without the `v`; `<arch>` is `aarch64` or
  `x86_64`.
- A `SHA256SUMS` asset listing each archive (`<64 hex>  <file name>`, as
  `shasum -a 256` writes it). A release without it, or without the
  archive for this computer, is never offered.

`scripts/package-macos.sh` writes the macOS archive and its checksum line.

### Layers

- **Domain.** `AppVersion` (semantic-version parsing and precedence,
  hand-written), `Release`/`ReleaseAsset`/`UpdateCandidate`/`PendingUpdate`,
  and `select_update`: the newest release newer than the running one with
  this target's archive and `SHA256SUMS`; prereleases only with the beta
  setting (beta users also get newer stable releases).
  `UserSettings::beta_updates` (default off; `beta_updates` in
  `settings.toml`, no schema bump).
- **Application.** Ports `ReleaseFeed`, `UpdateDownloader`,
  `UpdateInstaller`, `PendingUpdateStore` with one error type
  `UpdateError`; use cases `CheckForUpdates`, `DownloadUpdate`,
  `LoadPendingUpdate`, `InstallUpdate`; and `UpdatePhase`, the workflow's
  state machine (Idle → Checking → Available → Downloading → Ready →
  Installing), with pure transitions.
- **Infrastructure** (`updates/`).
  - `GitHubReleaseFeed`: unauthenticated `GET
    https://api.github.com/repos/<repo>/releases?per_page=20` through the
    existing `HttpClient`. A 403/429 with `x-ratelimit-remaining: 0` is
    `RateLimited`. Only HTTPS asset URLs are kept.
  - `HttpUpdateDownloader`: its own `ureq` agent (HTTPS only, redirects to
    GitHub's CDN, connect/response timeouts, a one-hour body limit), streams
    to `<name>.part`, hashes while writing, reports progress, honors
    cancellation, refuses more than 512 MiB, and renames the file into
    place only when the checksum matches. It deletes only files inside its
    folder.
  - `SystemUpdateInstaller`: unpacks with the OS's own tool into a staging
    folder **next to** the installed copy (so the swap is a same-volume
    rename): `ditto -x -k` on macOS, `tar -xzf` on Linux, and
    `%SystemRoot%\System32\tar.exe -xf` (bsdtar, Windows 10 1803+) on
    Windows; the full path avoids another `tar` on `PATH`. It takes only the
    expected entry (a `.app` folder, or the executable; links are refused),
    renames the installed copy to `<name>.old`, renames the new one into
    place (undoing the first rename if this fails), and deletes `<name>.old`.
    Windows cannot delete a running program, so leftovers are deleted at the
    next start (`remove_leftovers`). It replaces the `.app` bundle on macOS
    (found from the executable's path) and the executable elsewhere.
  - `TomlPendingUpdateStore`: the pending update (version, archive path,
    SHA-256) as a versioned TOML file.
  - Per-OS pieces (`UPDATE_INSTALL_KIND`, `update_os`, the unpack and
    relaunch commands) live in `platform/{macos,windows,linux}.rs`.
- **Storage.** Archives and the pending record share
  `<cache dir>/cherry-git/updates/`. Clearing the cache deletes both
  together; `LoadPendingUpdate` also forgets a record whose archive is
  missing, damaged, or not newer than the running version.
- **GUI.** `UpdateController` (UI thread; its own `update-worker` thread)
  restores a pending update at start, checks 10 s after launch and then
  every 24 h, and re-checks when the beta setting is turned on. Automatic
  checks are silent (failures are only logged); a check from the menu
  shows the spinner and a toast when there is nothing new or it fails.
  Download progress crosses threads through an atomic that a 150 ms UI
  timer reads, so no UI state is touched off the UI thread. After a
  successful install the window closes through the normal path.
- **Restart.** `run` returns `RunOutcome::Relaunch`; `main` starts the new
  copy (`open -n <bundle>` on macOS, the executable elsewhere) only after
  the window closed and queued settings were written, so the new instance
  never reads half-saved settings.
- **Menus.** macOS: a **Help** menu with **Check for updates…** (the
  application menu takes only predefined roles). Windows and Linux: the
  title bar's Help label opens a popup with **About Cherry Git** and
  **Check for updates…** (keyboard: Enter/Space/↓ to open, arrows, Enter,
  Esc).
- **Test override.** `CHERRY_GIT_UPDATE_REPOSITORY` (`owner/name`) takes
  updates from another repository. Every build reads it, because macOS
  development builds are not in a bundle and cannot install; setting a
  process's environment already allows running any other program.

## Security

- All traffic is HTTPS (`https_only`); asset URLs that are not HTTPS are
  dropped.
- The archive must match the SHA-256 listed in the release's `SHA256SUMS`,
  checked while downloading and again just before installing. This
  protects against corrupted or truncated downloads and against a changed
  file on disk. It does **not** prove authenticity: someone able to change
  the release could change both files. Signature verification (for
  example minisign with a key built into the app) is future work.
- Archive names are checked to be plain file names; unpacking happens in a
  fresh folder and only the expected entry is moved; links are refused.
- The pending-update record cannot make the app delete files outside the
  update folder.

## Alternatives considered

- **`self_update` / `self-replace` crates.** More dependencies (and
  `self-replace` uses `unsafe` on Windows) for what is a few renames here.
- **Forking Slint to add an app-menu role.** Exactly where the request put
  it, but every Slint upgrade would carry the patch.
- **Pending record in the config directory.** It could outlive its archive
  when the cache is cleared; keeping both together is simpler.
- **Installing on quit.** Surprising, and harder to report failures.

## Consequences

- Release assets must follow the convention above, or nothing is offered.
- Copies that cannot update themselves report no target and the menu check
  says so: development builds (not in an app bundle on macOS), Linux
  AppImages, and operating systems or processors without release builds.
- The app must be able to write to its own folder (`/Applications` is
  writable for admin users; per-user installs are fine). Otherwise the
  install fails with a toast naming the folder, and the download stays for
  a retry.
- Linux distribution packages (deb, rpm) would be overwritten outside the
  package manager; there are none yet. When they exist, they should report
  no target.
- Unauthenticated GitHub API calls are limited to 60 per hour per IP
  address; daily checks stay far below.
- Platform behavior was tested on macOS. The Windows and Linux install
  steps are covered by tests run on temporary folders; the real unpack and
  restart must still be verified on those systems.
