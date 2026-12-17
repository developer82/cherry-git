# Cherry Git features

## Main window

Cherry Git draws its own title bar in place of the OS one. The window has
rounded corners, can be resized from any edge, and has a minimum size of
900×420.

- **macOS:** the OS draws the rounded corners and shadow; maximizing uses the
  native animated zoom, which fills the screen except the menu bar and Dock.
- **Windows 11:** the OS rounds the corners (Windows 10 shows square corners).
- **Linux:** the app rounds the corners itself (requires a compositing window
  manager); corners become square when the window is maximized.

### Window size and position

The app remembers where its window was and opens it there next time: the
same size, the same position (on the same display, when several are
connected), and maximized if it was maximized. A window that was maximized
returns to its earlier size when un-maximized. Minimized and full-screen
states are not restored; the window opens at its last normal size instead.

- **First start** (nothing remembered yet): the window covers 80% of the
  width and height of the primary display, centered on it.
- **Display no longer connected:** if less than the top 100×40 pixels of the
  window would be on a display (so the title bar could not be reached), the
  window keeps its size and is centered on the primary display.
- **Smaller display:** a remembered size larger than the display is reduced
  to fit it.
- **Wayland (Linux):** apps cannot choose their window position there, so
  only the size and maximized state are restored; the compositor places the
  window.

The size and position are saved when the app quits, in a small file next to
the settings file (`window_state.toml`, see [Saved settings](#saved-settings)).
If the file is missing or unreadable, the window opens as on first start.

### Title bar

The 38px bar at the top of the window contains, from left to right:

- **Window controls (macOS)** — close (red), minimize (yellow), and
  maximize/restore (green) at the left edge, vertically centered in the
  bar, with a glassy look (gradient, highlight, thin rim). Hovering the
  group fades in macOS-style symbols (×, −, and two diagonal arrows). While
  the window is not focused the controls are gray; hovering them fades
  their colors back in. Closing the window quits the app.
- **Window controls (Windows and Linux)** — Windows-style minimize,
  maximize, and close buttons at the right edge of the bar, as tall as the
  bar and 46px wide, with thin line symbols. Hovering a button shades it;
  Close turns red with a white ×. While the window is maximized the middle
  button shows the restore symbol (two overlapping squares) and restores
  the window. While the window is not focused the symbols are dimmed.
  Closing the window quits the app.
- **Menus** (Windows and Linux) — each label opens a menu with the same
  actions as the [macOS menu bar](#macos-menu-bar):
  - **File**: Open repository…, Clone repository…, Initialize a new
    repository…, Quit Cherry Git.
  - **Edit**: Copy commit ID (Ctrl+C; the selected commit in the history),
    Repository settings… (Ctrl+Shift+,; with a repository open), Settings….
  - **View**: Welcome screen, Light mode / Dark mode, Terminal (Ctrl+J) and
    Agent, which show a check mark while open.
  - **Repository**: Fetch, Pull, Push, Push to…, Stash…, Pop stash.
  - **Branch**: New branch…, Merge…, Rebase….
  - **Help**: About Cherry Git and Check for updates… (see
    [Updates](#updates)).

  Entries are grayed out when they cannot run (no repository open, or the
  toolbar does not offer the action), and shortcuts are shown at the end of
  their row. Click a label, or focus it and press Enter, Space, or ↓; in a
  menu, ↑/↓ move, Enter or Space picks, Esc closes, and ←/→ move to the
  neighboring menu. While a menu is open, moving the pointer onto another
  menu's label opens that menu instead, and clicking the open menu's label
  closes it. On macOS the title bar leaves the menus out: they are
  in the [macOS menu bar](#macos-menu-bar) instead.
- **Window title** — "Cherry Git — *repository name*" while a repository is
  open, otherwise just "Cherry Git".
- **Update status** — at the end of the bar, before the theme toggle: what
  the app is doing about a new version (see [Updates](#updates)). Empty
  most of the time.
- **Theme toggle** — switches between dark and light themes with a short
  (250 ms) color cross-fade (sun icon in dark mode, moon icon in light mode).
  The choice is saved and restored the next time the app opens. Until the
  theme is toggled for the first time, the app follows the OS color scheme.
  To follow the OS again, pick **System** in [Settings](#settings).
- **Settings** — a gear button right after the theme toggle that opens
  [Settings](#settings).

Drag empty space in the bar to move the window. Double-click empty space to
maximize or restore it. On macOS, double-clicking the top part of the bar
follows the system setting ("Double-click a window's title bar to"), like
other Mac apps.


### macOS menu bar

On macOS the application menus are in the system menu bar at the top of the
screen, not in the window. The application menu next to the Apple logo is
named **Cherry Git** (also when the app runs outside an app bundle, such as
with `cargo run`) and holds **About Cherry Git**, the standard Services,
Hide, and Quit items, and **Settings…** (⌘,), which opens
[Settings](#settings).

**About Cherry Git** opens the [About dialog](#about-dialog).

The other menus hold the actions the window already offers:

- **File** — Open repository…, which opens the folder chooser like the
  Welcome screen's button, and Clone repository…, which opens the
  [clone dialog](#cloning-a-repository) like **Clone…** in the repository
  menu, and Initialize a new repository…, which
  [creates a new repository](#initializing-a-new-repository) like the
  Welcome screen's link.
- **View** — Welcome screen (shows the [Welcome screen](#welcome-screen) in
  the main view, also while a repository is open), Dark mode / Light mode (names the theme it
  switches to: Light mode while the dark theme is on, Dark mode otherwise;
  choosing it switches themes like the title bar toggle), Terminal, and Agent (checked
  while their panel is open; choosing one shows or hides it).
- **Repository** — Fetch, Pull, Push, Push to…, Stash…, and Pop stash.
- **Branch** — New branch…, Merge…, and Rebase….
- **Help** — Check for updates… (see [Updates](#updates)). macOS adds its
  menu search field here. The item is in Help rather than the Cherry Git
  menu because the UI toolkit only lets its predefined items (About,
  Settings, Services, Hide, Quit) into the application menu.

Repository and Branch items are enabled exactly when the matching
[toolbar](#toolbar) button is. Edit has no items yet, so it is not shown.

### About dialog

**About Cherry Git** (macOS application menu; **Help** menu on Windows and
Linux) opens a 600 × 720 px dialog (smaller in a small window). A header bar
shows "ABOUT" and a boxed close (×) button labelled "Close About"; below it
the body scrolls. The close button, Esc, or a click outside the dialog
closes it. Everything is mirrored in Hebrew. Every value comes from the
application's own metadata; anything the build does not know is left out
rather than shown empty.

The body has four sections, divided by thin lines:

1. **Identity** (centered). The Cherry Git logo (light or dark, following
   the theme), the tagline, "Version 0.1.0", and "Built 2026-12-05 · commit
   a1b2c3d" ("Built {date}" or "Commit {hash}" when only one is known; left
   out when neither is). The build identifier is the short commit hash the
   app was built from (`-dirty` when the working tree had uncommitted
   changes) or, in CI, the `CHERRY_GIT_BUILD_NUMBER` build variable; the
   date is the UTC build date (`SOURCE_DATE_EPOCH` or `CHERRY_GIT_BUILD_DATE`
   when set). Then a paragraph on what Cherry Git is for, and the update
   row: **Check for Updates** runs the same check as Help ▸ Check for
   updates (see [Updates](#updates)); the row then shows "Checking for
   updates…" with a spinner, "You're up to date" with **Check Again**,
   "Couldn't check for updates" with **Try Again**, "This copy can't update
   itself" (development builds and systems without release builds),
   "Version X is available (you have Y)" with **Download**, the download
   percentage, "Version X is ready to install" with **Update Now**, or
   "Installing update…". It always shows the same state as the title bar.
2. **LINKS**, then **System Information**. One row per link the project
   has: its icon and name at the start, its address (without `https://`,
   shortened with "…" when long) and an "opens in the browser" icon at the
   end — Website, Source code on GitHub, Documentation, Request a feature
   (a new GitHub issue labelled `enhancement`), and Contact support (a
   `mailto:` address). Documentation and Contact support are supported but
   not configured, so they are not shown; with no links the heading is
   hidden too. Rows highlight on hover, show an accent border on keyboard
   focus, and open on click, Enter, or Space. If the browser cannot be
   started, the status line (below) says so.

   **System Information** is a row of the same look with a chevron. Click,
   Enter, or Space opens or closes it; the arrow pointing along the reading
   direction opens it and the other closes it. It opens over 300 ms
   (height and opacity) to the application, version, build, build date,
   operating system and its version, processor architecture, the Rust
   compiler, the UI framework (Slint and its version), the build profile,
   and the interface language, values in a monospaced font. Until the
   details are read (in the background when the dialog opens) it says
   "Collecting system information…". Closing removes the details once the
   animation ends.
3. **SUPPORT.** Outlined buttons with tooltips: **Open Logs Folder** shows
   the [log folder](#diagnostic-logs) in Finder, Explorer, or the file
   manager (hidden when logs are not written to a file); **Copy System
   Information** copies a plain-text report (below); **Report a Bug** opens
   a new GitHub issue labelled `bug`. Nothing is ever uploaded. Under the
   buttons a status line fades in for 4 seconds, always with an icon:
   "System information copied to the clipboard.", or "Could not copy to the
   clipboard.", "Could not open the link in your browser.", or "Could not
   open the logs folder."
4. **Credits and legal** (centered). "Made with Slint.", "Developed by Ophir
   Oren", "© 2026 Ophir Oren", "Released under the MIT License.", then text
   links — **What's New**, **Open Source Licenses**, and Privacy Policy and
   Terms of Use when configured — and Slint's "Made with Slint" logo (its
   license asks for it in the About dialog; clicking it opens slint.dev).

The copied system report:

```text
Application: Cherry Git
Version: 0.1.0
Build: a1b2c3d
Build Date: 2026-12-05
Platform: macOS
OS Version: 15.1
Architecture: aarch64
Runtime: rustc 1.96.0
Framework: Slint 1.19.0
Build Profile: release
Language: English (US) (en-US)
```

Its labels are always in English. It holds no paths, user names,
repository names, settings, or credentials; unknown values are left out.

**What's New** opens the release notes bundled with the app (the project's
`docs/release_notes_v*.md` files, newest first) in their own scrolling
dialog, with the installed version above them. **Open Source Licenses**
opens a dialog listing every third-party component compiled into Cherry
Git (about 435 crates, Skia, and the Material Symbols icons), searchable by
name or license. Selecting one (click, or Up/Down Arrow in the list) shows
its version, license, a **Homepage** link when it has one, and the full
license and notice texts it ships with (or the standard text of its license
when it ships none). With nothing selected, it shows Cherry Git's own MIT
license. It also thanks Slint, Skia, Git, and WezTerm. Both open above the
About dialog; Esc closes only the top one and returns the keyboard to the
About dialog.

### Diagnostic logs

Cherry Git writes its log to the terminal it was started from and to a
file: `~/Library/Logs/cherry-git/cherry-git.log` on macOS (also visible in
Console.app), `$XDG_STATE_HOME/cherry-git/logs/` (usually
`~/.local/state/cherry-git/logs/`) on Linux, and
`%LOCALAPPDATA%\cherry-git\logs\` on Windows. When the file passes 5 MB
it is renamed to `cherry-git.1.log` (replacing the previous one) and a new
file starts, so at most about 10 MB are kept. `CHERRY_GIT_LOG` sets the
level (default `info`). If the folder cannot be created, logs go only to
the terminal and About hides Open Logs Folder. Logs stay on your computer.

### Updates

Cherry Git updates itself from the releases published on its GitHub
repository (`https://github.com/developer82/cherry-git/releases`).

- **Automatic checks** — 10 seconds after the app opens, then once a day
  while it stays open. They are quiet: nothing shows unless a newer
  version is found, and failures (offline, GitHub's rate limit) are only
  logged.
- **Check for updates…** — in the Help menu (macOS menu bar; title bar on
  Windows and Linux). While it runs, the title bar shows "Checking for
  updates…" with a spinning icon. When there is nothing new, a
  notification says "You're using the latest version of Cherry Git
  (*version*)". When the update server cannot be reached, a notification
  says so.
- **Update** — when a newer version exists, an **Update** button appears in
  the title bar (its accessible description names the version). Clicking
  it downloads the update; the title bar shows "Downloading update… NN%"
  with a spinning icon.
- **Update Now** — once the download is complete and verified, an
  **Update Now** button replaces it. Clicking it shows "Installing
  update…", replaces the app with the new version, closes the window, and
  starts the new version.
- **Later** — if you quit without clicking **Update Now**, the button is
  there again the next time you open Cherry Git (the download is kept).
- The title bar status fades in and out (200 ms) and fades through when it
  changes.
- **Beta versions** — off by default. Turn on **Include beta versions**
  (Settings → General → Updates) to also be offered prerelease versions.
  Turning it on checks again right away. Beta users also receive newer
  stable versions.

What is downloaded:

- Only releases newer than the running version that have an archive for
  this operating system and processor and a `SHA256SUMS` file are offered
  (the naming convention is in `docs/decisions/0030-auto-updates.md`).
  Draft releases are ignored.
- The archive's SHA-256 checksum must match `SHA256SUMS`, both when it is
  downloaded and right before it is installed. A damaged download is
  deleted and a notification says the update couldn't be downloaded or
  verified; click **Update** to try again.
- Downloads are kept in the cache folder (`updates` inside
  `~/Library/Caches/cherry-git`, `$XDG_CACHE_HOME/cherry-git`, or
  `%LOCALAPPDATA%\cherry-git`) with a small `pending_update.toml` record.
  **Clear all** in Settings → Storage deletes them; the update is then
  found and downloaded again.

Installing:

- macOS replaces the whole `Cherry Git.app` bundle wherever it is
  installed; Windows and Linux replace the `cherry-git` executable.
- The app needs permission to write to the folder it is installed in.
  When it cannot, a notification names the folder and suggests moving the
  app or downloading the update from the releases page; the download is
  kept so **Update Now** can be tried again.
- Copies that cannot update themselves — development builds run with
  `cargo run`, Linux AppImages, and systems without release builds — say
  "Updates aren't available" when you check from the menu.

### Toolbar

The 50px bar under the title bar holds repository actions. Without an open
repository the branch selector and the repository actions are disabled
(dimmed, and reported as unavailable to screen readers). Each action is also
disabled while it cannot do anything (see below), while another operation
or a branch switch runs, and while a merge, rebase, or stash apply is
unfinished (only Fetch stays available then; see
[Unfinished operations](#unfinished-operations-and-conflicts)).

Operations run one at a time in the background; the history and commit
details stay usable meanwhile. The running action's icon turns into a
spinning sync icon. Every operation reports its result in a
[toast](#notifications-toasts) and the repository is reloaded afterwards.

- **Branch selector** — shows the checked-out branch of the open repository
  (the abbreviated commit id when `HEAD` is detached). Click it to open the
  [branch menu](#branch-menu). While a switch runs it reads "Switching…" and
  is disabled.
- **Fetch** — fetches every remote (`git fetch --all --prune --tags`):
  remote branches deleted on the server disappear, and new tags arrive.
  Needs a remote. A toast shows progress with **Cancel**, which stops git.
- **Automatic fetch** — Cherry Git also fetches the open repository's
  remotes on its own, so ahead / behind counts stay current: when a
  repository opens, every interval (1, 5, 15, or 30 minutes; 1 minute by
  default), and when the window gains focus (at most once every 30
  seconds). It runs quietly in the background: no progress toast, no
  credential prompt, and it is skipped while another operation runs or when
  the repository has no remote. If it fails (offline, sign-in needed), one
  "Automatic fetch failed" toast offers **Retry** (an ordinary fetch, which
  may ask for credentials) and **Dismiss**; later failures stay quiet until a
  fetch succeeds again. Controlled by the `auto_fetch` and
  `auto_fetch_interval` [saved settings](#saved-settings).
- **Pull** — brings the upstream's new commits into the checked-out branch.
  Needs a branch with an upstream. Your `pull.rebase` / `pull.ff` git
  settings decide how; when you set neither, Cherry Git only fast-forwards,
  and if both sides have new commits a toast offers **Merge** or **Rebase**.
  With uncommitted changes a dialog first asks to stash them during the pull
  (they are restored afterwards). Progress toast with Cancel. Shows a badge
  with the number of upstream commits not yet pulled (hidden when there are
  none or no upstream); the count reflects the last fetch.
- **Push** — pushes the checked-out branch. Shows a badge with the number of
  commits to push: those ahead of the upstream or, for a branch without an
  upstream (for example right after adding a remote), the commits no
  remote-tracking branch has yet. Hidden when there is nothing to push or no
  remote.
- **Push / Pull badges** — a count badge pops in when it appears and pops out
  when it is cleared; a badge already shown does not pop again, and its
  number counts up or down to the new value. Without an upstream, the branch is pushed under the same name
  to the push remote (`branch.<name>.pushRemote`, then `remote.pushDefault`,
  then the branch's remote, then `origin`, then the only remote) and becomes
  the upstream. If the remote has commits you don't have, a toast offers
  **Pull** or **Force push…**; force pushing asks for confirmation and uses
  `--force-with-lease --force-if-includes`, so it stops instead of
  overwriting commits you have not fetched and integrated. Progress toast
  with Cancel.
- **Push to…** (the arrow beside Push, or **Repository → Push to…**) — pushes
  the checked-out branch to a remote branch you choose. The dialog proposes
  the destination Push would use.
  - Pick the **remote**, then pick an existing **remote branch** from the list
    or type a name. Typing filters the list; Up/Down and Return pick from it.
    A line below says whether the push updates a branch or creates one.
  - If the remote branch doesn't exist, Cherry Git names it and asks whether
    to create it. **Cancel** pushes nothing and returns to the dialog with
    your entries kept. Which branches exist is known as of the last fetch.
  - Names git doesn't allow, and names that clash with an existing branch
    (`a` and `a/b` can't both exist), are explained and can't be pushed.
  - **Track this remote branch** makes it the upstream, used by later pushes
    and pulls. It starts checked only when the branch tracks nothing, and is
    hidden when the branch already tracks the destination.
  - If the remote branch has commits yours lacks, a toast offers **Force
    push…** to that branch (confirmed, with the same safeguards as above),
    and **Pull** only when it is the upstream.
  - A [branch profile](#branch-profiles) that asks before pushing also asks
    when it belongs to the branch name you push to.
  - Available when Push is: it needs a checked-out branch and a remote.
- **Branch** — opens the New branch dialog: a name (checked while you type:
  git's naming rules, and no existing local branch of that name), a starting
  point (the checked-out commit by default, any local or remote branch, or
  the commit selected in the history), and **Switch to the new branch** (on
  by default).
- **Merge** — opens a dialog to pick the branch to merge into the checked-out
  one and how: fast-forward if possible (default), always create a merge
  commit, fast-forward only, or squash (stages the changes without
  committing, so you can commit them as one).
- **Rebase** — opens a dialog to pick the branch to rebase the checked-out
  branch onto, with **Stash my changes and restore them afterwards**.
  With uncommitted changes, both Merge and Rebase warn and only continue once
  you agree to stash them around the operation (git `--autostash`).
- **Stash** — opens a dialog with an optional message and **Include N
  untracked files** (on by default; shown when there are untracked files).
  Needs uncommitted changes.
- **Pop** — applies and removes the latest stash. Needs a stash. If applying
  conflicts, git keeps the stash and the conflict resolver opens; once all
  files are resolved Cherry Git finishes the pop (the changes stay
  unstaged, as after a clean pop, and the stash is removed). To apply,
  pop, or delete another stash, use the [Stashes](#sidebar) section.
- **Filter field** — "Filter commits, authors, SHAs". You can type in it, but
  it does not filter anything yet. The shortcut hint shows ⌘K on macOS and
  Ctrl+K elsewhere; the shortcut itself is not wired yet.
- **Terminal** and **Agent** toggles — outlined buttons that switch between
  on (accent colored) and off, and show or hide the
  [terminal panel](#bottom-panel-terminal) and the [agent](#inspector). Both
  start off, so the panels open only when you ask for them. The state lasts
  for the session only.

All buttons can be reached with Tab and pressed with Space or Enter. When the
window is narrower than 1180px, buttons show icons only (their names remain
available to screen readers).

### Branch menu

Clicking the branch selector opens a menu under it (fading in):

- **Search field** at the top, focused when the menu opens. Typing shows only
  branches whose name contains the text (case does not matter).
- **Local branches** — the checked-out branch has a check mark. Branches
  ahead of or behind their upstream show `↑n` / `↓n`.
- **Remote branches** — remote-tracking branches (e.g. `origin/develop`),
  with a cloud icon.
- "No matching branches" when the search matches nothing, "No branches yet"
  in a repository without branches.

Keyboard: type to search, Up/Down to move between branches (section titles
are skipped), Return to switch to the highlighted branch (or the first one),
Escape to close. Clicking outside closes the menu.

Picking a branch switches to it:

- A **local branch** is checked out. Picking the checked-out branch does
  nothing.
- A **remote branch** switches to the local branch of the same name if there
  is one (`origin/main` → `main`); otherwise a local branch tracking the
  remote one is created and checked out.
- With **uncommitted changes**, a dialog asks what to do first:
  - **Cancel** — nothing changes.
  - **Switch** — switch and keep the changes in the working tree. Only
    offered when none of the changed files is also changed on the target
    branch; otherwise the dialog lists those files (up to five, then "and
    n more") and explains that they would be overwritten.
  - **Stash & switch** — stash all changes, including untracked files (as
    "Before switching to <branch>"), then switch. The stash is not applied
    again automatically; use the stash list.
  Escape or a click outside the dialog cancels; Enter picks Stash & switch.
  The operation dialogs ([toolbar](#toolbar)) work the same way: Escape or a
  click outside cancels, Enter confirms.

The result is shown as a [toast](#notifications-toasts), and the repository
is reloaded so the sidebar, history, toolbar, and status bar show the new
branch. The history scrolls to the selected row (the new branch's commit, or
the uncommitted changes) when it is out of view.

### Credentials

When git or ssh needs something to reach a remote, Cherry Git asks in a
dialog instead of a terminal: a user name, a password or access token
(hidden while typed), the passphrase of an SSH key, or whether to trust an
SSH host seen for the first time (with the fingerprint ssh shows). The
prompt text from git or ssh is shown as is. Cancel (or no answer within 5
minutes) makes git report a failed sign-in, shown as a toast with Retry.

Your credential helper (macOS Keychain, Git Credential Manager, libsecret)
and ssh-agent are used first, so most remotes never ask; credentials
entered in the dialog are offered to the credential helper as git normally
does. Cherry Git never stores or logs them.

How it works: network git commands run with Cherry Git itself as
`GIT_ASKPASS` / `SSH_ASKPASS`; that helper forwards the question to the
running app over a local connection protected by a random secret.

### Unfinished operations and conflicts

While a merge, rebase, cherry-pick, revert, or stash apply is unfinished —
usually because files conflict — a banner slides open under the toolbar:
"Merge in progress" (or "Rebase in progress (commit 2 of 5)" …), how many
files still conflict, and the ways forward:

- **Resolve conflicts** opens the conflict resolver.
- **Continue** (once no file conflicts) finishes the operation: commits the
  merge or applies the rebase's next commit (which may conflict again; the
  resolver then reopens). A rebase commit whose changes the resolution
  dropped entirely is skipped.
- **Abort** asks for confirmation, then returns the repository to where it
  was before (resolutions are lost).

The banner also appears for operations started outside Cherry Git (for
example in the terminal) and closes when they end.

#### Conflict resolver

The resolver takes the place of the history. The conflicted files are listed
at the reading start, each marked resolved or conflicted (icon and text) with
how it conflicts. The selected file shows:

- **Content conflicts**: one card per conflict with the **Current** side (the
  checked-out branch; during a rebase, the branch rebased onto) and the
  **Incoming** side next to each other, and buttons to keep Current,
  Incoming, or both in either order. **All current** / **All incoming**
  choose for every conflict. Below, the **Result** editor shows the file
  with the choices applied (undecided conflicts keep their markers). You can
  edit the result by hand; the conflict buttons are then locked until
  **Reset to choices**. A warning shows while the result still contains
  conflict markers. **Mark resolved** saves the result and stages the file
  (`git add`).
- **Deleted on one side, changed on the other**: keep the changed version or
  delete the file.
- **Binary files, files over 2 MB, or not UTF-8 text**: keep the current or
  the incoming version.

After a file is resolved the next conflicted one opens. **Continue** and
**Abort** work as in the banner; **Back to history** hides the resolver
(the operation stays unfinished). Code and paths stay left to right in
right-to-left languages.

### Notifications (toasts)

Short notifications appear in the bottom-right corner (bottom-left in
right-to-left languages), above the status bar, newest at the bottom. They
slide and fade in and out. A toast can have a header, a body, an icon, and
buttons; the texts always say what happened, so status is not shown by color
alone.

- Toasts **without buttons** have a close button (×). Informational ones
  (such as "Switched to develop") also close on their own after 5 seconds;
  hovering over one keeps it open.
- Toasts **with buttons** stay until you pick one. When switching fails,
  the toast offers **Retry** (checks your changes again and retries) and
  **Dismiss**. Failed fetches, pulls, and pushes offer Retry too; a diverged
  pull offers Merge / Rebase; a rejected push offers Pull / Force push.
- Fetch, Pull, and Push show a progress toast with **Cancel** while they
  run; it closes when they finish.
- At most four toasts show at once; older ones without buttons make room.

### Status bar

The 26px bar at the bottom of the window summarizes the state of the open
repository. Without one, only the keyboard hints and agent status are shown.

- **Branch** — the checked-out branch (matching the toolbar).
- **Ahead / behind** — commits to push and to pull, shown as `↑1 ↓0`,
  matching the toolbar's Push and Pull badges: ahead of and behind the
  upstream branch (behind as of the last fetch) or, for a branch without an
  upstream, the commits no remote has yet and `↓0`.
- **Changes** — number of changed files (including untracked files) and how
  many are staged, e.g. "3 changes · 2 staged".
- **Size** — disk space used by the repository's history: the `.git` folder
  (for a linked worktree, the shared repository folder; for a submodule, the
  folder its `.git` file points to), e.g. "Size 42 MB".
- **Directory** — disk space used by the whole repository folder, including
  `.git`, untracked files, build output, and installed dependencies, e.g.
  "Directory 1.3 GB".

  Both sizes use B, KB, MB, GB, TB, or PB (powers of 1024), with one decimal
  below 10. They are measured in the background on a thread of their own, so
  the window stays responsive even for folders with many files: when a
  repository opens, after reloads (commit, pull, branch switch, …; at most
  about once a minute), and every 5 minutes while it is open. While first
  measured a size shows "…" (dimmed, brightening when known); later measurements keep the old value
  until the new one is ready. A size that cannot be measured shows "—".
  Opening another repository or turning a size off stops a running
  measurement. Sizes are file lengths summed without following symbolic
  links; folders that cannot be read are skipped, so the sizes may differ
  slightly from `du`. Each size can be hidden in the settings
  (**Status bar**); a hidden size is not measured at all.
- **Keyboard hints** — "⌘J terminal · ⌘I agent · ↑↓ navigate" on macOS, with
  Ctrl instead of ⌘ elsewhere. ⌘J toggles the [terminal](#bottom-panel-terminal),
  ⌘I opens the [agent chat](#agent-chat), and the arrow keys move through the
  [history](#history-view) once it has the focus. In narrow windows the hint is shortened with an ellipsis.
- **Agent status** — a dot plus "Agent ready" (green dot) or
  "Agent unavailable" (gray dot); the text always states the status.

Each item has a screen-reader label (e.g. "1 ahead, 0 behind",
"Repository size: 42 MB", "Directory size: calculating").

## Main window body

Between the toolbar and the status bar, the window has three parts, from
left to right: the **sidebar**, the **main content** (with an optional
**bottom panel**), and the **inspector**.

The sidebar, the history, and the commit details show the open
[repository](#repositories). Without one, the [Welcome screen](#welcome-screen)
replaces the main content and the inspector. The [terminal](#bottom-panel-terminal)
is a real shell in the open repository, and the [agent chat](#agent-chat)
talks to your AI agent about it.

When the inspector or the bottom panel is shown or hidden, it slides in or
out from its window edge (about 220ms) while the history widens or narrows
to make room. In right-to-left languages the inspector slides from the left.

Pane widths adapt to the window: the sidebar is 244px wide (208px when the
window is narrower than 1180px), and the inspector takes 35% of the window
width, between 320px and 430px. The history gets the rest. This keeps the
window usable down to its 900px minimum width.

### Resizable panes

Every border between panes in the body can be dragged to resize them:

| Splitter | Resizes | Limits |
| --- | --- | --- |
| Sidebar ⎮ history | Sidebar width | 180–420px |
| History ⎮ inspector | Inspector width | at least 320px, up to the history's minimum width |
| History / terminal | Terminal panel height | at least 100px |
| Commit details / agent (Stacked layout only) | Agent height | at least 120px for each pane |

- The pointer turns into a resize cursor over a splitter, and the border is
  highlighted while hovering or dragging.
- The history always keeps at least 320px of width and 140px of height; when
  the window shrinks, dragged panes shrink too to make room for it.
- **Double-click** a splitter to restore the default size. For the sidebar
  and the inspector this also brings back the automatic, window-dependent
  widths described above.
- **Keyboard:** with a splitter focused (Tab), the arrow keys move it by
  16px. Screen readers see each splitter as a slider ("Resize sidebar",
  "Resize inspector", "Resize terminal panel", "Resize agent panel") whose
  value is the pane size; increasing it grows the pane.
- Panels keep their size when they are closed and reopened (the terminal,
  the inspector, the agent, and the Changes screen's file list). In the
  Stacked layout the agent keeps its share of the column as the window
  height changes.
- **Remembered between sessions:** the sidebar and inspector widths, the
  terminal height, the agent's share of the Stacked inspector, and the
  Changes file list width are saved in the settings file (`[panels]`) when
  a drag ends, an arrow key moves a splitter, or a splitter is reset. A
  panel that was never resized, or was reset with a double-click, keeps its
  automatic size and nothing is saved for it. Saved sizes still give way to
  the history's minimum size in a smaller window. Clicking a splitter
  without dragging does not change or save anything.

### Sidebar

- **Repository card** — the repository's [icon](#repository-icon) (or an
  initials tile when it has none), repository name, and path. Click it
  (or focus it and press Space or Enter) to open the
  [repository menu](#repository-menu). Without a repository it reads
  "No repository · Open a repository to start"; while a repository is being
  opened its path line reads "Opening…".
- **Error note** — when a repository cannot be opened, a note under the card
  says why (Git not found, folder not found, not a Git repository, or another
  failure) with the folder path.
- **Workspace** — **Dashboard**, **Readme** (only when the repository has a
  README; see [Readme view](#readme-view)), **Changes** (with the number of
  changed files, hidden when there are none), and **History**. Click one (or focus
  it and use its default action) to show that screen in the main content;
  the screen shown is highlighted. They cross-fade (160 ms). History is shown when the app
  starts; the choice is kept when another repository opens.
- **Files** — below the workspace entries; shows the
  [file tree](#file-tree) in place of the sections. It is not a screen: the
  main content keeps what it shows. While the tree is shown only **Files**
  is highlighted; picking another entry shows its screen and the sections
  again.
- **Sections** — Branches, Remotes, Tags, Stashes, Submodules, and
  Worktrees, each with an item count; sections with no items are not shown,
  except Remotes in a repository with no remotes (see below).
  Expanded sections list their items with an icon for the kind of object
  (check mark for the checked-out branch, branch, cloud, tag, …) and short
  details: rounded ahead / behind pills for local branches out of sync with
  their upstream (a green `↑ 2` pill for commits to push, an amber `↓ 3`
  pill for commits to pull; each only when its count is above zero, so a
  branch level with its upstream, or without one, shows nothing; the
  pills grow and fade in or out as the counts change), the size of the
  uncommitted changes on the checked-out branch (see below), the date for
  tags,
  how long ago a stash was made ("5 min ago", "3 hours ago", "2 days
  ago"), the recorded commit for submodules, and the branch for
  worktrees. Click a section header (or use its accessibility default
  action) to collapse or expand it: the items slide open or closed and the
  chevron turns (180 ms). Branches start expanded and the others
  collapsed (Remotes starts expanded while the repository has no remotes);
  the choice is kept while the app runs, including when another
  repository is opened, but is not saved between launches. Pull requests
  need a hosting service and are not listed yet.
- **Worktrees** — right-click a linked worktree (or use the platform's
  context-menu gesture) for **Delete worktree…**. It asks to confirm
  ("Delete worktree <path>?"), then runs `git worktree remove`, which
  deletes the worktree's folder and git's record of it; its commits and
  branches stay in the repository. Git refuses, and a toast says so, when
  the worktree has uncommitted changes or untracked files or is locked, so
  no uncommitted work is lost (nothing is forced). A worktree whose folder
  was already deleted is simply forgotten. The item is disabled for the
  worktree that is the open repository. A toast reports the result, and the
  sidebar refreshes.
- **No remotes** — in a repository with no configured remote, the Remotes
  section (count 0) says that no remotes are set up and offers an
  **Add remote…** link (keyboard focusable) that opens the **Add remote**
  dialog:
  - **Name** — `origin` unless the repository already has a remote with
    that name. It follows git's branch-name rules (no spaces, `~ ^ : ? * [
    \`, leading `-` or `.`, `..`, …) and must not match an existing remote.
  - **URL** — any URL, `user@host:path` address, or local path git accepts;
    surrounding spaces are trimmed. A leading `-` or control characters are
    refused. Focus starts here.
  - Problems are shown under the fields as you type; **Add remote** (or
    Enter) is enabled once both fields are usable, and **Cancel** or Escape
    closes the dialog.

  Adding runs `git remote add` (it does not fetch) in the background. A
  toast confirms ("Added remote origin. Fetch to get its branches.") or
  reports that git couldn't add it, and the sidebar refreshes. The URL is
  never written to the log, since it may contain credentials.
- **Branches** — when a repository opens, the checked-out branch (marked
  with a check icon) is highlighted. Click a local or remote branch (or use
  its accessibility default action) to select it: the branch is
  highlighted in place of the checked-out branch (which keeps its check
  icon), and its tip commit is selected in the history, scrolled into view,
  and shown in the inspector. Selecting another history row, or opening a
  repository, returns the highlight to the checked-out branch. A branch
  whose tip is not in the loaded history is still highlighted, but the
  history selection stays.
- **Working-tree changes on the checked-out branch** — while the working
  tree has uncommitted changes, the checked-out branch's row shows their
  size before its ahead / behind pills: the number of changed files
  (including untracked ones), then lines added (green, `+128`) and deleted
  (red, `−34`) against the last commit, staged and unstaged together
  (every line of an untracked file counts as added; binary files add no
  lines; a zero line count is left out). Only the checked-out branch shows
  them: uncommitted changes belong to the working tree, not to a branch,
  and other branches have no working tree here (a detached HEAD has no
  branch row, so nothing shows). The stats follow files changed on disk,
  match the totals of the Changes screen, and grow in or fade out (200 ms)
  as the tree turns dirty or clean. Screen readers hear "Uncommitted
  changes: 5 files, 128 lines added, 34 lines deleted" with the row.
- **Branch folders** — with **Sidebar → Branch layout** set to **Folders**
  in [Settings](#settings), local branch names are split at each `/` into
  nested folders: `feature/help` is listed as **help** inside a
  **feature** folder, and `feature/ui/menu` as **menu** inside
  **feature → ui**. At each level folders come first (alphabetically), then
  the branches. Each folder shows a chevron, a folder icon, and how many
  branches it holds (including subfolders); the Branches header counts
  branches, not folders. Click a folder (or use its accessibility default
  action) to open or close it; its contents slide in and out (180 ms).
  Folders start closed, except those holding the checked-out branch, which
  are open when a repository opens; the open folders are kept while the
  same repository is reloaded. Folders exist only in the sidebar: nothing
  is stored and no git ref changes. Branches inside folders are selected,
  checked out, and merged exactly like in the flat list, and folders have
  no context menu. **Flat** (the default) lists every branch by its full
  name.
- **Remote branch folders** — the same **Branch layout** setting groups the
  Remotes section: each remote is the outermost folder, and the rest of the
  name is split at each `/` like local branches (`origin/feature/help` is
  listed as **help** inside **origin → feature**). Folders open, close,
  count, and animate as under Branches. Remote folders start closed (also
  when another repository opens) and stay as you left them while the same
  repository is reloaded. Remote branches inside folders are selected
  exactly like in the flat list.
- **Remote branch context menu** — right-click a remote-tracking branch
  under Remotes (not a remote or folder row) for its menu.

  **Checkout** switches to the local branch of the same name (`develop` for
  `origin/develop`), creating one that tracks the remote branch if there is
  none yet. An existing local branch is checked out as it is, without
  pulling. This takes the same path as [switching branches](#branch-menu),
  including the Uncommitted changes dialog, the notification, and the
  reload. Nothing happens when that local branch is already checked out.

  **Delete _branch_…** (after a separator) deletes the branch on the
  remote. It asks first ("Delete origin/_branch_ on the remote?"), noting that the
  branch disappears for everyone using the remote while local branches,
  including ones that track it, are kept. Confirming runs
  `git push <remote> --delete` in the background with a cancellable
  progress notification, asking for credentials when needed; a failure
  (for example a protected or default branch the server refuses) offers
  Retry. The name is split into remote and branch using the configured
  remotes, the longest matching remote name winning, so remotes whose names
  contain `/` work. Nothing happens while another operation runs.
- **Branch context menu** — right-click a local branch under Branches (or
  use the platform's context-menu gesture) and choose **Checkout** to switch
  to it. This takes the same path as [switching branches](#branch-menu):
  with no uncommitted changes the switch starts at once; otherwise the
  Uncommitted changes dialog offers to cancel, bring the changes along
  (when git allows it), or stash them first. The outcome is shown as a
  notification and the repository is reloaded. Checkout is disabled for the
  checked-out branch.

  The same menu offers **Merge _branch_ into _current_** (for example
  "Merge feature/login into main"), naming both branches so it is clear
  which one receives the commits. It merges the clicked branch into the
  checked-out branch at once, without the Merge dialog, the default way:
  fast-forward when possible, otherwise a merge commit. Uncommitted changes
  are not stashed; if git refuses because of them, the failure is shown as
  a notification. Conflicts open the conflict resolver, and the outcome is
  shown as a notification. Merging the other way (the checked-out branch
  into the clicked one) is not offered, since git merges only into the
  checked-out branch. The item is disabled for the checked-out branch,
  with a detached `HEAD` (it then reads "Merge _branch_ into the current
  branch"), and does nothing while another operation runs or a merge or
  rebase is unfinished.

  On the checked-out branch only, the menu also offers **Reveal in Finder**
  (macOS) or **Reveal in Explorer** (Windows and Linux), which opens the
  repository's working directory (its top-level folder) in the system file
  manager: Finder via `open` on macOS, File Explorer via `explorer` on
  Windows, and the desktop's default file manager via `xdg-open` on Linux.
  The folder opens in a new file-manager window without leaving Cherry Git;
  if the file manager cannot be started, a notification says so.

  **Delete _branch_…** (after a separator) deletes the clicked local
  branch. It asks first ("Delete branch _name_?"). When the branch tracks a
  branch on a remote that still exists, the dialog also shows an unchecked
  **Also delete _remote_/_branch_ on the remote** checkbox. Confirming runs
  `git branch -d`, which deletes only a branch whose commits are merged
  (into its upstream or the checked-out branch). If git refuses because
  the branch has unmerged commits, a second dialog ("Branch _name_ isn't
  fully merged") warns that they are lost and offers **Delete anyway**
  (`git branch -D`); cancelling keeps the branch. After the local branch is
  gone, a checked remote branch is deleted with `git push <remote> --delete`
  in the background, with a cancellable progress notification, asking for
  credentials when needed; a failure offers Retry (deleting a remote branch
  that is already gone counts as done). Each step's outcome is shown as a
  notification and the repository is reloaded. The item is disabled for the
  checked-out branch, does nothing while another operation runs, and git
  refuses a branch checked out in another worktree (shown as a failure).
- **Tags** — click a tag (or use its accessibility default action) to
  select it: the tag is highlighted in place of the checked-out branch, and
  the commit it points at is selected in the history, scrolled into view,
  and shown in the inspector. Selecting another history row, or opening a
  repository, clears the tag selection. A tag whose commit is not in the
  loaded history is still highlighted, but the history selection stays.
- **Stashes** — click a stash (or use its accessibility default action) to
  show it in the [inspector](#inspector), like a commit: the stash is
  highlighted in place of the checked-out branch and the history selection
  is cleared, since stashes are not history rows. Selecting a history row,
  or a branch or tag, ends it; so does opening a repository. Right-click a
  stash for:
  - **Apply stash** — applies its changes and keeps the stash.
  - **Pop stash** — applies its changes and removes the stash.
  - **Delete stash…** — asks first ("Delete stash "…"?"), then removes the
    stash without applying it. This can't be undone.

  These act on the stash you picked, not only the latest one; Cherry Git
  finds it by its commit id, so stashes added or removed meanwhile do not
  change which one is used (a stash that no longer exists is reported as a
  failure). Applying keeps the changes unstaged, as git does by default. If
  applying conflicts, git keeps the stash and the conflict resolver opens;
  once all files are resolved, a pop removes that stash (an apply keeps
  it). The outcome is shown as a notification and the repository is
  reloaded. Nothing happens while another operation runs.
- **Tag folders** — tags can be organized into nested folders shared with
  everyone who clones the repository (see
  [Repository settings](#repository-settings)). Right-click the **Tags**
  header and choose **Create Folder…**; if repository settings are off,
  Cherry Git first explains that the folders are kept in a committed
  `.gitconfig` and offers to turn them on. The folder dialog asks for a
  name (checked as you type: no `/ " \`, no leading or trailing spaces,
  at most 100 characters, unique among its siblings) and an optional
  pattern such as `v2026.*` (`*` any characters, `?` one, `[a-z]`,
  `{a,b}`, `{1..9}`). Folders are listed first, then the tags in no folder;
  each folder shows a chevron, a folder icon, and how many tags it holds
  (including subfolders). Click a folder to open or close it; its contents
  slide in and out (180 ms) and folders start closed. Drag a tag or a
  folder onto a folder to move it there, or onto the **Tags** header to
  move it to the top; a bubble follows the pointer and the folder under it
  is highlighted. Right-click a folder for **New Subfolder…**, **Rename
  Folder…**, **Set Pattern…**, **Move To** (any folder or **Top Level**;
  the keyboard alternative to dragging), **Clean Up Missing Tags**, and
  **Delete Folder**; right-click a tag for **Move To**. A tag shows in the
  folder it was put in; otherwise in the deepest folder whose pattern
  matches it; otherwise at the top. Deleting a folder moves its tags and
  subfolders to its parent and never deletes a git tag. Folders may name
  tags this clone does not have (another clone may have them); those are
  not shown, and **Clean Up Missing Tags** forgets them. Every change
  rewrites only the folder sections of `.gitconfig` and stages the file.
- **Bookmarks** — commits bookmarked from a history row's context menu,
  oldest first, each with its name and short SHA (the section is shown
  only when there are bookmarks and starts collapsed). Click a bookmark to
  select its commit in the history and scroll to it; if the commit is not
  in the loaded history (or no longer exists) a toast says so. Right-click
  a bookmark for **Remove bookmark**. Bookmarks belong to the repository
  folder and are kept by Cherry Git, not in git, so they are not shared
  with other clones.
- **Repository card menu** — right-click the repository card for
  **Repository Settings…**.
- **Footer** — time since the repository last fetched ("Synced 5 min ago",
  "Synced 3 hours ago", "Synced 2 days ago", or "Never synced"; based on
  `FETCH_HEAD`). Settings open from the gear in the [title bar](#title-bar).

The section list scrolls when it does not fit.

### History view

A table of commits, newest first, with columns **Graph**, **Description**,
**Author**, **Date**, and **Commit** (abbreviated SHA), plus an optional
**Branch / Tag** column before Graph (hidden by default).

- **Branch / Tag column** — shows the branch or tag each commit belongs to.
  - Turn it on from the column headers' context menu (its first item).
  - A commit with branches or tags owns itself. Any other commit belongs to
    the branch of its nearest child (the highest row) that has it as first
    parent, so a branch's label runs down its first-parent line. A merge's
    second parent keeps its own branch.
  - Rows are grouped: the label is shown only on the top row of each run of
    consecutive rows with the same owner. Rows that nothing owns (such as the
    uncommitted changes) stay empty.
  - The label is the owner's first reference: the checked-out branch, then
    local branches, remote branches, and tags. Other references on the same
    commit are counted in a "+N" chip, and hovering the cell shows them all
    in a tooltip. Screen readers read "Branch or tag: …" with every name.
  - While the Graph column is shown, a line in the branch's lane color joins
    the label to the commit's node. Hiding Graph removes the line.
  - Description keeps its reference badges as well.

- **Commit graph** — each branch line has its own color; lines curve where
  branches split and merge. Ordinary commits are solid dots; merge commits
  and the uncommitted changes are rings. The uncommitted changes row has a
  dashed line to its parent.
- **Driver View** — off by default; turn it on or off from the last item of
  the column headers' right-click menu (after a divider). Each commit's node
  in the graph then shows its author's profile photo, or their initials on a
  colored avatar when there is no photo, filling a larger round node
  (22px, its edge ringed 2px in the same color as the branch line) so authors are easy to follow
  down the graph. The uncommitted changes row keeps its ring. Switching
  cross-fades between dots and avatars. The choice lasts for the session.
  In right-to-left languages the graph is mirrored but photos and initials
  are not.
- **Idle train** — on by default; turn it off in Settings → Display →
  History. When Cherry Git is in view but not in use (another app is
  focused, the window isn't minimized or fully covered, and the history is
  shown with its Graph column) for two minutes since the last
  interaction — focusing the window, moving the pointer over it, clicking,
  scrolling, or typing — or since the last train, a small steam train (an
  engine and three wagons in branch-line colors, puffing steam) drives in
  from below the visible rows, on a lane picked at random. It follows the
  graph's lines, curving through lane changes, up to the newest row; wherever
  its line splits on the way up (at a commit, or between two commits), it
  goes straight on or turns into the other branch with equal odds, so each
  trip takes a different route. It never turns into a branch that ends
  before the newest row. The list scrolls up along with it, and at the top the train drives off and
  disappears. Using the app during a trip doesn't stop it (it only restarts
  the two minutes). A trip ends early if the history's graph changes (for
  example after a refresh), the Graph column or the history is hidden, or
  the setting is turned off. **⌘⇧T** (Ctrl+Shift+T on Windows and Linux)
  starts a train right away while the history's graph is shown, whatever
  the idle time or the setting; it does nothing while a train is already on
  its way. Trains drive at a steady pace, faster on very
  long routes so a trip takes at most a minute. In right-to-left languages
  the train follows the mirrored graph. It is decorative and hidden from
  screen readers. Platforms that don't report the window being covered
  (some Linux and Windows setups) treat it as visible.
- **First row** — "Uncommitted changes · N files", in italics, when the
  working tree has changes.
- **Reference badges** — branches, the checked-out branch (check mark),
  remote branches (cloud), and tags (tag icon, amber) next to the message.
- **Author** — the author's profile photo (see
  [Author photos](#author-photos)), or a colored avatar with their initials,
  then the name.
- **Date** — the author date in local time (`YYYY-MM-DD HH:MM`).
- Click a row to select it and show it in the [inspector](#inspector). When
  a repository opens, the uncommitted changes are selected (or the
  checked-out commit when there are none), and the history scrolls to it if
  it is out of view (centering it). This also happens after
  [switching branches](#branch-menu), so the new branch's commit is in view.
  The selection is highlighted with an accent background and a bar on its
  left edge.
- **Context menu** — right-click a commit row (or use the platform's
  context-menu gesture) to open its menu. Opening the menu does not change
  the selection. Items, grouped by dividers:
  1. **Checkout**, **Branch…**, **Tag…**, **Bookmark…**
  2. **Merge…**, **Rebase…**, **Cherry Pick**, **Continue cherry pick**,
     **Abort cherry pick**
  3. **Reset <branch> to this commit**, **Reverse commit…**
  4. **Create Patch…**, **Archive…**, **Create worktree from this
     commit…**, **Compare against working directory**
  5. **Copy**, **Copy full SHA-1**, **Copy link to this commit**
  6. **AI: Add to context…**, **AI: Summarize commit…** (see
     [Agent chat](#agent-chat))
  - **Checkout** — checks out the commit directly (detached `HEAD`, like
    `git switch --detach <commit>`). It works like
    [picking a branch](#branch-menu): with no uncommitted changes the
    checkout starts at once; otherwise the Uncommitted changes dialog offers
    **Switch** (keep the changes, only when git allows it), **Stash &
    switch** (stashes as "Before switching to <short SHA>"), or Cancel. A
    toast reports "Switched to <short SHA>" (or the failure, with Try again),
    and the repository reloads. Choosing the commit already checked out
    (detached) does nothing; checking out the tip of a branch still detaches
    `HEAD` (pick the branch in the branch menu to switch to the branch).
  - **Branch…** — opens the [new branch](#toolbar) dialog with the commit
    picked as the starting point (the checked-out commit is listed as
    `HEAD`).
  - **Tag…** — asks for a tag name (checked as you type with git's rules;
    a name already used by a tag is refused), an optional message, and
    **Push the tag to the remote** (off by default; unavailable without a
    remote). Without a message the tag is lightweight; with one it is
    annotated. A pushed tag goes to the remote the checked-out branch
    pushes to (its push remote, `remote.pushDefault`, its upstream's remote,
    `origin`, or the only remote), with a progress toast and Cancel. If the
    remote already has a different tag of that name the tag stays local and
    a toast says so.
  - **Bookmark…** — asks for a bookmark name (prefilled with the commit's
    subject, or its current bookmark name; trimmed, at most 100
    characters, no control characters) and adds the commit to the
    sidebar's [Bookmarks](#sidebar) section. Bookmarking a commit again
    renames its bookmark. Bookmarks are kept by Cherry Git per repository
    (in `bookmarks.toml` in the per-user data folder), not in git.
  - **Merge…** / **Rebase…** — open the [merge or rebase](#toolbar) dialog
    with the commit listed first and picked (the branches follow, so
    another target can still be chosen). Merging offers the same modes
    and stash option as the toolbar's Merge. The result toast names the
    short SHA.
  - **Cherry Pick** — applies the commit on top of the checked-out branch
    (`git cherry-pick`; a merge commit is applied against its first
    parent). Conflicts open the [conflict resolver](#unfinished-operations-and-conflicts)
    and the unfinished-operation banner.
  - **Continue cherry pick** / **Abort cherry pick** — enabled only while a
    cherry-pick is unfinished; they do what the banner's Continue and
    Abort do (Abort asks first).
  - **Reset <branch> to this commit** — names the checked-out branch (or
    the short SHA when `HEAD` is detached) and asks how: **Soft** (keep all
    changes staged), **Mixed** (the default: keep changes, unstaged), or
    **Hard** (discard every change in the working tree and the index; the
    dialog warns, with the number of uncommitted changes). Runs
    `git reset --soft|--mixed|--hard <commit>`.
  - **Reverse commit…** — asks to confirm creating a new commit that undoes
    the commit (`git revert`; a merge commit is reverted against its first
    parent). **Only stage the changes; don't commit** stages the undo
    instead (`--no-commit`). Conflicts open the resolver.
  - **Create Patch…** — asks where to save (the native save dialog,
    proposing `<short SHA>-<subject>.patch`) and writes the commit as an
    email-style patch (`git format-patch`), which `git am` applies.
  - **Archive…** — asks where to save (proposing `<repository>-<short
    SHA>.zip`) and writes the commit's files (`git archive`): a file name
    ending in `.tar.gz` or `.tgz` gives a gzipped tarball, anything else a
    zip.
  - **Create worktree from this commit…** — asks where to put the new
    worktree (the native save dialog, opening in the folder that holds the
    repository and proposing `<repository>-<short SHA>`) and adds a linked
    worktree there with the commit checked out (`git worktree add --detach`;
    no branch is created or moved). The folder must be new or empty. A
    toast reports the result, and the worktree appears in the sidebar's
    Worktrees section.
  - **Compare against working directory** — shows, in the inspector, how
    the working directory differs from the commit (`git diff <commit>`,
    plus untracked files as added files): the commit's subject and author,
    "<short SHA> · compared with working directory", the changed files, and
    their diffs. The inspector's tab reads **Compare**, the history
    selection is cleared (the comparison is not a history row), and the
    commit actions (Explain, Review, …) are not offered. The comparison is
    read again when files change on disk; selecting a history row or a
    stash replaces it.
  - **Copy** copies the abbreviated SHA, as shown in the Commit column;
    **Copy full SHA-1** copies the full commit id. **Copy link to this
    commit** copies the address of the commit's page on the site hosting
    the repository's main remote (`origin`, or the first remote): GitHub
    and GitHub Enterprise (`…/commit/<id>`), GitLab (`…/-/commit/<id>`),
    Bitbucket (`…/commits/<id>`), Azure DevOps
    (`…/_git/<repository>/commit/<id>`), and other hosts using GitHub's
    layout (such as Gitea). HTTPS, SSH, and scp-like (`git@host:path`)
    remote addresses are understood; credentials in the address are never
    copied. The item is disabled when the main remote is a local path or
    there is no remote.
  - On the uncommitted changes row only **AI: Add to context…** is
    available (it has no commit id). Merge, Rebase, Cherry Pick, Reset, and
    Reverse are disabled while a merge, rebase, cherry-pick, revert, or
    stash apply is unfinished, and every commit action waits while another
    operation runs. Each one reports its result in a toast (with **Ask
    agent** on failures) and the repository reloads.
  - On Linux the copied text stays available to other applications only
    while Cherry Git is running (X11/Wayland clipboards are served by the
    application that copied).
- **Keyboard** — while the history is shown and no text field, terminal, or
  other control has the keyboard focus (for example right after startup, or
  after clicking a row), Up / Down Arrow select the previous / next row
  (scrolling it into view and showing it in the inspector), stopping at the
  first and last rows. ⌘C (Ctrl+C on Windows and Linux) copies the selected
  commit's abbreviated SHA, like **Copy** in the context menu (nothing is
  copied on the uncommitted changes row).
  Escape closes the commit details in the inspector (the selection stays,
  and the agent chat, when docked there, stays open); selecting a row again
  reopens them.
- The history lists all local branches, remote branches, and tags, newest
  first (topological order), up to 2,000 commits.
- In narrow windows the Author column is hidden first, then the Date column.
  While the Branch / Tag column is shown, they hide at widths 120px larger,
  so the Description column keeps room.
  Hiding depends only on the table width, so resizing a column never hides
  another one.
- **Resizable columns** — drag the borders between column headers to resize
  the Branch / Tag, Graph, Author, Date, and Commit columns; the Description column takes
  the remaining width and always keeps at least 120px. Each border resizes
  the column on the far side from Description (e.g. the Description | Author
  border resizes Author), so the border follows the pointer. Limits: Branch /
  Tag 60–280px (default 120px), Graph 40–280px, Author 64–320px, Date 56–220px, Commit 48–160px.
  - When the table gets too narrow for widened columns, they give back their
    extra width proportionally (never below their defaults) and get it back
    when there is room again.
  - Double-click a border to restore the column's default width; with a
    border focused (Tab), the arrow keys resize by 16px. Screen readers see
    each border as a slider ("Resize Graph column", …) whose value is the
    column width.
  - Mirrored in right-to-left languages. Column widths last for the session.
- **Show or hide columns** — right-click the column headers (or use the
  platform's context-menu gesture) to open a menu listing the column names.
  Shown columns have a check mark; choosing one hides or shows it. Branch /
  Tag (first, off by default), Graph, Author, Date, and Commit can be toggled; Description is always shown (it is
  listed but disabled) and takes the width freed by hidden columns. A hidden
  column has no resize border. Author and Date still hide in narrow windows
  even when checked. Choices last for the session.
- **Unpushed commits** — commits on the checked-out branch that **Push**
  would send (those ahead of the upstream or, for a branch without an
  upstream, those no remote-tracking branch has) have a faint amber tint
  and an amber up-arrow at the start of the description; screen readers
  hear "Not pushed yet". Nothing is marked when `HEAD` is detached or the
  repository has no remote. At most as many commits as the history loads
  are marked.
- **History filters** — buttons after the Description header narrow the
  history. One filter is on at a time: clicking a button turns its filter on
  (replacing another one) and clicking it again lists every commit. An
  active button shows a check mark in place of its icon and an accent fill.
  Space or Enter on a focused button toggles it too. The listed rows get
  their own graph. The selected and marked commits stay selected and marked
  when they are still listed; otherwise the first listed row is selected.
  Filters stay on while the repository refreshes and turn off when another
  repository opens. The buttons are left out when the Description column is
  too narrow for them.
  - **Current branch** (branch icon; shown whenever something is checked
    out) — lists the uncommitted changes and the commits reachable from the
    checked-out commit: the branch's own history, including the commits its
    merges brought in. Commits only on other branches, remote branches, or
    tags are hidden. Works with a detached `HEAD` too (the commits leading
    to it). Only the loaded history is searched.
  - **↑ N to push** (shown while there are commits to push; N matches the
    Push badge) — lists only the commits Push would send, without the
    uncommitted changes row.
  - When a filter leaves nothing to list, the history says so ("Every commit
    is pushed", or "No commits on this branch") and offers a **Show all
    commits** button.

### Dashboard view

Shown in place of the history when **Dashboard** is picked in the sidebar.
The entry can be hidden with **Settings → Display → Sidebar → Show
Dashboard**.
It summarizes the open repository as a grid of cards. The grid has three
columns in wide windows and falls back to two, then one, as the window
narrows. The repository is read in the background only while the Dashboard
is shown. Until the data arrives, every card shows a pulsing placeholder.

The statistics cover the commits reachable from `HEAD`, so they follow the
checked-out branch. Authors are merged using the repository's `.mailmap`.
At most the newest 50,000 commits are read; a note says so when older
commits are left out. A new commit or branch switch makes the data stale,
and it is read again the next time the Dashboard is shown. **Refresh**
reads it again right away. If the repository cannot be read, the screen
says so and offers **Try again**; it does not retry on its own.

- **Header** — the current branch and abbreviated `HEAD`, a range picker
  (**30 days**, **90 days**, **1 year** (default), **All**), and
  **Refresh**. Changing the range does not run git again.
- **Headline numbers** — commits, lines changed, active contributors, and
  days with commits in the range. Commits also show the change against the
  previous equal period (for example "↑ +20% vs previous 30 days"), with an
  arrow so the trend is not told by color alone. Commits and lines changed
  include a small trend line.
- **Activity**
  - **Commits over time:** an area chart with one point per day (30 days),
    per week (90 days, 1 year), or per month (long histories). Hover a
    point to see its date and commit count. Below it, bars show the lines
    added (up, green) and deleted (down, red) for each point.
  - **Contribution calendar:** the last 53 weeks, one square per day in
    five shades, with the longest and the current streak of days with
    commits. Hover a day for its date and commits.
  - **Repository:** age, first and last commit, contributors, local and
    remote branches, tags, files and their size, size of the Git database,
    working copy state (clean, changed, staged, untracked, conflicted),
    upstream ahead/behind, and stashes.
  - **When commits happen:** a weekday × hour punch card. Each dot's area
    follows the number of commits, counted in each author's local time.
  - **AI-assisted commits:** the share of commits whose author or a
    `Co-authored-by` trailer is a known AI agent (Claude, Codex, Gemini,
    Copilot, OpenCode, Qwen, Amp, Crush, Hermes, Kimi, Cline), with the
    commits per agent.
- **Contributors**
  - **Top contributors:** the eight authors with the most commits in the
    range, with their lines added and deleted. Also shows newcomers (first
    commit in the range) and commits applied by someone else (rebases,
    cherry-picks).
  - **Working hours:** commits per hour of the day, for everyone or for one
    author picked from a list, with the busiest hour.
  - **Weekends and time zones:** the share of weekend commits, and commits
    per UTC offset.
- **Code and files**
  - **Languages:** a donut of the current files by size. The six largest
    languages are named and the rest are grouped as "Other".
  - **Hotspots:** the files changed most often in the range.
  - **Churn:** the files with the most changed lines in the range.
  - **Changed together:** file pairs that changed together in at least
    three commits, with how strongly they are tied. Commits that change
    more than 20 files are ignored.
  - **Largest files:** the largest files in `HEAD`.
  - **Largest in history:** the largest file versions stored anywhere in
    the history, including deleted files.
  - **Storage health:** files unchanged for a year, files in Git LFS, and
    binary files of 512 KB or more that are not in LFS.
- **Branches and releases**
  - **Active branches:** the local branches with the newest commits, with
    their last author, age, and ↑ahead / ↓behind the default branch. The
    default branch is the remote's default, else `main` or `master`, else
    the current branch.
  - **Branch cleanup:** tabs for **Stale** (no commits for 90 days),
    **Merged** (fully merged into the default branch), **Gone** (upstream
    deleted), and **Local only** (never pushed).
  - **Releases:** the latest tag on `HEAD`, unreleased commits since it,
    tags in the range, the average time between tags, and the newest tags.
  - Clicking a branch or tag switches to the History and selects it, as in
    the sidebar. The Dashboard never changes branches.
- **Commit quality**
  - **Commit hygiene:** gauges for Conventional Commits, fixes among fixes
    and features, merge commits, and signed commits. Signatures are checked
    on the newest 500 commits only.
  - **Commit types:** a donut of Conventional Commit types.
  - **Commit size:** a histogram of changed lines per commit, with the
    median, subjects over 72 characters, reverts, and WIP / `fixup!` /
    `squash!` commits.
  - **Largest commits:** commits that changed more than 1,000 lines.
- **Code ownership** — measured only on request: **Analyze ownership** runs
  `git blame` on up to 5,000 text files of at most 512 KB, outside LFS. A
  progress bar counts the files done, and **Stop** cancels the run. The
  result shows:
  - the **bus factor**: the fewest people who own more than half of the
    lines, in red for 1 and amber for 2;
  - the top owners;
  - the main owner of each top-level folder.

  The result is dropped when `HEAD` changes.

The charts draw or grow in when they appear (300 ms) and animate to new
values. Hover highlights fade in 100 ms. Every chart has an accessible
summary. Text and cards mirror in right-to-left languages; time axes, the
calendar, and the punch card keep time running left to right.

### Readme view

Shown in place of the history when **Readme** is picked in the sidebar.
The **Readme** entry appears right below **Dashboard** when the open
repository has a `README.md` file at the top of its working tree; the
name is matched in any case (`readme.md`, `ReadMe.MD`, …). On a
case-sensitive file system with several spellings, `README.md` is
preferred. Only a regular file inside the repository counts (a folder named
`readme.md`, or a link pointing outside the repository, is ignored). The
entry can be hidden with **Settings → Display → Sidebar → Show Readme**.

The screen shows the file name and the README as formatted text in a
centered column (at most 860 px wide) that scrolls:

- headings (levels 1 and 2 are underlined), paragraphs, bulleted and
  numbered lists (nested lists are indented), task lists (☐ / ☑), block
  quotes (with a bar at the reading start), fenced and indented code blocks
  (monospace, scrolling sideways, never mirrored), horizontal rules, and
  tables (equal-width columns, bold header row);
- inline **bold**, *italic*, ~~strikethrough~~, `code`, and links.

The text can be selected and copied. Clicking an `http` or `https` link
opens it in the default web browser; other links (relative paths, anchors,
`file:`, `mailto:`, scripts) are shown as plain text and do nothing. If the
browser cannot be started, a notification says so. Images show their
alternative text; HTML in the README is reduced to its text (`<br>` keeps
the line break). A README larger than 512 KB is cut, and a note says only
its beginning is shown.

The README is read in the background each time the screen is shown and
whenever the repository is read again while it is shown, so edits appear.
While it is read the first time the screen says "Loading README…"; if it
cannot be read it says so and offers **Try again**. When the README is
deleted (or the setting is turned off) while the screen is shown, the
Dashboard is shown instead. The screen fades in and out like the other
screens (160 ms).

### File tree

Picking **Files** in the sidebar shows the file tree in the sidebar, below
the workspace entries and in place of the sections (Branches, Remotes,
Tags, …); the two cross-fade (160 ms). The main content keeps showing its
screen. Picking **Files** again, or the close button in the tree's header,
shows the sections again. The **Files** entry can be hidden with
**Settings → Display → Sidebar → Show Files**. The tree stays shown when another repository
opens. It lists every file of the working tree: tracked files and
untracked files that are not ignored (`git ls-files --cached --others
--exclude-standard`). Deleted files with uncommitted changes stay listed.
Folders come first, then files, each sorted by name ignoring case. The
tree scrolls on its own. Its header shows the number of files and of
changed files, a refresh button, and a close button.

- **Changed files** — a file with uncommitted changes shows a status letter
  in its color: A added, M modified, D deleted, R renamed, U untracked, !
  conflicted (the letter, not just the color, tells them apart, and screen
  readers read the status). A folder with changes inside shows a dot and
  how many changed files it holds.
- **Opening folders** — click a folder (or press Right / Left with it
  selected) to open or close it; the chevron turns and the rows slide open
  or closed (`Theme.disclosure-duration`). Left on a file selects its
  folder. Open folders are kept while the list refreshes, and reset when
  another repository opens.
- **Keyboard** — Up and Down move the selection (the list scrolls to keep
  it in view); Return opens the selected file or toggles the folder.
- **Opening files** — double-click a file (or press Return) to open it in
  the [quick editor](#quick-file-editor).
- **Context menu** — right-click a file or folder (or use the platform's
  context-menu gesture) for:
  - **Open** — opens a file in the quick editor; on a folder the item reads
    **Expand** or **Collapse**.
  - **Cut**, **Copy**, **Paste** — Cut and Copy remember the entry inside
    the app (not on the system clipboard); a cut entry is drawn dimmed.
    **Paste** (available once something is remembered) copies or moves it
    into the folder right-clicked, or into the folder holding the file
    right-clicked. A copy whose name is taken gets a free one ("notes
    copy.txt", then "notes copy 2.txt"); a folder is copied with everything
    in it, and links stay links. A cut entry moves once and is then
    forgotten; a copied one can be pasted again. Moving onto a name that is
    taken, or a folder into itself, is refused with a message. The folder
    pasted into opens and the pasted entry is selected.
  - **Copy Path** — puts the entry's full path on the clipboard, as the
    operating system writes it (for example `C:\repo\src\main.rs` on
    Windows).
  - **Copy Relative Path** — puts the entry's path from the repository root
    (`src/main.rs`, always with `/`) on the clipboard.
  - **Copy Remote File URL** — puts the web address of the file or folder
    on the remote branch that the checked-out branch tracks (for example
    `https://github.com/owner/repo/blob/main/src/main.rs`) on the clipboard.
    When the checked-out branch tracks no remote branch (or `HEAD` is
    detached), the branch picker below opens instead.
  - **Copy Remote File URL From…** — opens a dialog listing the remote
    branches; the one named like the checked-out branch (else `main` or
    `master`) is picked first. **Copy URL** copies the web address of the
    entry on the chosen branch.

    Web addresses follow each host's layout: GitHub and similar hosts
    (Gitea, Forgejo, self-hosted) `/blob/<branch>/<path>` (`/tree/` for
    folders), GitLab `/-/blob/` and `/-/tree/`, Bitbucket
    `/src/<branch>/<path>`, Azure DevOps `?path=/<path>&version=GB<branch>`.
    HTTPS, SSH, and `git@host:path` remote URLs work; credentials in the URL
    are never copied. Spaces and other unsafe characters are
    percent-encoded. The address is made from the branch name even if the
    file is not on that branch yet. Both items are disabled when the
    repository has no remote branches; a remote that is a local path, or
    that git can't read, shows a message instead.
  - **Open Changes ▸** (files only; needs a commit) — opens the
    [file view](#file-view) comparing two versions of the file:
    - **Open Changes with Previous Revision** — a file with uncommitted
      changes: its last commit against the file on disk; a clean file: its
      last commit against the version before it (following renames).
      Disabled for untracked and newly added files.
    - **Open Changes with Revision…** — picks one of the commits that
      changed the file (renames followed) and compares it with the file on
      disk. Disabled for untracked and newly added files.
    - **Open Changes with Branch/Tag…** — picks a local branch, remote
      branch, or tag and compares the file there with the file on disk.
  - **File History** — opens the [file view](#file-view) with the commits
    that changed the file (or anything inside the folder). Disabled for
    untracked and newly added files, and without commits.
  - **Open Timeline** (files only) — opens the file's history as a
    [timeline chart](#timeline).
  - **Open Remotely ▸** (needs a remote) — opens the web page of the file
    or folder in the browser, with the same web address rules as **Copy
    Remote File URL**:
    - **Open File on Remote** — on the remote branch the checked-out branch
      tracks; without one, the picker below opens.
    - **Open File on Remote From…** — picks a remote branch or a tag.
    - **Open File on Remote at Commit** — a permanent link to the
      checked-out commit (tag and commit links use `origin`, else the
      first remote). If no web address can be made, or the browser can't
      start, a message says so.
  - **Rename** — the name turns into a text field with the name selected.
    Enter renames, Escape or clicking elsewhere cancels. Names that are
    empty, contain `/` or `\`, are `.` or `..`, or are already taken in the
    folder are refused with a message under the tree, and the field stays
    open. Changing only the letter case is allowed.
  - **Delete…** — after a confirmation, moves the entry to the Trash
    (macOS, Linux) or the Recycle Bin (Windows), so it can be restored.
  - **Reveal in Finder** (macOS) / **Reveal in Explorer** (Windows, Linux)
    — shows the entry selected in the file manager. Linux has no common
    way to select an item, so the folder holding it opens instead.
  - **Discard changes…** — on a file with uncommitted changes (not a
    conflicted one), after a confirmation, throws away its unstaged
    changes, or deletes it when it is untracked, as in the Changes view.
  - **AI: Add to context** — on a file, pins it in the
    [agent chat](#agent-chat) and focuses the message box.
  - **AI: Explain changes** — on a changed file, starts a new agent chat
    with only that file pinned and asks the agent to explain its
    uncommitted changes.

  Every item selects the row it was chosen on. File changes run in the
  background, one at a time; the tree is then listed again and the Changes
  view, status bar, and counts follow. Editor tabs follow a renamed or
  moved file (unsaved changes included); a trashed file's tab closes unless
  it has unsaved changes. If the file system refuses a change (for example,
  no permission) a message says so.
- **Keyboard shortcuts** — with a row selected: F2 renames; Delete (or
  ⌘⌫ / Ctrl+Backspace) moves to the Trash; ⌘X / ⌘C / ⌘V (Ctrl on Windows
  and Linux) cut, copy, and paste.
- **Updates** — the files are listed in the background each time the tree
  is shown, and again while it is shown when files change on disk or the
  repository is read again. While they are listed the first time the tree
  says "Listing files…"; an empty repository says it has no files yet; if
  git fails the tree says so and offers **Try again**.

### File view

Opened from the file tree's context menu, the file view fades in (160 ms)
over the history and inspector, with a header holding **Back** (or
Escape), the file's name and path, and pill buttons to switch between the
**File history** and the **Timeline** of the same file (only the history for
folders). Picking a screen in the sidebar, or opening another repository,
closes it. While it is open it is read again whenever the repository is
(after a commit, a checkout, or edits on disk), keeping the selected commit.

- **Comparing** — "Open Changes" shows a diff of two versions with a
  **BEFORE** and an **AFTER** label (a commit's short id and subject, a
  branch or tag name, **Working file**, or **Nothing** for a file that did
  not exist yet; a renamed file's other path shows under the title). **Swap
  sides** shows the comparison the other way round. The diff follows the
  [diff options](#diff-options) (**Full file**, **Unified | Side by side**).
  Versions are compared inside the app (not with `git diff`), so git's diff
  settings such as `diff.algorithm` are not used; a slow comparison stops
  after half a second and shows the rest as one change. Equal versions say
  so; a version that is binary, over 2 MB, or not UTF-8 says it can't be
  shown.
- **File history** — a list of the commits that changed the file (renames
  followed, with "renamed from …" shown) or anything inside the folder,
  newest first, each with its short id, subject, author, date, how it
  changed the file (A, M, D, R letters), and lines added and removed. When
  the file (or something in the folder) has uncommitted changes, an
  **Uncommitted changes** row comes first. 500 commits are read at a time;
  **Load more** reads the next ones. Picking a row shows, for a file, one of
  three views (the choice is remembered):
  - **Diff** — what the commit changed in the file (for the uncommitted
    row: the last commit against the file on disk);
  - **File** — the whole file as of the commit, with line numbers;
  - **Blame** — who last changed each line as of the commit (`git blame`,
    so `blame.ignoreRevsFile` applies). The gutter names each run of lines
    with the commit's short id, author, and date, shaded from the oldest
    to the newest change of the file. Clicking a gutter selects that commit
    in the list. Lines not committed yet say so.

  For a folder the history lists, for the selected commit, the files it
  changed inside the folder; picking one shows its diff.
- <a id="timeline"></a>**Timeline** — the file's commits on a chart: one
  lane per author (the eight most active; the rest share an **Others**
  lane), a dot per commit sized by the lines it changed, and bars for
  lines added (+) and removed (−). **1 month**, **6 months**, **1 year**,
  and **All** set the period (remembered). Hovering or focusing a dot shows
  the commit's id, subject, author, date, and line counts; clicking it (or
  Enter) opens the commit in the file history. Left and Right move between
  dots. A **now** marker shows at the end while the file has uncommitted
  changes. The chart mirrors in right-to-left languages.
- **Picker** — "Open Changes with Revision…", "…with Branch/Tag…", and
  "Open File on Remote From…" open a dialog listing the file's commits, or
  the branches and tags under **Branches**, **Remote branches**, and
  **Tags** headings, with a filter field. Up and Down move the pick,
  Return confirms, Escape cancels.
- **States** — while reading, the view says so; if git fails it says so
  and offers **Try again**; a file with no commits, or a period without
  commits, says that.

#### Code editor engine

The quick editor, every diff, the file and blame views of the file history,
and the conflict resolver show code in the Monaco editor (the one in VS
Code), running in the operating system's web view. It is built into the app
and works offline. It is loaded in the background shortly after a repository
opens.

- Every view has syntax colors that follow the app theme, find (Cmd+F or
  Ctrl+F), and selection and copying across the whole text.
- While a dialog or menu covers code, a still picture of it shows behind. A
  notification over code makes the code area smaller instead.
- When two code areas are visible at once (for example, the Changes screen
  and the commit details), the smaller commit details use the simple view.
- The app uses its **simple view** when there is no web view: on Linux with
  Wayland, on Windows without WebView2, or when the editor does not load.
  Files with stray carriage returns also open in it, because Monaco would
  change them, as do files larger than 2 MB. The simple view has the limits
  marked below, and in diffs, files, and blames it shows the first 2,000
  characters of a line, followed by "…".
- Monaco's own find box, context menu, and "hidden lines" rows are in English when the app is in
  Hindi or Hebrew.
- On macOS, screen readers do not reach the text inside Monaco yet.

#### Image and video previews

Images and videos are previewed wherever the app would otherwise say that a
file is binary:

- **Changes, commit details, and comparisons** show the versions before and
  after next to each other; an added or deleted file shows one.
- **File history** shows both versions under **Diff** and one under **File**.
- **The quick editor** shows the file; it cannot be edited.
- **The conflict resolver** shows the current and incoming versions above the
  buttons that choose one.

Each version has its size in pixels and its file size. Click an image (or
press Return or Space on it) to switch between fitting the pane and its actual
size; a checkerboard marks transparent areas. Videos have play, seek, and
volume controls, never start on their own, and pause when a dialog or another
screen covers them (on macOS the picture behind the dialog leaves the video's
frame blank).

- **Formats** — PNG, JPEG, GIF, WebP, BMP, ICO, AVIF, TIFF, HEIC, MP4, MOV,
  and WebM, as far as the system's web view supports them (TIFF and HEIC
  usually only on macOS; videos on Linux need the matching GStreamer codecs).
  A version that cannot be shown says so.
- **Limits** — up to 64 MB for each version. Larger files, and systems without
  a web view, keep the message that the file is binary. SVG files are shown as
  text. Files in Git LFS are previewed only where the real file is present.

### Quick file editor

A dialog for small edits without leaving Cherry Git. It is not a full
editor: it opens, edits, and saves files, with find and replace and an undo
history for each tab. There is no line and column display. The simple view
has no find and replace and no undo across tab switches.

- **Opening files** — double-click a file in the [file tree](#file-tree),
  in a commit's file list or above its diff in the inspector (the file as
  it is now in the working tree, not as it was in the commit), above the
  diff in the Changes view, or in the conflict resolver's file list; or
  choose **Edit** in a Changes row's context menu. Opening a file that is
  already open shows its tab.
- **Tabs** — each file has a tab with its name (and its folder when two
  open files share a name), a dot when it has unsaved changes, and a close
  button (middle-click also closes). Ctrl+Tab and Ctrl+Shift+Tab switch
  tabs; Cmd+W (macOS) or Ctrl+W closes the current tab.
- **Syntax highlighting** (simple view; Monaco colors fewer languages, and
  others show without colors) — colors follow the language, picked from the
  file name or extension (or the first line, such as `#!/bin/sh`), for the
  ~200 languages in the `bat` grammar set (Rust, C and C++, C#, Java,
  Kotlin, Swift, Go, Python, Ruby, PHP, JavaScript and TypeScript, HTML,
  CSS, JSON, YAML, TOML, Markdown, shell scripts, SQL, Dockerfile, and
  more). Colors come from the app theme, light and dark. While you type
  the colors follow at once for unchanged lines and are refreshed for the
  edited ones a moment later (150 ms after typing stops, in the
  background). In large files the lines up to the view are colored first
  and the rest of the file after. The status bar names the language and
  the line ending.
- **Editing** — the code font, line numbers, a blinking cursor, and
  horizontal and vertical scrolling. The text has keyboard focus as soon as
  the file has loaded. Tab inserts the file's indent (a tab character when the file
  indents with tabs, otherwise spaces, matched to the file). In the simple
  view, only the lines
  near the visible ones are colored, and typing redraws only the edited
  line. The text field holds only the lines around the view (some 200 above
  and below) and moves them along as you scroll, so typing is as quick in a
  large file as in a small one. As a result, select all, copying, and a
  mouse or keyboard selection cover only those lines, and undo history
  starts over when they move (after scrolling far). When they move while
  the cursor is out of view, the cursor moves to the first line in view
  (where the next key press types), so the view stays where you scrolled.
- **Change markers** — beside the line numbers, as in VS Code, marks
  show how the text differs from the file in the last commit (`HEAD`): a
  green solid bar for an added line, an amber hollow bar for a modified
  line (one that replaces committed lines), and a red wedge between two
  lines where committed lines were deleted (below the last line when they
  were at the end). The shapes differ as well as the colors. Markers
  follow your unsaved edits: they are compared again in the background
  after a pause in typing (with the syntax colors), so they lag behind for
  a moment while you type. Markers fade in and out. A file that is not in
  the last commit (untracked, newly staged, or in a repository without
  commits) shows every line as added. The committed file is read again
  when the repository reloads (after a commit, checkout, or other change
  to `HEAD`, also made outside the app), and when a moved or renamed file's
  tab is next shown (then it counts as new). Line endings do not count
  (a CRLF file opened as LF is unchanged). No markers show when the
  committed version cannot be read as text (binary, over 2 MB, not UTF-8)
  or git fails. Very different large files are compared for at most half
  a second, after which the markers are coarser. Markers are not read
  out by screen readers (the line numbers are not either).
- **Toolbar** — above the tabs: **Save**; **Undo** and **Redo** (in
  the simple view the undo history starts over when you switch tabs or
  scroll far); **Cut**, **Copy**, and
  **Paste** (cut and copy need a selection; they use the system
  clipboard, like Cmd+X/C/V on macOS or Ctrl+X/C/V); and **Discard
  changes**, which asks first (**Discard changes** or **Cancel**) and then
  puts the current tab back to the file as opened or last saved, without
  touching the file. Save and Discard changes are dimmed while the tab has
  no unsaved changes. Each button has an accessible name.
- **Saving** — Cmd+S (macOS), Ctrl+S, or the toolbar's Save button. While
  saving, the status bar says **Saving…**. The file keeps
  its line endings (LF or CRLF), its byte order mark, its permissions (an
  executable script stays executable), and a link inside the repository
  stays a link. If the file changed on disk since it was opened, saving
  asks first: **Overwrite**, **Reload from disk** (dropping your edits), or
  **Cancel**. A failed save says so in the status bar.
- **Closing** — closing the editor (Escape or the close button in the
  toolbar) only hides it: its tabs stay open, unsaved changes included,
  and the next file opened gets a new tab next to them. A tab closes only
  with its own close button (or Cmd+W / Ctrl+W); closing a tab with unsaved
  changes asks first (**Discard changes** or **Cancel**), and closing the
  last tab hides the editor.
- **Tabs per repository** — each repository keeps its own tabs while the
  app runs. Opening another repository hides the editor and puts its tabs
  aside, unsaved changes included; going back brings them back the next
  time you open a file there (it opens in a new tab next to them). A save
  that finishes after you switch still updates its tab. Tabs are not kept
  when the app quits, and unsaved changes in them are lost then.
- **Limits** — files up to 2 MB of UTF-8 text. Larger files, binary files
  (a NUL byte in the first 8 KB), and other encodings are not opened; the
  dialog says why. A file that is not in the working tree (for example
  deleted since) says so and offers **Try again**.

### Changes view

Shown in place of the history when **Changes** is picked in the sidebar. It
prepares commits: the uncommitted files on the left, the diff of the
selected file on the right, and the commit box above the files. Drag the
border between the two to resize the file lists (220px minimum; double-click
to restore 300px). The width is kept when the screen is reopened and between
sessions (see [Resizable panes](#resizable-panes)). Mirrored in right-to-left
languages.

- **Lists** — **Conflicts** (only while files have unresolved conflicts),
  **Unstaged** (changes in the working tree that are not staged, including
  untracked files), and **Staged** (changes in the index), each with its
  number of files. A file with some changes staged and others not is listed
  in both. Each row shows a status letter (M modified, A added, D deleted,
  R renamed, T type changed, U untracked, ! conflicted; also told to screen
  readers), the directory, and the file name. Ignored files are not listed.
- **Staging** — click a row's box (or double-click the row, or press Space
  with the row selected) to stage an unstaged file or unstage a staged one.
  **Stage all** and **Unstage all** move every file of their list. Staging
  includes deletions and untracked files; unstaging a renamed file unstages
  both its paths. Files keep their content when unstaged.
- **Selection** — click a row to show its diff. The selection stays on the
  same file when it moves to the other list (for example after staging it),
  or moves to the row at its place when the file is gone. Up/Down move
  through all lists. Delete (or Backspace) discards the selected unstaged
  file after asking.
- **Diff** — the unstaged diff compares the working tree with the index,
  the staged diff compares the index with `HEAD` (or with nothing before the
  first commit). Untracked files show their whole content; binary files and
  mode changes show a note instead of lines. Diffs longer than 5,000 lines
  are cut off. The [diff options](#diff-options) in the diff header show
  the whole file and lay the diff out side by side.
- **Hunks** — each hunk header in a diff has buttons: **Discard** and
  **Stage hunk** in an unstaged diff, **Unstage hunk** in a staged diff.
  The buttons stay at the visible edge while the diff scrolls sideways.
  A hunk is only applied if the file still has exactly that hunk; when the
  file changed in the meantime, nothing is applied, the diff is read again,
  and a toast says so. Untracked and binary files are staged as a whole (a
  note says so). Hunks cut off by the 5,000-line limit have no buttons.
- **Discard** — **Discard changes…** in a row's context menu, Delete on the
  selected row, **Discard all…** on the Unstaged list, and **Discard** on a
  hunk always ask first. Discarding throws away unstaged changes: tracked
  files get their staged (or committed) content back, and untracked files
  are deleted. Staged changes and ignored files are never touched. It can't
  be undone.
- **Context menu** — right-click a row for Stage or Unstage, Discard
  changes… (unstaged rows), Edit (opens the file in the
  [quick editor](#quick-file-editor); not offered for deleted files), and
  Copy path (the path from the repository root). Double-clicking the file
  path above the diff also opens the quick editor.
- **Commit box** — at the top of the side panel: a multi-line message with
  a summary length hint in its bottom corner at the reading end (characters
  in the first line out of 72, red when longer), and the Commit button right
  below it. Cmd+Return (macOS) or Ctrl+Return in the message commits.
  - **Message history** — with the caret on the message's first line, Up
    replaces the message with the repository's previous commit messages,
    one older message per press (newest first; full messages, from the last
    100 non-merge commits on the checked-out branch, each listed once).
    With the caret on the last line, Down steps back to newer messages;
    past the newest, the text you had typed comes back. On other lines the
    arrows move the caret as usual. Editing a recalled message makes it
    your own text (browsing starts over from the newest). The history is
    read again when the checked-out commit changes, and the keys do
    nothing while the AI agent writes a message or a commit runs.
  - The Commit button is split: its main part commits, and the arrow at its
    end opens a menu with **Commit**, **Commit (Amend)**, and, after a
    separator, **Commit & Push** and **Commit & Sync**. The menu fades in,
    and Up/Down, Return, and Escape work in it. Options that can't run now
    are dimmed and skipped by the keyboard.
  - Committing is disabled while the message is empty, nothing is staged,
    or files have conflicts; for the last two the reason shows under the
    button.
  - **Auto stage** (Settings → General → Commits, off by default): when
    nothing is staged, Commit (and Commit & Push / Commit & Sync) is
    enabled as long as there are unstaged changes, and committing first
    stages every unstaged change, untracked files included. When any file
    is staged, only the staged files are committed and nothing else is
    staged. The choice is checked again when the commit runs, so files
    staged in the meantime are respected. Amending never stages files.
  - Commits run the repository's hooks. A failing hook (or any git error)
    keeps the message and shows what git and the hook printed in a toast.
  - After a commit the message is cleared, a toast shows the new commit's
    id, and the history, sidebar, and status bar are read again.
  - **Commit (Amend)** replaces the last commit with the staged changes and
    the written message; with nothing staged it only rewords, and with no
    message written it keeps the last commit's message. When the last
    commit is already on the upstream branch, a confirmation first says
    amending rewrites pushed history. Not available before the first commit
    or while files have conflicts.
  - **Commit & Push** commits, then pushes the checked-out branch as the
    toolbar's Push does (progress toast with Cancel; a rejected push offers
    Pull or Force push). **Commit & Sync** commits, then pulls as the
    toolbar's Pull does (asking to stash files still uncommitted), and
    pushes once the branch is up to date; it stops without pushing after
    conflicts, a diverged branch, or a failed pull. Neither is available
    with a detached `HEAD`, and nothing is pushed when the commit fails.
  - The message is kept while switching screens, and cleared when another
    repository opens.
  - **AI commit message** — the sparkle button in the message's top corner
    at the reading end (the top left in right-to-left languages) asks the
    AI agent chosen in **Settings → AI agent** to write the message. It
    describes the staged changes, or every unstaged change (untracked files
    included) when nothing is staged. The agent gets the file list and the
    diffs (at most 40 files and 60,000 characters; files past that are
    listed without their diff), the subjects of the last 10 commits as
    examples of the project's style, and the 72-character summary limit.
    Secrets are hidden from the diff when **Hide secrets** is on.
    - The agent runs in the background (up to 2 minutes), apart from git
      work and the other agent features, so the app stays responsive. The
      button turns into a red stop button, the message box is read-only,
      and a ribbon of light circles inside the box's border with a soft
      glow (one turn every 2 seconds; it fades in and out). Clicking the
      stop button stops the agent and leaves the message as it was (empty,
      or what you had written), with no toast. Committing, opening another
      repository, or quitting stops the agent too.
    - The agent's message fills the box. A message already written is
      replaced, and a toast offers **Undo** to put it back (only while the
      agent's message is unedited).
    - Toasts say when the agent wrote nothing, didn't answer in time,
      failed (with its error), or isn't installed; all but the last offer
      **Retry**.
    - The button is dimmed with no agent chosen, with no changes, and while
      a change or commit runs. Hovering it shows a tooltip under it after a
      short delay: why it is dimmed (no agent chosen, or no changes), or
      otherwise what it does (write the message, or stop writing it). The tooltip floats over the box, so nothing
      else moves; the reason is also told to screen readers.
    - The agent is given the changes in its prompt and no access to the
      repository: it runs in an empty folder with its tools restricted
      where it allows. Agents whose tools can't be restricted (OpenCode,
      Amp, Crush, Hermes, Kimi, Cline) also receive the diff, unlike in the
      agent chat (see ADR 0021).
- **Conflicts** — conflicted files can't be staged, unstaged, or discarded
  here; **Resolve…** opens the [conflict resolver](#conflict-resolver).
  Commits wait until every conflict is resolved.
- **Busy** — staging, discarding, and committing run one at a time in the
  background; the buttons are disabled meanwhile and the Commit button reads
  "Working…".
- **Empty and error states** — "No changes" when the working tree is clean,
  "Reading changes…" the first time the files are read, and a note when they
  can't be read.
- **Keeping up to date** — the files are read again when the screen is
  shown, after every change made in the app, when the window is activated,
  and when files change on disk (see below).

#### Diff options

The header of every diff (the Changes screen and the commit details in
the inspector) has two options, shared by both and remembered between
sessions (in the `[diff]` table of the settings file):

- **Full file** — shows the whole file with its changes marked, instead
  of only the changed parts with three unchanged lines around each. Off
  by default. Each hunk header still sits right above the change it
  covers (Monaco shows a row with the buttons), so its **Discard**, **Stage hunk**, and **Unstage hunk**
  buttons work as usual. The 5,000-line limit counts the whole file:
  in a longer file, the hunks past the limit have no buttons.
- **Unified | Side by side** — **Unified** (the default) shows one
  column, deleted lines above the added lines that replace them. **Side
  by side** shows the old file on the left and the new file on the right
  (also in right-to-left languages, as code is never mirrored), scrolled
  together: deleted lines sit next to the added lines that replace them,
  and a side with no counterpart line is shaded. Hunk buttons sit at the
  visible end of each hunk header, and the line-length guide is drawn on
  the new side. The new layout fades in.

#### Files changed outside the app

Cherry Git watches the open repository's folder (and its git folder, also
for linked worktrees) with the operating system's file notifications
(FSEvents on macOS, inotify on Linux, ReadDirectoryChangesW on Windows).

- Edits, new files, and changes to the index (e.g. `git add` in a terminal)
  update the Changes lists, the uncommitted-changes row of the history, the
  sidebar count, and the status bar, without reading the history again (the
  history keeps its selection and scroll position). When the
  uncommitted-changes row appears or goes away, the whole repository is read
  again.
- New commits, branches, tags, a checkout, or a merge or rebase starting or
  ending read the whole repository again.
- Changes are reported once a burst settles (300 ms without changes, at most
  2 s while files keep changing), so a build writing many files causes one
  update. Git's own object, log, and lock files are ignored.
- Files git ignores (`.gitignore`, `.git/info/exclude`), such as build output
  and dependencies, cause no update. Tracked files always do.
- Reports that arrive while the app itself stages, discards, or commits are
  skipped (it reads everything when it finishes).
- If the folder can't be watched (for example, Linux's inotify watch limit
  is reached, or a network drive has no notifications), a warning is logged
  and the changes are read again whenever the window is activated instead.

### Bottom panel (terminal)

Shown under the history while the Terminal toggle is on (220px high by
default; [resizable](#resizable-panes)). ⌘J (Ctrl+J on Windows and Linux)
turns the Terminal toggle on or off from anywhere in the window (on macOS it
is also shown next to **View → Terminal**). It has a Git output tab, one or
more Terminal tabs (the first is selected by default), a "New terminal"
button (+), an [Agent button](#agent-tabs), a Maximize / Restore button, a
Clear button, and a Close button (which turns the Terminal toggle off).

**Maximize terminal** — the button left of Clear makes the panel fill the
whole main content column: it grows upward over the history (or Changes,
Dashboard, or Readme) with a short animation, while the sidebar and the
inspector stay. Its icon and name change to **Restore terminal panel**,
which shrinks the panel back to its normal height. While maximized, the
panel's resize splitter and the floating agent card (Floating layout) are
hidden; they come back on restore. Closing the panel ends maximized mode, so
it reopens at its normal height. The setting lasts only while Cherry Git
runs and is not remembered after a restart.

**New terminal** (+) — opens another Terminal tab after the existing ones,
with its own shell session in the repository folder, and shows it. Each tab
keeps its own screen, history, and running programs while another tab is
shown; switching tabs switches what the keyboard types into. Tabs after the
first are numbered ("zsh — orbit-api (2)"). The button is disabled while no
repository is open.

**Closing a tab** — each Terminal and agent tab has a close button (×)
next to its label. Closing ends its program (an
[agent that is working or waiting for you](#agent-tabs) asks first).
Closing the last tab replaces it with a new shell tab, so the panel is
never empty.

**Sessions per repository** — each repository has its own Terminal tabs.
Opening another repository (or closing it) keeps the tabs of the one left
running in the background, with their screens, history, and programs, and
shows the other repository's tabs (one new tab the first time). Returning
brings back the same tabs with the same tab shown, resized to the panel. A
session whose shell ended while away shows as exited (Enter starts a new
one); one that was still starting starts again. Leaving a repository
cancels its pending Terminal AI requests and agent commands. Kept sessions
live only while Cherry Git runs: quitting ends them all. Turn off **Keep
terminal sessions** (Settings → General → Terminal, on by default) to end
a repository's sessions when another one opens instead (leaving one new
Terminal tab); turning it off also ends the sessions kept so far.

**Terminal tab** ("*shell* — *repository name*", e.g. "zsh — orbit-api") — a
real interactive terminal running the user's shell, already in the open
repository's top-level folder. Any command works: git, build tools, and
full-screen programs such as `less`, `vim`, the `git log` pager, or
`git add -p`.

- **Shell** — macOS and Linux: the user's login shell (`$SHELL`, or the
  account's shell), started as a login shell so the usual `PATH` and profile
  apply. Windows: PowerShell 7 (`pwsh`) when installed, otherwise Windows
  PowerShell, otherwise `cmd` (`%ComSpec%`). The shell sees
  `TERM=xterm-256color`, `COLORTERM=truecolor`, and `TERM_PROGRAM=CherryGit`.
- **Session lifetime** — the shell starts when the panel is shown with a
  repository open (also at startup when the panel is open). Closing the
  panel only hides it; the shell keeps running. Opening another repository
  ends the shell and starts a new one in the new repository. Quitting the
  app ends the shell.
- **Display** — xterm-compatible emulation: 16 themed ANSI colors (they
  follow the light/dark theme), 256 colors and true color, bold, dim,
  italic, underline, inverse, wide (CJK) characters, and the alternate
  screen of full-screen programs. The grid follows the panel size: resizing
  the panel or window tells the program the new rows and columns.
  Block elements (`█ ▀ ▐ ▛ ░ …`, U+2580–U+259F), Powerline separators
  and slants (U+E0B0–U+E0BF, used by status lines such as Claude Code's), and a few
  symbols agents print that common code fonts lack (`⏵ ⏴ ⎿`) are drawn by
  the terminal itself, filling their cell edge to edge, so they show
  without a Nerd Font and join neighbouring cells. Other characters the
  code font lacks fall back to the system interface font. Cell edges are
  snapped to whole pixels so neighbouring blocks and backgrounds meet
  without seams.
- **Cursor** — a block cursor that blinks while the terminal has keyboard
  focus and shows as an outline otherwise.
- **Keyboard** — the terminal takes keyboard focus when you open the panel
  or pick its tab, or click it. Typing, Enter, Backspace, Tab / Shift+Tab,
  Escape, arrows, Home/End, Page Up/Down, Insert/Delete, F1–F12, Ctrl+letter
  (e.g. Ctrl+C to interrupt), and Alt/Option combinations are sent to the
  program. On macOS, Option types special characters as usual (it still
  modifies arrows and other keys), and ⌘ shortcuts stay with the app.
- **Paste** — ⌘V on macOS; Ctrl+Shift+V or Shift+Insert on Windows and
  Linux. Line breaks are sent as Enter; programs that ask for bracketed
  paste (e.g. zsh, bash) receive the text as one paste, so it is not run
  line by line.
- **Scrollback** — 5,000 lines of history. Scroll with the mouse wheel or
  trackpad, Shift+Page Up / Shift+Page Down, or the scrollbar on the right
  edge (it appears once there is history; drag the thumb, or press the track
  to jump there); typing returns to the live screen. Programs that ask for mouse events, such as AI agent CLIs
  (Claude Code and others), receive the wheel as mouse-wheel input and
  scroll their own content; other full-screen programs (`less`, `vim`)
  receive it as arrow keys. Hold Shift while turning the wheel to always
  scroll the terminal's own history instead.
- **Clear** — erases the screen and the history and asks the shell to
  redraw its prompt (does nothing while a full-screen program is running;
  `cmd` on Windows does not redraw its prompt).
- **Exit and errors** — when the shell exits, "Process exited with code
  *N*. Press Enter to restart." appears; Enter starts a new shell. If the
  shell cannot start (e.g. the repository folder was moved), the reason is
  shown and Enter tries again.

**Git output tab** — every git command Cherry Git itself ran (to read the
repository, branches, history, diffs, and so on), oldest first, newest at
the bottom (it follows new commands). Failed commands are followed by the
first lines of git's error output in red. Keeps the last 500 commands for
the session; Clear empties it.

- **Select and copy** — drag with the mouse to select text; double-click
  selects a word (paths and options count as one word), triple-click a
  whole row. The selection stays on its text while output scrolls and
  while you scroll through history, and can reach back into history.
  Copy with ⌘C on macOS, or Ctrl+Shift+C on Windows and Linux (lines
  that wrapped are joined, trailing blanks dropped). A new click, Clear,
  resizing, switching tabs, or a full-screen program starting or ending
  removes the selection. In programs that use the mouse, hold Shift to
  select instead of clicking in the program.
- **Mouse in terminal programs** — programs that ask for mouse events
  (AI agent CLIs, `htop`, `vim` with `mouse=a`, …) receive clicks of the
  left, middle, and right buttons, releases, dragging, and pointer motion
  (as far as the program asked for), with Shift, Alt/Option, and Control.
  The scrollbar's clicks stay with the scrollbar.

Limitations: dragging past the top or bottom edge does not scroll the
view (scroll with the wheel, then extend the selection).
Terminal output always reads left to right, also in Hebrew.

#### Agent tabs

Run an interactive AI coding agent (Claude Code, Codex, Gemini CLI, Copilot
CLI, OpenCode, …) in its own Terminal tab, and let Cherry Git tell you when
it finishes or needs an answer.

- **Agent button** — next to the + button, plain like it (no border). It
  shows the logo of the agent that starts (the [AI agent](#settings) chosen
  in Settings when it is installed, otherwise the first installed one) and
  starts it in a new tab in the repository's top-level folder; its name is
  read by assistive technology ("Start Claude"). The arrow next to it opens
  a menu below the button (above it when the window has no room below)
  with every **installed** agent (agents that are not installed are not
  listed; the default is marked "Default") in three side-by-side columns,
  each listing the agents with their logos:
  - **New session** — a fresh conversation.
  - **Continue conversation** — the agent's most recent conversation
    in this folder (`claude --continue`, `codex resume --last`,
    `copilot --continue`, `opencode --continue`). Agents without such an
    option show "Not supported".
  - **New worktree** — creates a linked worktree beside the
    repository, `<parent>/<repository>.worktrees/<agent>-<n>`, on a new
    branch `agent/<agent>-<n>` started at the checked-out commit (the first
    free number; numbers whose branch already exists are skipped), reloads
    the repository so the worktree shows in the sidebar, and starts the
    agent there. The tab is labelled with the worktree's name. The worktree
    and its branch stay when the tab closes; delete them from the sidebar
    when you are done. If git refuses, a toast says so and no tab opens.

  Logos come from Simple Icons (see `docs/oss.md`); Codex, Amp, Crush, and
  Hermes, which have none there, show a letter badge. The columns mirror in
  right-to-left languages. The button is disabled, with a tooltip saying
  why, while no repository is open or no agent is installed.
- **The agent tab** — labelled with the agent and where it works
  ("Claude — orbit-api"; numbered from the second of the same agent). The
  program runs directly (not inside your shell) with your login `PATH`. When
  it exits, the tab stays, shows "Process exited with code *N*. Press Enter
  to restart.", and Enter starts it again, continuing its conversation when
  the agent can. Commands from the agent chat and Terminal AI never go to an
  agent tab: Cherry Git switches to a shell tab first (opening one if
  needed), and `#` is not intercepted in agent tabs.
- **What the agent is doing** — each agent tab shows its state as an icon
  and in its accessible label: **Starting**, **Ready** (waiting for a
  request), **Working** (spinner), **Needs your input** (amber warning
  icon), **Finished** (green check until you have seen it), and **Exited**.
  - Claude Code and Codex report their own progress: Cherry Git adds hooks
    for that session only when it starts them (Claude Code: `--settings`
    with `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `Notification`,
    and `Stop` hooks; Codex: a `notify` program for finished turns). Your
    own agent configuration files are not changed. The hooks run Cherry
    Git's own program, which reports to the running app over a local
    connection protected by a random key.
  - For other agents (and Codex questions) the state is inferred from the
    terminal: pressing Enter starts **Working**; a bell or a terminal
    notification (OSC 9 / OSC 777) means **Needs your input**; 8 seconds
    without output after working means **Finished** (for Codex, which
    reports finished turns, it means **Needs your input**). This can be
    wrong for agents that pause or ring the bell for other reasons.
  - A finished turn or a question stays marked until you look at the tab
    (the tab shown, the panel open, and the window focused).
- **Several repositories** — agent tabs belong to their repository, like
  shell tabs, and keep running in the background while another repository
  is open (with **Keep terminal sessions** on). The repository menu shows
  "Agent: Working", "Agent: Needs your input", or "Agent: Finished" next to
  repositories whose agents are busy or have news.
- **Status bar** — while any agent in any repository works or waits, the
  status bar shows a summary such as "2 agents working · 1 agent needs
  you". Clicking it shows the agent that needs you (else one that finished
  and was not seen), switching repository if needed.
- **Desktop notifications** — when an agent finishes or needs your input
  while you are not looking at its tab (the window is in the background,
  the panel is closed, or another tab or repository is shown), a desktop
  notification says so ("Claude needs your input — In orbit-api").
  Clicking it brings Cherry Git to the front, opens the agent's repository
  and the panel, and shows its tab. Turn notifications off with
  **Notify about agents** (Settings → General → Terminal; on by default).
  Where the system does not report clicks, activating Cherry Git after a
  missed notification shows the agent instead. Notes per OS: on macOS,
  notifications come from the installed Cherry Git app (from Finder for
  development builds that are not bundled), and macOS may not show them
  while Cherry Git is the active app; Windows shows them as toasts; Linux
  needs a notification service (most desktops have one) and reports clicks
  when it supports actions.
- **Stopping agents** — Cherry Git asks before stopping an agent that is
  still useful, listing each agent, where it works, and what it is doing:
  - **Closing its tab** while it works or waits for you: **Stop agent** or
    **Cancel**.
  - **Opening another repository** while **Keep terminal sessions** is off
    and the repository's agents are running: **Stop agents and switch** or
    **Cancel**.
  - **Quitting** (the window's close button, ⌘Q / **Quit Cherry Git**, the
    system closing the window, or an update restarting the app) while any
    agent in any repository works or waits for you: **Quit anyway** or
    **Cancel**.

#### Terminal AI assist (`#`)

Ask your AI agent for a command without leaving the terminal: type `#` and
a request at an empty prompt, then press Enter.

```text
~/orbit-api (main) $ # undo my last commit but keep the changes
```

- **When it is offered** — an [AI agent](#settings) is selected and
  installed, **Terminal AI → Ask the agent from the terminal** is on, and the
  shell is zsh, bash, PowerShell (7 or Windows PowerShell), or cmd. Then an
  empty prompt shows a dim hint, "Type # to activate your AI agent", which
  disappears as soon as you type. In other shells (fish, nu, …), inside a
  program that reads input, inside `ssh` or a nested shell, and in
  full-screen programs, `#` is not intercepted and goes to the shell as
  usual.
- **How the line is recognized** — Cherry Git adds *shell integration* to
  the shells above when it starts them: the shell marks where its prompt
  ends and your typing begins (OSC 133 prompt marks, as VS Code, Ghostty, and
  WezTerm do). Your own startup files (`.zshrc`, `.bash_profile`, PowerShell
  profile, …) still run. On Enter, a line starting with the trigger is
  erased from the prompt and sent to the agent instead of the shell.
- **Where it shows** — the assist box opens inline, right under the prompt
  line, as if it were terminal output. When the prompt is at the bottom of
  the terminal, the content scrolls up to make room (smoothly), and back
  down when the box closes. Scrolling back through history moves the box
  with its prompt line; full-screen programs (pagers, editors) hide it.
- **Waiting** — the box shows "Asking Claude… 3s" with a
  spinner and your request. Esc (or the Cancel button) stops the agent. Typing anything else
  cancels the request and goes to the shell. The agent has 60 seconds to
  answer.
- **Commands** — the box is replaced by the suggested command alone (in
  your shell's syntax), with the actions on its right (on its left in
  right-to-left languages). Screen readers also read the agent's short
  explanation:
  - **Run (Enter)** types it at the prompt and runs it.
  - **Insert (Tab)** types it without running it, so you can edit it.
  - **Copy** copies it; **Dismiss (Esc)** closes the card.
  Nothing runs without your approval.
- **Several steps** — when the agent needs more than one command, the card
  shows "Step 1 of 3". After a step's prompt comes back, the next step is
  offered (Enter runs it). If a step fails (non-zero exit code), the card says
  "Step 2 failed with exit code 1. Later steps were not run." and stops.
  (cmd does not report exit codes, so there every step counts as finished.)
- **Destructive commands** — commands that delete or overwrite files, even
  a single one (`rm`, `unlink`, `shred`, `truncate`, `git rm` without
  `--cached`, `git clean` unless it is a dry run, `git worktree remove`,
  `find … -delete` or `-exec rm`, `xargs rm`, `Remove-Item`, `Clear-Content`,
  `del`, `rd`, removing or pruning Docker/Podman containers, images, and
  volumes), discard changes (`git reset --hard`, `git checkout -- .`,
  `git restore`, `git switch -f`/`--discard-changes`, `--abort` of a merge,
  rebase, cherry-pick, revert, or am, `git submodule deinit`), rewrite remote
  history (`git push --force`, `git filter-branch`), delete branches, tags,
  remotes, stashes, or reflog entries (`git branch -D`/`-f`, `git tag -d`,
  `git remote remove`, `git stash drop`, `git prune`), or change disks or the
  system (`dd of=`, `mkfs`, `wipefs`, `format`, shutdown/reboot, recursive
  `chmod`/`chown`/`chgrp`) are shown in a red box with a warning icon (screen
  readers announce the reason). Every part of a chain (`&&`, `;`, `|`) and
  commands run through `sudo` are checked.
  Enter then asks for a second Enter (the button changes to **Run anyway
  (Enter)**); clicking **Run anyway** runs it directly.
- **Information** — when the answer is not a command ("what is a detached
  HEAD?"), the box shows just the answer text, with **Copy** and
  **Dismiss**.
- **Reading files** — the agent first answers without access to the
  repository. If it needs to read files, the card asks "Claude wants to read
  files in this repository" with **Allow once (Enter)**, **Auto-allow this
  session**, and **Deny (Esc)**; allowing asks again with read-only access.
  The agent never changes files or runs commands itself. The default is set
  in Settings (**Ask**, **Always**, or **Never**).
- **What is sent** — the request, the shell and OS, the repository folder,
  a short repository summary (branch, ahead/behind, changed files, remotes,
  an unfinished merge or rebase), the visible terminal text (up to 50 lines;
  passwords, tokens, and keys masked unless **Hide secrets** is off), and
  the previous request and answer of this terminal session (so "# now for
  all branches" works).
- **Language** — explanations and answers come in the language of your
  request; commands are never translated.
- **Agents** — all eleven supported agents are run non-interactively with
  their own command-line program. Claude, Codex, Gemini, Qwen, and Copilot
  can be limited to reading files, so they can be given repository access.
  OpenCode, Amp, Crush, Hermes, Kimi, and Cline cannot be limited reliably
  when run this way: they always run in an empty temporary folder, are not
  shown terminal output, and are never given repository access (the card
  explains this when they ask).
- **Errors** — "The AI agent is not installed.", "The AI agent did not
  answer in time.", "The AI agent failed." (with the agent's last error
  line, e.g. a sign-in problem), and "The AI agent gave no answer." are shown
  in the card.

Limitations: a right-aligned prompt (zsh `RPROMPT`) after the cursor is left
out of the request by looking for a wide gap, so a request containing three
spaces in a row after the cursor is cut there. Trailing spaces in a request
are not counted when the line is erased. A user-defined bash `DEBUG` trap is
replaced in Cherry Git's terminal. Shell integration on Windows (PowerShell
and cmd) has not yet been verified on Windows itself.

### Inspector

The right-hand column shows the selected commit and the agent. It is closed
when the app starts, even though a history row is selected when a repository
opens: it opens the first time you select a history row or click a branch or
tag in the sidebar, or when you open the agent (in the Tabs and Stacked
layouts). It stays open until you close it with its **Close inspector**
button (×): in the Tabs layout at the end of the Commit / Agent tab strip,
otherwise next to the commit title. Closing it hides the commit details and,
in the Tabs and Stacked layouts, turns the Agent toggle off; the floating
agent card (Floating layout) stays open. The history selection is kept;
selecting a row or a branch or tag opens the inspector again.

- **Commit details** — for the row selected in the history: the commit
  subject (in bold) and the rest of the message line by line under the
  author row (it scrolls when longer than about 120 px), with
  [description links](#description-links) made clickable; author (with
  their [photo](#author-photos)), date, and SHA (marked "merge" for merge commits), or
  "Uncommitted changes" for the working tree; Explain, Review, Cherry-pick,
  Revert, and more buttons (not functional yet); the list of changed files,
  each with a status letter (A added, M modified or renamed, D deleted),
  path, and line counts, with totals; and the unified diff of the selected
  file (added lines green, deleted lines red, with old and new line numbers).
  The first file is selected; click another file to show its diff. Commits
  are compared with their first parent (so a merge shows what it brought
  in); the uncommitted changes are compared with `HEAD` and include
  untracked files. Binary files show no diff, and diffs longer than 5,000
  lines are cut off. The file list scrolls when there are many files; the
  diff scrolls in both directions. The [diff options](#diff-options) in the
  diff header (in place of the former "Unified" label) show the whole file
  and lay the diff out side by side.
- **Stash details** — for a stash picked in the sidebar: its message (for
  example "On main: wip"), author, date, and abbreviated id marked "stash";
  **Pop** (apply and remove), **Apply** (apply and keep), and **Delete…**
  (asks first) in place of the commit buttons; and the changed files and
  diffs, compared with the commit the stash was made on. Staged and
  unstaged changes are shown together, and untracked files the stash saved
  (`git stash -u`) are listed as added files.
- **Agent** — a chat with your [AI agent](#settings) about the open
  repository; see [Agent chat](#agent-chat). In the Stacked and Floating
  layouts, the agent's close button turns the Agent toggle off; the Tabs
  layout has no separate agent close button, since the tab strip's Close
  inspector button already closes it.
- **Explain** and **Review** (commit details) open the agent chat with the
  selected commit (or the uncommitted changes) in context and ask it to
  explain or review it.

How the two are arranged depends on the layout chosen in
[Settings](#settings) (**Appearance → Inspector layout**):

- **A Tabs** — Commit and Agent tabs, and the Close inspector button. While
  a stash is shown, the Commit tab reads **Stash** (with a box icon). The
  Agent tab is shown while the Agent toggle is on; clicking a tab switches
  the toggle.
- **B Stacked** — commit details on top, and the agent below (about half of
  the column by default; [resizable](#resizable-panes)) while the Agent
  toggle is on.
- **C Floating** — the column shows only commit details; the agent is a
  floating card (380px wide, up to 540px high) over the bottom-right corner
  of the history, above the terminal when it is open.

### Agent chat

The agent panel is a chat with the AI agent chosen in
[Settings](#settings), run in the background like
[terminal AI assist](#terminal-ai-assist-). It knows the repository's
state (branch, upstream, changes, unfinished operation), the conversation
so far, and the items you put in context.

- **When it is offered** — an agent is chosen and installed, and a
  repository is open. Otherwise the panel says why ("Choose an AI agent in
  Settings…", "… is not installed…", "Open a repository…") with an
  **Open Settings** button.
- **Messages** — type in the box at the bottom; **Enter** sends,
  **Shift+Enter** adds a line. Your messages show at the reading end; the
  agent's answers show as formatted text (paragraphs, lists, **bold**,
  `code`, and code blocks with a copy button). Commit ids and branch names
  in an answer are links: clicking one selects the commit (or the branch
  tip) in the history. The text of answers, code blocks, proposed
  commands and their output, and your own messages can be selected and
  copied, across paragraphs and list items; a selection ends at a code block
  or command card. New messages slide up and
  fade in, and the conversation scrolls to them.
- **Earlier messages** — in the message box, **Up** on the first line shows
  your previous message and **Down** on the last line goes back toward the
  newest, as in the commit box; going down past the newest restores what you
  were typing. It lists your messages in the conversation shown, then others
  you sent in this repository since Cherry Git started (each text once).
  Editing a recalled message makes it your new text.
- **Message menu** — right-click one of your messages for:
  - **Copy** — the selected part, or the whole message.
  - **Resend** — sends the same text again as a new message at the end, with
    the items pinned now (off while the agent works or commands run). What
    you were typing stays in the message box.
  - **Branch** — starts a new conversation with everything said before that
    message, and puts the message in the message box (replacing what was
    there) to edit and send. Pinned items stay, and the original
    conversation stays in the chat history.
- **While the agent works** — three pulsing dots, what it is doing (when
  the agent reports it: Claude and Codex show "Reading src/main.rs",
  "Searching for “…”", "Running git log…"; other agents show
  "… is thinking…"), the seconds spent, and **Stop**. The send button turns
  into a stop button, and a ribbon of light circles inside the message
  box's border (as in the commit message box) until the agent and the
  commands it runs are done. An answer may take up to 5 minutes.
- **Quick prompts** — bubbles above the message box send their text when
  clicked. After each answer the agent suggests 2–4 follow-ups; in a new
  conversation (or when it suggests none) Cherry Git offers prompts that fit
  the repository: help with conflicts, explain or review the commit in
  context, review the changes or write a commit message, bring in upstream
  changes, leave a detached HEAD, summarize the branch, or what changed
  recently. Bubbles fade in one after another.
- **Context** — items pinned to the conversation show as chips above the
  text (with a remove button) and are sent with every message: commits
  (with their message, changed files, and diff, up to 400 lines per item
  and 1,500 in all, secrets masked), the uncommitted changes, branches,
  conflicts, and failed operations. Ways to pin:
  - **@ mentions** — type `@` and part of a commit id or subject, a branch
    name, "changes", or "conflicts"; pick a match with the arrow keys and
    Enter (or Tab, or a click).
  - **AI: Add to context…** in a history row's context menu.
  - **Marking rows** — Cmd-click (Ctrl-click on Windows and Linux) marks a
    history row, Shift-click marks a range. A bar at the bottom of the
    history shows how many are marked, with **Add to agent chat** and
    **Clear**.
  - **Drag and drop** — drag a history row (or any marked row, to drag all
    marked rows) onto the agent panel; the panel highlights and says how
    many commits it will add. While dragging, a bubble follows the pointer
    showing the commit's short id, or "N Commits" when several are dragged;
    it turns accent-colored over the panel and fades out on release.
  - **Explain** / **Review** in the commit details, **Ask agent** in the
    conflict resolver (which returns to the history), and **Ask agent** on
    the toast of a failed operation (pull, push, merge, rebase, stash, …),
    which pins the error and asks why it failed.
  - **AI: Summarize commit…** in a commit row's context menu pins that
    commit alone (even when other rows are marked; the marks stay), opens
    the agent panel if it is closed, and asks the agent to summarize the
    commit. It is disabled on the uncommitted-changes row.
- **Proposed commands** — the agent never runs anything itself. Each
  proposed command is a card with what it does, its status, and:
  - **Run** (the default) runs it in the background, one at a time with
    the toolbar's git operations, from the repository folder, through your
    shell. Output appears live in the card, folds away when the command
    succeeds, and stays open when it fails. Commands that need a terminal
    (editors, pagers, `git rebase -i`, `git add -p`, `git commit` without a
    message, `ssh`, …) show **Run in terminal** instead and run there.
    Credentials are asked in the app; no editor or prompt waits for input.
  - The **⋯** menu: **Run in terminal** (opens the terminal, runs it there,
    and reads its exit code when the shell reports one), **Insert into
    terminal** (types it without running), and **Copy command**.
  - **Run all steps** runs an answer's steps in order and stops at the first
    failure.
  - Destructive commands (the same rules as terminal AI assist) get a red
    card with the reason and ask "Run it anyway?" first — also within
    **Run all steps**.
  - After commands run, their results (exit code and the end of the output,
    secrets masked) go back to the agent, which says whether it worked and
    what comes next. The repository is reloaded after each run. Stopping a
    run does not ask the agent.
- **Auto-run** — the **Auto-run** switch in the panel header (saved in the
  settings, on by default) lets the agent work on its own, like a coding
  agent in a terminal: every command it proposes runs by itself, in order,
  in the background (or in the terminal when it needs one), and the results
  go straight back to the agent, which inspects, acts, fixes failures, and
  continues until it answers without commands. The header then reads
  "… · runs commands by itself", and the working line shows "Running
  commands…" with **Stop**, which ends the loop. Destructive commands still
  stop and ask "Run it anyway?". After 20 automatic rounds without a
  message from you, auto-run pauses ("Auto-run paused after many rounds")
  with **Continue**. Turning the switch on runs the last answer's waiting
  steps; turning it off lets the running command finish and leaves the rest
  for you. Reopened conversations never run old steps by themselves.
  With Auto-run off, answers whose commands only read the repository
  (`git log`, `show`, `diff`, `status`, branch and tag listing, …, also piped
  into `head`, `grep`, …; no redirection) still run by themselves; any
  command that may change something waits for **Run**.
- **File access** — the agent first answers without access to the
  repository files. When it needs them it asks: **Allow once**, **Allow
  for this chat**, or **Deny**. With access it may read files and run
  read-only git commands (`git log`, `show`, `diff`, `status`, `branch`,
  `blame`, …). The **Repository file access** and **Hide secrets** settings
  of Terminal AI apply here too. Agents whose tools cannot be limited to
  reading (OpenCode, Amp, Crush, Hermes, Kimi, Cline) never get access, and
  diffs, commit messages, command output, and error text are not sent to
  them (the panel says so).
- **Errors** — the same messages as terminal assist, plus "Stopped.", with
  **Try again** and **Dismiss**.
- **A new conversation each launch** — every time Cherry Git starts, a
  repository opens with a new, empty conversation. Switching to another
  repository and back while the app runs shows the conversation that was
  open there. **New chat** (the pencil in the header) starts another
  conversation; pinned items stay, and the previous conversation stays in
  the chat history.
- **Chat history** — the clock button in the panel header opens a menu of
  the repository's earlier conversations, most recently changed first, each
  with its first message as title and how long ago it changed ("5 minutes
  ago"); the one shown is marked **Current**. Type to search by title;
  Up/Down and Return pick a chat from the keyboard, Escape closes. Picking
  a conversation shows it again so you can continue it (what was running in
  the current one stops; it stays in the history). Steps of a resumed
  conversation never run again by themselves. The × on a row deletes that
  conversation (deleting the one shown starts a new chat). Conversations
  nothing was said in are not kept; there is no limit on how many are kept.
  They are stored in the app's data folder, one file per conversation
  (macOS `~/Library/Application Support/cherry-git/chats`, Linux
  `~/.local/share/cherry-git/chats`, Windows `%APPDATA%\cherry-git\chats`),
  at most 200 messages each. A conversation saved by an earlier version
  (one per repository) moves into the history the first time it is opened.
- **Keyboard** — ⌘I (Ctrl+I on Windows and Linux) opens the agent panel and
  moves the focus to the message box.

Limitations: background commands run through your shell as a login shell
(`zsh -l -c …`, `bash -l -c …`) on macOS and Linux and through PowerShell
or `cmd` on Windows; Windows has not been verified on Windows itself.
Background runs do not appear in the Git output tab. Dragging works within
the window only, onto a shown agent panel.

### Author photos

The history's Author column and the inspector's commit details show each
author's profile photo, found online by the author's email address. Until a
photo arrives (and for authors without one) the colored initials show; a
photo that arrives cross-fades in over the initials (200 ms).

Photos are looked up in this order, stopping at the first one found:

1. **GitHub private address** — `12345+login@users.noreply.github.com` (or
   the older `login@users.noreply.github.com`) names the GitHub account, so
   its photo is downloaded directly.
2. **GitHub commit author** — only for repositories whose `origin` remote
   (or first remote) is on github.com: GitHub's public API reports the
   account linked to one of the author's commits. GitHub allows 60 such
   requests per hour without signing in; when the limit is reached these
   lookups pause until it resets. Private repositories are skipped after
   the first try.
3. **GitLab.com** — accounts with a public email address.
4. **Gravatar**, then **Libravatar** — by the SHA-256 hash of the email
   address (the address itself is not sent).
5. **Website icon** — for work addresses, the icon of the website at the
   email's domain (for example a company logo for `ann@acme.com`). Webmail
   domains (Gmail, Outlook, …), private names (`.local`, `.internal`, …),
   IP addresses, and icons smaller than 32 px are skipped.

Bitbucket and social networks offer no public lookup by email address and
are not used.

- Each author is looked up once per session, newest commits first, four at
  a time in the background; the window never waits for them.
- Results are remembered on disk: a found photo for 30 days, "no photo
  anywhere" for 7 days. After that the author is looked up again; while
  offline or rate-limited, the remembered photo keeps showing and nothing
  is marked missing.
- Downloaded images are checked (format, at most 2048×2048 pixels),
  cropped to a centered square, and stored as 64×64 PNG files.
- **Privacy** — looking photos up sends the email addresses of commit
  authors (or their hashes, for Gravatar and Libravatar) to these services,
  and contacts the websites of work email domains. Turn off **Settings →
  Author photos → Show author photos** to show initials only; nothing is
  sent while it is off.
- Limitations: the GitHub and GitLab lookups use only github.com and
  gitlab.com (self-hosted servers are never contacted); a miss remembered
  from one repository also applies to other repositories for 7 days.

## Repositories

Cherry Git works with the Git client installed on the computer: it runs the
`git` command for everything it reads, so Git must be installed and on the
`PATH` (on macOS, the Xcode Command Line Tools `git` works). Reading never
takes Git's index lock, never asks for credentials, and runs in the
background, so the window stays responsive.

### Repository menu

Click the repository card at the top of the sidebar to open the menu:

- **Recent repositories** — the repositories you opened, each with its
  checked-out branch: first the [pinned](#managing-the-repository-history)
  ones (marked with a pin), in the order you chose, then the others, most
  recently used first (up to 10 besides the pinned ones). The open
  repository has a check mark (instead of the pin). Click one to open it; an
  unpinned one moves to the top of the unpinned ones, a pinned one keeps its
  place.
- **Manage History…** — opens [Settings](#settings) on the **History**
  category, to [pin, order, and remove](#managing-the-repository-history)
  recent repositories.
- **Open repository…** — shows the operating system's folder chooser
  (starting next to the open repository). Pick the repository folder or any
  folder inside it; the repository opens and is added to the top of the
  recent list. Cancelling does nothing.
- **Clone…** — opens the [clone dialog](#cloning-a-repository).

Opening a repository replaces what the sidebar, history, inspector, toolbar,
status bar, and window title show. If it fails, the current view stays and
an [error note](#sidebar) explains why.

The recent list is saved next to the settings file, in
`recent_repositories.toml` (schema version 2: each entry's path, whether it
is pinned, and which repository was opened last; files from version 1 load
as unpinned lists). A missing or damaged list starts empty (a warning is
logged). Repositories whose path is not valid UTF-8 are not saved in the
list.

### Managing the repository history

**Manage History…** in the repository menu opens [Settings](#settings) on
its **History** category (the category is also in the Settings sidebar, and
search finds it). It lists the recent repositories in two groups:

- **Pinned repositories** — always at the top of the repository menu and the
  Welcome screen's Recent column, in the order shown here. They do not count
  toward the 10 recent repositories and are never dropped from the list.
- **Recent repositories** — the others, most recently opened first.

Each row shows the repository's icon (its `icon.gitcherry.png`, or its
initials), its name ("(open)" after the open repository's), its folder, and
when its checked-out commit was made ("Last commit 3 days ago"). Icons and
dates are read in the background each time the page is shown (a spinner
shows meanwhile); a repository that cannot be read (moved or deleted) shows
"Not found" with a warning sign, and one without commits "No commits yet".
Its buttons:

- **Pin** / **Unpin** — pinning puts the repository last among the pinned
  ones; unpinning makes it the most recently used unpinned one (dropping the
  least recently used one if there were already 10).
- **Move up** / **Move down** (pinned only) — reorder the pinned
  repositories from the keyboard. With the pointer, drag a pinned row up or
  down (from anywhere but its buttons): the other rows slide aside to show
  where it lands, and it moves when released.
- **Remove from history** — removes the repository from the list (pinned or
  not). Its files are not touched.

Pinning, unpinning, and removing first collapse the row (180 ms); rows
arriving in a group grow in. **Clear history** (under the recent
repositories) removes every unpinned repository after a confirmation; pinned
repositories stay, and no files are deleted. Changes are saved at once; if
the list cannot be saved, a "Couldn't update the repository history" toast
says so and the list stays as it was.

### Cloning a repository

**Clone…** in the repository menu opens a dialog asking:

- **Repository URL** — any address git accepts: `https://…`, `ssh://…`,
  `git@host:user/repository.git`, or a local path. URLs starting with `-` or
  containing control characters are refused.
- **Clone into** — the folder the new repository goes in. It starts as the
  folder of the last clone (while the app runs), or else the folder holding
  the open repository (or, with none open, the most recently used one).
  **Choose…** shows the operating system's folder chooser; cancelling it
  keeps the folder.
- **Folder name** — the new folder's name, filled in from the URL as you
  type it (`repository` for `…/repository.git`) until you change it
  yourself; clearing it lets the next URL change fill it again. Names can't
  contain `/ \ : * ? " < > |`, be `.` or `..`, start or end with a space,
  or end with a dot (so they work on every supported system).

Below the name, the dialog shows the full path the repository will be
cloned into. **Clone** (or Enter) is enabled once the fields are usable;
mistakes are explained under their field, while fields that are only still
empty just keep **Clone** disabled. **Cancel**, Escape, or a click outside
the dialog closes it.

Cloning runs in the background (the window stays usable) with a "Cloning
into *name*…" toast offering **Cancel**. Git may ask for a user name,
password or token, SSH key passphrase, or whether to trust a new host, like
for a fetch. When it finishes, the new repository opens (and joins the top
of the recent list) and a "Cloned into *name*" toast confirms it. If it
fails, a toast says why (with git's own message where it has one, or that
the remote refused the credentials) and offers **Retry**, which reopens the
dialog with the same URL, folder, and name. A cancelled clone shows
"Cancelled". A failed or cancelled clone leaves no partial folder behind;
cloning into a folder that already exists and is not empty fails and leaves
that folder untouched. Several clones can be started one after another; they
run one at a time.

### Initializing a new repository

**Initialize a new repository** on the Welcome screen (or **File →
Initialize a new repository…** in the macOS menu bar) shows the operating
system's folder chooser, starting next to the open repository (or, with none
open, the most recently used one). Choose an existing folder (the chooser can
also create one) and Cherry Git turns it into an empty Git repository
(`git init`, with Git's default branch name), then opens it and adds it to the
top of the recent list; the history shows only the uncommitted changes until
the first commit. Files already in the folder are kept and show as untracked
changes. Choosing a folder that is already a repository leaves its history
untouched and simply opens it. Cancelling the chooser does nothing.

If the repository cannot be created (for example, the folder is not
writable, or Git is missing), the Welcome screen shows an error note, as
when a repository cannot be opened.

### Welcome screen

When no repository is open (always on the very first start), the Cherry Git
logo with a greeting below it, centered, replaces the history, the terminal panel, and the inspector. The
title bar, toolbar (with repository actions disabled), sidebar, and status
bar stay, so you can open a repository from the repository menu.

On macOS, **View → Welcome screen** shows it while a repository is open too:
it fades in over the main view (the history, Changes, Dashboard, or Readme),
and the inspector and terminal panel are hidden until it goes. Picking a screen in the sidebar's
workspace list fades it out again. Opening a repository from it (a recent
one, or **Open local repository…**) returns to the history; cancelling the
folder chooser keeps it. The repository reloading in the background (for
example after a branch switch) does not close it.

The logo matches the color theme (the dark-theme version on dark), and
cross-fades with the rest of the window when the theme changes.

The greeting depends on the local time of day and greets you by your first
name, for example "Good Morning, Ada!":

| Local time    | Greeting       |
|---------------|----------------|
| 05:00–11:59   | Good Morning   |
| 12:00–16:59   | Good Afternoon |
| 17:00–20:59   | Good Evening   |
| 21:00–04:59   | Good Night     |

The name is the first one found of:

1. `user.name` from your Git configuration (global or system; the
   configuration of any particular repository is not used).
2. The full name of your operating-system account.
3. Your operating-system login name.

Only the first word of that name is used ("Ada" for "Ada Lovelace"); a name
without spaces is used whole. If none is available, the greeting has no name
("Good Morning!"). The name
is looked up in the background when the app starts; the greeting fades in
once the lookup finishes, so it never changes in front of you. The time of
day is checked again whenever the window becomes active, so a window left
open overnight greets you correctly. Greetings are translated into every
supported language.

Below the greeting, two columns side by side (mirrored in right-to-left
languages; both narrow evenly in a small window) fade in with it:

- **Start** — links to begin working:
  - **Open local repository…** — picks a folder and opens it, like **Open
    repository…** in the repository menu.
  - **Clone a repository…** — opens the
    [clone dialog](#cloning-a-repository), like **Clone…** in the repository
    menu.
  - **Initialize a new repository** — picks a folder and
    [creates a new repository](#initializing-a-new-repository) in it.
- **Recent** — the recently used repositories: the pinned ones first (with a
  pin icon), then up to 10 others, most recent first; each with its name,
  its folder below it, and its checked-out branch at the end. Click one to
  open it. Without any, the column says "No recent
  repositories".

Links highlight (with a short fade) under the pointer and when focused with
the keyboard; Space or Enter activates a focused link. While a repository is
being opened, the columns are hidden and only "Opening repository…" shows.

The application version ("Version 0.1.0") is shown centered under the
columns, taken from the build.

### On startup

[Settings](#settings) → **Startup → On startup** chooses what Cherry Git
shows when it starts:

- **Welcome screen** (the default) — the Welcome screen.
- **Latest repository** — reopens the most recently used repository. If
  there is none, the Welcome screen shows; if it cannot be opened (for
  example, its folder was moved or deleted), the Welcome screen shows with an
  error note, and the repository stays in the recent list.

## Repository settings

Settings committed with the repository, so every clone shares them. Open
them with ⌘⇧, (Ctrl+Shift+, on Windows and Linux), from the repository
card's context menu, or from **Settings → Repository → Open repository
settings**. The dialog has a page list (Overview, Pull & push, Merge &
rebase, Diff & blame, Commit & other, Editor, Description links, Icon,
Profiles) and
closes with Escape,
the close button, or a click outside it.

- **Turning them on** — repository settings are on when `.gitconfig` or
  `.editorconfig` exists at the repository root. **Turn on** (Overview
  page) creates the missing files with defaults, makes this clone apply the
  shared `.gitconfig`, and stages the new files; commit them to share them.
  There is no way to turn them off once the files are committed. Cherry Git
  never commits on its own.
- **Applying in a clone** — git reads a committed `.gitconfig` only after a
  clone opts in with `git config --local include.path ../.gitconfig`. When
  a repository has shared settings this clone does not apply, a banner
  under the toolbar offers **Review**; the Overview page then shows **Apply
  to this clone** (and later **Stop applying**). Once applied, command-line
  git uses the same settings. The banner can be dismissed until the app
  restarts.
- **Safety** — Cherry Git edits only a fixed list of settings. Any other
  key found in `.gitconfig` is listed on the Overview page; keys that can
  make git run programs (`core.fsmonitor`, `core.hooksPath`,
  `core.sshCommand`, aliases, filter and diff drivers, credential helpers,
  includes, …) are marked **Can run programs** with a warning to apply the
  settings only if you trust everyone who can push. If such keys appear in
  an applied file (for example after a pull), the banner warns again.
- **Git settings** — each row shows the setting, its git key, a list of
  values (first **Not set**; Cherry Git's suggestion is marked
  "(recommended)"), the value git uses here and where it comes from
  (shared settings, this clone, your global settings, …), and **Overridden**
  when a value outside the shared settings wins in this clone.
  - Pull & push: `pull.rebase` (recommended true), `pull.ff`,
    `fetch.prune` (recommended true), `fetch.pruneTags`,
    `push.autoSetupRemote` (recommended true), `push.followTags`.
  - Merge & rebase: `merge.ff`, `merge.conflictStyle` (recommended
    zdiff3), `rebase.autoStash` (recommended true), `rebase.updateRefs`
    (recommended true), `rerere.enabled` (recommended true).
  - Diff & blame: `diff.algorithm` (recommended histogram),
    `diff.colorMoved` (recommended zebra), `blame.ignoreRevsFile`
    (recommended `.git-blame-ignore-revs`; a path inside the repository).
  - Commit & other: `commit.template` (a path inside the repository),
    `submodule.recurse`, `core.autocrlf` (with a note that a
    `.gitattributes` file is the better place for line endings).
- **Editor (EditorConfig)** — the `[*]` section of `.editorconfig`:
  `indent_style`, `indent_size`, `tab_width`, `end_of_line`, `charset`,
  `trim_trailing_whitespace`, `insert_final_newline`, `max_line_length`.
  Other sections are kept as written and edited by hand (the page says how
  many there are).
- **Saving** — every change is written at once (comments and other content
  are kept) and the file is staged. Failures show a notification.

### Description links

Rules on the **Description links** page of the repository settings that turn
text in commit messages into links, for example Jira ticket ids into links
to the tickets. They are saved in the shared `.gitconfig`, so they need
repository settings turned on, and everyone who clones the repository gets
them once the file is committed.

- **A rule** has a **Name**, a **Regular expression**, and a **Link** with
  `{value}` where the matched text goes. When the expression has a capture
  group, the first group's text goes there instead of the whole match. For
  example the expression `\b[A-Z][A-Z0-9]+-\d+\b` with the link
  `https://jira.example.com/browse/{value}` links `ABC-123`.
- **Where links show** — in the history list's Description column (the
  subject; links are accent colored and underlined, and brighten under the
  pointer) and in the commit details of the inspector (the subject and the
  rest of the message, also for stashes and commits compared with the
  working directory). Clicking a link opens it in the default browser; a
  browser that cannot be started shows a notification. In the history, a
  click on a link only opens it; clicks anywhere else on the row select,
  mark, or drag the row as before. A subject with links is laid out left
  to right.
- **Editing** — **Add link** opens an editor with the three fields and a
  **Try it** field: paste a commit message to see each match and the link
  it makes. The editor checks the rule as you type and explains what is
  wrong: an empty or duplicate name (names are compared ignoring case;
  quotes, backslashes, and surrounding spaces are not allowed), an empty,
  invalid, or too long or complex expression (at most 1,000 characters),
  or a link that is not an `http://` or `https://` address, has spaces, or
  lacks `{value}`. **Add** / **Save** is available only for a valid rule.
  Each saved rule has buttons to move it up or down, edit it, or remove it.
  The editor fades in (180 ms).
- **Order and overlaps** — when matches of several rules overlap, the one
  that starts first wins, then the longer one, then the rule higher in the
  list. At most 500 links are made in one text.
- **Safety** — only `http` and `https` links are made. The matched text is
  percent-encoded before it goes into the link, so it cannot add path
  segments, queries, or fragments. Expressions use linear-time matching
  (no backtracking), so a rule from a shared file cannot freeze the app.
  Rules that are not valid (for example after editing `.gitconfig` by
  hand) are listed with the reason and make no links.
- **Saving** — every change rewrites only the `[cherrygit-link "<name>"]`
  sections of `.gitconfig` (other content is kept) and stages the file.
  Failures show a notification.

### Repository icon

A picture shown in a circle next to the repository name on the sidebar's
repository card, set on the **Icon** page of the repository settings. It
does not need repository settings to be turned on.

- **Default** — without an icon (or when `icon.gitcherry.png` is missing or
  is not a readable image) the card shows the repository's initials, as
  before.
- **Choosing** — **Choose image…** opens the system file chooser for PNG,
  JPEG, GIF, WebP, BMP, and ICO images (up to 64 MB and 8192 pixels on a
  side; photos are turned upright from their EXIF orientation). A file
  that cannot be read shows a notification.
- **Framing** — the icon editor shows the image inside a 240 px circle with
  the rest of it dimmed around. Drag to move it; scroll, use the slider, or
  the zoom buttons to zoom (up to 8×, around the pointer when scrolling).
  The arrow keys move it and + / − zoom; **Reset** centers it again. The
  image always covers the whole circle. Zooming and resetting glide
  (180 ms); dragging follows the pointer. Escape cancels, Enter saves.
- **Saving** — **Save icon** crops the framed square from the original
  image, scales it to 128 × 128 pixels (sharp on high-density displays,
  at most about 64 KB), and writes `icon.gitcherry.png` at the repository root,
  replacing any earlier icon. The file is staged; commit it to share the
  icon with everyone who clones the repository. Cherry Git never commits on
  its own.
- **Removing** — **Remove icon** deletes the file and stages the deletion
  (a never-committed icon is simply deleted). The initials come back.
- **Updates** — the icon is read again every time the repository reloads,
  so an icon pulled from the remote, replaced, or deleted outside the app
  shows up after a refresh. New icons fade in over the initials (200 ms).
- An `icon.gitcherry.png` placed by hand may have any size up to 2048
  pixels; Cherry Git shows its centered square.

### Branch profiles

Profiles on the **Profiles** page of the repository settings mark important
local branches. They are saved in the shared `.gitconfig`, so they need
repository settings turned on, and everyone who clones the repository gets
them once the file is committed.

- **A profile** belongs to one local branch and has a **Name**, an optional
  **Subject**, an **Icon** (16 to choose from), a **Color** (12 preset
  swatches, or any color typed as `#rrggbb`), and **Ask for confirmation
  before pushing this branch**. A branch has at most one profile.
- **Adding** — **Add profile** opens an editor: choose a branch (only
  branches without a profile are offered), fill in the fields, and check
  the live preview. Problems (no branch, empty or too long name, too long
  subject, a color that is not `#rrggbb`) are shown under the preview and
  keep **Add** disabled. Icons and swatches work with the keyboard (Tab,
  then Space or Return).
- **Deleting** — each profile in the list has a delete button. A profile
  whose branch no longer exists locally is marked **No local branch has
  this name.**
- **Banner** — while a branch with a profile is checked out, a box in the
  profile's color is shown above the main content (above the history's
  column titles and every other screen), with the icon, the name in bold,
  and the subject. The text is black or white, whichever is easier to read
  on the color. It slides in and out (200 ms) when you switch branches or
  change the profile, and is hidden when HEAD is detached.
- **Push confirmation** — when the profile asks for confirmation, every
  push of that branch (Push in the toolbar or menu, Commit & Push, Commit &
  Sync after its pull, and force push) first shows a dialog with the
  profile's icon, name, and subject, asking whether to push the branch.
  **Push** (or Return) pushes; **Cancel** (or Escape) pushes nothing.
  Retrying a failed push does not ask again.
- **Saving** — every change rewrites only the `[cherrygit-profile
  "<branch>"]` sections of `.gitconfig` (other content is kept) and stages
  the file. Failures show a notification. A color or icon in the file that
  Cherry Git cannot read falls back to a default.

### EditorConfig in the diff view

The diff in the inspector follows the working tree's `.editorconfig` files
(the nearest one wins; `root = true` stops the search):

- tabs are shown `tab_width` columns wide (else `indent_size`, else 4);
- added lines ending in spaces or tabs get a red marker when
  `trim_trailing_whitespace = true`;
- a note above the diff reports added lines whose line endings differ from
  `end_of_line`, a last line without a newline when
  `insert_final_newline = true`, and a byte-order mark that does not match
  `charset`;
- `max_line_length` draws a vertical guide at that column.

## Settings

Click the gear button in the title bar (after the theme toggle) to open the settings
dialog. It appears as a card centered over the window, with everything below
the title bar dimmed behind it (the window controls stay usable).

Opening and closing are animated like iOS alerts: on opening, the dimming
fades in while the card fades in and settles from slightly enlarged (120%) to
its full size (320 ms); on closing, both fade out quickly (200 ms) without
scaling. Reopening while it fades out brings it straight back.

The card (760 × 540 px, smaller when the window is) has a sidebar at the
reading start (the right in Hebrew) with a search field and five
categories; the selected category's settings fill the rest of the card,
which scrolls when they do not fit. The card keeps its size when you switch
categories.

Every setting is a row of two columns: its title and description at the
reading start, and its control in a fixed-width column (220 px) at the
reading end (mirrored in Hebrew), so the text and the controls of all rows
line up. Lists, text fields, and segmented choices fill that column, so all
of them have the same width; buttons share one width (140 px) and, like
switches, sit flush with the column's end. The repository settings dialog
uses the same layout, with each Git setting's key and the value in use
under its description.

| Category | Settings |
| -------- | -------- |
| **General** | Appearance → Theme, Language → Language, Font → Interface font, Startup → On startup, Commits → Auto stage, Terminal → Keep terminal sessions, Terminal → Notify about agents, Updates → Include beta versions |
| **AI** | AI agent → AI agent; Terminal AI → its four settings |
| **Display** | Sidebar → Branch layout, Show Dashboard, Show Readme, Show Files; Author photos → Show author photos; History → Idle train; Status bar → Show repository size, Show directory size |
| **Storage** | Cached data sizes, Clear, Clear all |
| **Repository** | Repository settings → Open repository settings |
| **History** | Pinned repositories, Recent repositories, Clear history (see [Managing the repository history](#managing-the-repository-history)) |

- **Categories** — click one, or focus the list and use Up/Down (Home/End
  for the first/last). The highlight slides to the chosen category
  (180 ms). The dialog opens on **General**, or on **History** from
  **Manage History…** in the repository menu.
- **Search** — the search field has focus when the dialog opens, so you can
  start typing at once; **⌘F** (Ctrl+F on Windows and Linux) focuses it
  again. Typing shows the matching settings from every category, each group
  under its category name, and the sidebar shows how many settings match in
  each category (categories without matches are dimmed). A setting matches
  when every word you type appears, in any order and ignoring case, in its
  category, section, title, description, or option names (for example
  "dark", "claude", or "español" find Theme, AI agent, and Language). Words
  may be parts of words ("photo" finds Show author photos and the author
  photos cache). Search works in every interface language, on the
  translated texts. When nothing matches, "No settings match “…”" is shown.
  Clicking a category ends the search and opens it; so does clearing the
  field. The search starts empty each time the dialog opens.

- **Appearance → Theme** — **System**, **Light**, or **Dark**. Click an
  option, or focus the control and use the Left/Right arrow keys. The theme
  changes immediately (with the usual cross-fade) and is saved.
  **System** follows the OS light/dark appearance, including later changes;
  Light and Dark stay fixed. The title-bar theme toggle and this setting stay
  in sync: toggling in the title bar selects Light or Dark here.
- **Appearance → Inspector layout** — **Tabs**, **Stacked**, or
  **Floating**. Click an option, or focus the control and use the Left/Right
  arrow keys. The inspector changes immediately. The choice is remembered for
  the session only. See [Inspector](#inspector) for what each layout does.
- **Language → Language** — a dropdown list with **English (US)** (the
  default), **Español** (Spanish), **简体中文** (Chinese, Simplified),
  **हिन्दी** (Hindi), **Русский** (Russian), and **עברית** (Hebrew). Click it
  and pick a language, or focus it and use the Up/Down arrow keys (Return
  opens the list). Each language is named in itself, so you can find your way
  back whatever language is active. The change applies immediately, without a
  restart, and is saved. See [Languages](#languages).
- **Font → Interface font** — a dropdown list with **System font** (the
  default), followed by the fonts installed on this computer in
  alphabetical order. The interface sizes (13 px controls, 12 px secondary
  text, 11 px captions) are designed for a proportional interface font, so
  the system font is the default:

  | OS      | System font                                   |
  | ------- | --------------------------------------------- |
  | macOS   | SF Pro                                        |
  | Windows | Segoe UI                                      |
  | Linux   | The fontconfig `sans-serif` font (for example Cantarell, Ubuntu, or Noto Sans) |

  The chosen font applies at once to all interface text (labels, buttons,
  menus, dialogs, popups, counts and badges, shortcut hints, status texts)
  and is saved. Code-like text, meaning the terminal grid, diffs and
  conflict code, commit hashes, file paths, branch names, and the agent's
  code and command output, always uses a monospace font (VS Code's editor
  font), whatever is picked, because the terminal grid needs a fixed-width
  font:

  | OS      | Code font                                                     |
  | ------- | ------------------------------------------------------------- |
  | macOS   | Menlo, or Monaco if Menlo is not installed                    |
  | Windows | Consolas, or Courier New if Consolas is not installed         |
  | Linux   | The monospace font fontconfig is set up with (`fc-match monospace`), else DejaVu Sans Mono, Liberation Mono, or Noto Sans Mono |

  All text is drawn with the operating system's font rasterizer (CoreText
  on macOS, DirectWrite on Windows, FreeType on Linux, through Slint's Skia
  renderer), so it has the same weight and sharpness as in other
  applications. If Skia cannot start on a machine, the app falls back to
  Slint's FemtoVG renderer, whose text is lighter and softer.

  The installed fonts are read in the background when Cherry Git starts.
  Until they are read, the list holds only **System font**, cannot be
  opened, and its description says "Reading the installed fonts…". If they
  cannot be read, only the system font is offered and the description says
  so. The saved font is applied right away at startup, before the fonts are
  read. If it is no longer installed, the system font is used instead once
  the fonts are read. The saved choice is kept, so the font comes back if
  you install it again. Characters a font lacks (for example Hebrew,
  Chinese, or Devanagari) are drawn with a fallback font from the OS.
  Monospace fonts are wider than proportional ones, so picking one for the
  interface shortens long labels (with "…") sooner. The list scrolls but
  has no type-to-search.
- **Startup → On startup** — **Welcome screen** (the default) or **Latest
  repository**. Saved immediately; used the next time Cherry Git starts. See
  [On startup](#on-startup).
- **Updates → Include beta versions** — a switch, off by default. On, update
  checks also offer prerelease versions, which get new features first but
  may be less stable. Turning it on checks again right away. Saved
  immediately. See [Updates](#updates).
- **AI agent → AI agent** — a dropdown list with **None** (the default),
  **Claude**, **Codex**, **Gemini**, **Copilot**, **OpenCode**, **Qwen**,
  **Amp**, **Crush**, **Hermes**, **Kimi**, and **Cline**. The list shows
  eight rows at a time and scrolls for the rest.
  It chooses the AI coding agent Cherry Git will use for agent work on the
  repository in the background ([agent chat](#agent-chat) and [terminal AI assist](#terminal-ai-assist-)).
  Only agents installed on this computer can be picked: the others are
  dimmed, marked **Not installed**, and ignore clicks and keys. It looks
  like the Language dropdown. Click it, or focus it and press Space, Return,
  or Up/Down to open the list; in the list, Up/Down move between the
  installed agents, Return picks, Escape closes. **None**
  turns agent work off and can always be picked. See
  [AI agent detection](#ai-agent-detection).
- **Terminal AI** — settings for [Terminal AI assist](#terminal-ai-assist-):
  - **Ask the agent from the terminal** — a switch, on by default.
  - **Trigger character** — `#` (the default), `?`, `@`, `!`, `%`, `~`, or
    `:`. The hint and the request use the chosen character.
  - **Repository file access** — **Ask** (the default; the card asks the
    first time the agent needs to read files), **Always** (read without
    asking), or **Never**.
  - **Hide secrets** — a switch, on by default: masks passwords, tokens, and
    keys in the terminal output sent to the agent.
  All are saved immediately and apply to the open terminal at once.
- **Sidebar → Branch layout** — **Flat** (the default) lists each local
  and remote branch by its full name; **Folders** groups the names into
  folders at each `/` (see [Branch folders](#sidebar)). The sidebar changes at once,
  and the choice is saved immediately.
- **Sidebar → Show Readme** — a switch, on by default: offers the
  [Readme view](#readme-view) under **Dashboard** in the sidebar when the
  repository has a README. Off hides the entry (and leaves the screen for
  the Dashboard if it is shown, or History when the Dashboard is hidden
  too). Saved immediately.
- **Sidebar → Show Dashboard** — a switch, on by default: offers the
  [Dashboard view](#dashboard-view) in the sidebar. Off hides the entry
  (and shows History if the Dashboard is shown). Saved immediately.
- **Sidebar → Show Files** — a switch, on by default: offers the
  [file tree](#file-tree) entry in the sidebar. Off hides the entry (and,
  if the tree is shown, shows the sections again and closes the file
  view). Saved immediately.
- **Author photos → Show author photos** — a switch, on by default. Off
  shows initials only and stops all photo lookups; on looks the open
  repository's authors up again. Saved immediately. See
  [Author photos](#author-photos).
- **History → Idle train** — a switch, on by default: lets a little steam
  train drive up the commit graph when the app sits idle in view (see
  Idle train under the history). Off stops a trip under way. Saved
  immediately.
- **Status bar → Show repository size** / **Show directory size** — two
  switches, on by default, showing or hiding the
  [status bar](#status-bar) sizes. A hidden size is not measured; turning
  one on measures it at once. Saved immediately.
- **Repository** — names the open repository and opens its
  [repository settings](#repository-settings) (closing this dialog).
  Without a repository it says to open one and the button is disabled.
- **Storage** — how much disk space each kind of cached data uses
  ("Author photos — 3.2 MB"; "Calculating…" while it is measured), with a
  **Clear** button per kind and **Clear all** for everything in the cache
  folder. Sizes are measured each time the dialog opens, in the background.
  After clearing, photos fall back to initials and are looked up again.

  The cache folder holds only data that can be downloaded again:

  | OS      | Location                                              |
  | ------- | ----------------------------------------------------- |
  | macOS   | `~/Library/Caches/cherry-git`                         |
  | Linux   | `$XDG_CACHE_HOME/cherry-git` (usually `~/.cache/...`) |
  | Windows | `%LOCALAPPDATA%\cherry-git`                           |

  Author photos are stored under `avatars/v1/`, named by the SHA-256 hash
  of the email address (addresses never appear on disk).

Close the dialog with the close (×) button, the Escape key, or a click on the
dimmed area outside the card. While a search is typed, the first Escape
clears it and the second closes the dialog. Changes are applied as you make them, so there
is no separate Save or Cancel.

### AI agent detection

Cherry Git finds the installed agents by looking for their command-line
programs: `claude` (Claude Code), `codex` (Codex CLI), `gemini` (Gemini
CLI), `copilot` (GitHub Copilot CLI), `opencode` (OpenCode), `qwen`
(Qwen Code), `amp` (Amp), `crush` (Crush), `hermes` (Hermes Agent), `kimi`
(Kimi CLI), and `cline` (Cline CLI).

- **Where it looks** — the folders on Cherry Git's own `PATH`; on macOS and
  Linux, also the `PATH` your login shell sets up (apps started from the
  Dock, Finder, or a desktop launcher do not inherit it, so tools installed
  with Homebrew, npm, nvm, or similar would otherwise be missed); and common
  install folders (`~/.local/bin`, `~/.claude/local`, `~/.npm-global/bin`,
  `~/.bun/bin`, `~/.volta/bin`, `~/.opencode/bin`, `/opt/homebrew/bin`,
  `/usr/local/bin`; on Windows, `%APPDATA%\npm`).
- **What counts** — on macOS and Linux an executable file with the program's
  name; on Windows the name with one of the `PATHEXT` extensions (`.exe`,
  `.cmd`, …), so npm-installed agents are found.
- **When** — once when Cherry Git starts and again each time the settings
  dialog opens, in the background, so the window never pauses. Until the
  first check finishes the caption reads "Checking which agents are
  installed…" and only **None** can be picked. The login shell's `PATH` is
  read once per session (with a 5-second limit), so a tool installed into a
  brand-new folder is found after restarting Cherry Git.
- **Agent removed later** — a saved agent that is no longer installed stays
  selected, and the caption warns "The selected agent is not installed.
  Install it or choose another agent."

## Languages

The interface is available in:

| Language             | Direction     | Notes                          |
| -------------------- | ------------- | ------------------------------ |
| English (US)         | Left to right | Default; source of all texts   |
| Spanish              | Left to right | Full translation               |
| Chinese (Simplified) | Left to right | Full translation               |
| Hindi                | Left to right | Full translation (Devanagari)  |
| Russian              | Left to right | Full translation               |
| Hebrew               | Right to left | Full translation and mirroring |

Common git terms are kept in English where that is what users of the
language normally see (for example "commit" or "Rebase" in Spanish, "Fetch/Pull/Push" and
"Rebase" in Russian toolbar buttons, and
transliterated in Hindi: "कमिट", "रीबेस"); Chinese uses the established git
terms (提交, 分支, 拉取, 推送, 变基, 贮藏).

Switching the language (in [Settings](#settings)) updates every label,
tooltip, and accessible name at once.

In Hebrew the whole layout is mirrored, as is usual for right-to-left
applications:

- The sidebar moves to the right edge and the inspector to the left; the
  floating agent card sits at the bottom-left of the history.
- Rows read from right to left: menu labels, toolbar groups, status bar,
  history columns (the commit graph is mirrored too, so lanes start at the
  right), sidebar rows, tabs, and the controls in Settings.
- Labels align to the right; collapsed sidebar sections show a chevron
  pointing left.
- Pane borders, the selected commit's accent edge, and splitter dragging are
  mirrored (dragging a splitter towards the sidebar still makes it smaller).
- Left/Right arrow keys in segmented controls (theme, inspector layout) move
  to the previous/next option in reading order.

Not mirrored, on purpose:

- The macOS window controls (close, minimize, maximize) stay at the left
  edge, where macOS puts them. On Windows and Linux the caption buttons are
  mirrored like in Windows itself: they move to the left edge, with Close
  outermost.
- Code and machine text stay left to right: the diff, terminal output, Git
  output, proposed git commands, and file paths.
- Repository content (commit messages, branch names, author names, paths)
  is shown as is; it is not translated.

Limitations:

- Hebrew, Chinese, and Devanagari (Hindi) glyphs come from the operating
  system's fonts (font fallback); the app bundles no fonts. On Linux, install
  fonts covering these scripts (for example Noto Sans Hebrew, Noto Sans CJK
  SC, Noto Sans Devanagari) if text shows as boxes.
- Chinese is offered in Simplified characters only.
- Dates and numbers are not yet localized (commit dates use
  `YYYY-MM-DD HH:MM`).

## Saved settings

Preferences are remembered between sessions. Currently saved:

- **Theme** — `system` (follow the OS; the default), `dark`, or `light`.
  Toggling the theme saves an explicit `dark`/`light` choice, which then
  stays fixed even if the OS color scheme changes. Choose **System** in
  [Settings](#settings) to follow the OS again.
- **Language** — `en-US` (English, United States; the default), `es`
  (Spanish), `zh-CN` (Chinese, Simplified), `hi` (Hindi), `ru` (Russian), or `he` (Hebrew).
- **Startup** — `welcome` (the Welcome screen; the default) or
  `latest-repository`.
- **Author photos** — `author_photos = true` (the default) or `false`.
- **Branch layout** — `branch_layout = "flat"` (the default) or
  `"folders"`; unknown values load as `flat`.
- **Readme entry** — `show_readme = true` (the default) or `false`.
- **Dashboard entry** — `show_dashboard = true` (the default) or `false`.
- **Files entry** — `show_files = true` (the default) or `false`.
- **Keep terminal sessions** — `keep_terminal_sessions = true` (the
  default) or `false` (see [Bottom panel](#bottom-panel-terminal)). The
  sessions themselves are never saved.
- **Agent notifications** — `agent_notifications = true` (the default) or
  `false` (see [Agent tabs](#agent-tabs)).
- **Auto stage** — `auto_stage = false` (the default) or `true`.
- **Beta updates** — `beta_updates = false` (the default) or `true`: also
  offer prerelease versions (see [Updates](#updates)).
- **Automatic fetch** — `auto_fetch = true` (the default) or `false`, and
  `auto_fetch_interval` = `"1m"` (the default), `"5m"`, `"15m"`, or `"30m"`;
  unknown values load as `"1m"`.
- **Status bar sizes** — `status_repository_size` and
  `status_directory_size`, each `true` (the default) or `false`.
- **AI agent** — `none` (the default), `claude`, `codex`, `gemini`,
  `copilot`, `opencode`, `qwen`, `amp`, `crush`, `hermes`, `kimi`, or
  `cline`.
- **Agent auto-run** — `agent_auto_run` (`true`): the agent chat's
  [Auto-run](#agent-chat) switch.
- **Interface font** — `font = "Fira Code"`: the font family picked in
  [Settings](#settings). Absent (the default; it is not written) or empty
  means the system font. Names that are blank, longer than 256
  characters, or that contain control characters load as the default.
- **Terminal AI** — a `[terminal_assist]` table: `enabled` (`true`),
  `trigger` (`"#"`), `repo_access` (`"ask"`, `"always-read"`, or `"never"`),
  and `redact_secrets` (`true`). Missing keys take these defaults; an invalid
  trigger falls back to `#`.
- **Panel sizes** — a `[panels]` table with the sizes you dragged panels to
  (see [Resizable panes](#resizable-panes)): `sidebar_width`,
  `inspector_width`, `bottom_panel_height` (terminal), and
  `changes_list_width` in logical pixels, and `stacked_agent_share` (the
  agent's share of the Stacked inspector, in thousandths). Each key is
  optional; an absent key means the automatic size, and the table is left
  out while no panel was resized. Sizes of 0, negative, or above 16384, and
  shares outside 1–999, load as automatic.
- **File history** — a `[file_history]` table: `view` (`"diff"`, `"file"`,
  or `"blame"`) and `timeline_range` (`"1m"`, `"6m"`, `"1y"`, or `"all"`),
  the choices last made in the [file view](#file-view). Each key is
  optional; unknown values load as the defaults (`"diff"`, `"all"`), and the
  table is left out while both are the defaults.

Settings are saved in the background as soon as they change, so the app never
pauses while writing. They are stored in a small, human-readable file:

| OS      | Location                                                  |
| ------- | --------------------------------------------------------- |
| macOS   | `~/Library/Application Support/cherry-git/settings.toml`  |
| Linux   | `$XDG_CONFIG_HOME/cherry-git/settings.toml` (usually `~/.config/...`) |
| Windows | `%APPDATA%\cherry-git\settings.toml`                      |

The main window's size and position live in `window_state.toml` in the same
folder (see [Window size and position](#window-size-and-position)):

```toml
version = 1

[window]
x = 192          # top-left corner, physical pixels (absent on Wayland)
y = 108
width = 1536     # content size, logical pixels, when not maximized
height = 864
maximized = false
```

```toml
version = 1
theme = "dark"
language = "he"
startup = "latest-repository"
author_photos = true
status_repository_size = true
status_directory_size = true
ai_agent = "claude"
font = "Fira Code"

[terminal_assist]
enabled = true
trigger = "#"
repo_access = "ask"
redact_secrets = true
```

Behavior and limitations:

- Missing file → defaults. Delete the file to reset all settings.
- Damaged or unreadable file → the app starts with defaults (a warning is
  logged) and replaces the file the next time a setting changes.
- Unknown values (for example a theme name or language from a newer version)
  fall back to their default. Files saved before the language setting existed
  load as English (US); files without `startup` start on the Welcome screen;
  files without `author_photos` show author photos; files without
  `status_repository_size` or `status_directory_size` show both sizes; files without
  `ai_agent` (or with an unknown agent) have no agent selected.
- If a setting cannot be saved (for example, the disk is full or read-only),
  a warning is logged; the app keeps working with the new setting for the
  current session. No message is shown in the UI yet.
- On a system with no per-user configuration directory, settings last only
  for the current session.
