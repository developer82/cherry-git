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

### Title bar

The 38px bar at the top of the window contains, from left to right:

- **Window controls** — close (red), minimize (yellow), and maximize/restore
  (green), vertically centered in the bar, with a glassy look (gradient,
  highlight, thin rim). Hovering the group fades in macOS-style symbols (×, −,
  and two diagonal arrows). While the window is not focused the controls are
  gray; hovering them fades their colors back in. Closing the window quits
  the app.
- **Menus** — File, Edit, View, Repository, Branch, Help. Currently labels
  that highlight on hover; they do not open menus yet.
- **Window title** — "Cherry Git — *repository name*". The repository name is
  currently a placeholder (`orbit-api`).
- **Layout switcher** — choose the inspector layout: **A Tabs**,
  **B Stacked**, or **C Floating**. Click an option, or focus the control and
  use the Left/Right arrow keys. The choice is remembered for the session only;
  the layouts themselves are not implemented yet.
- **Theme toggle** — switches between dark and light themes with a short
  (250 ms) color cross-fade (sun icon in dark mode, moon icon in light mode).
  The choice is saved and restored the next time the app opens. Until the
  theme is toggled for the first time, the app follows the OS color scheme.

Drag empty space in the bar to move the window. Double-click empty space to
maximize or restore it. On macOS, double-clicking the top part of the bar
follows the system setting ("Double-click a window's title bar to"), like
other Mac apps.

### Toolbar

The 50px bar under the title bar holds repository actions. The actions are
**not implemented yet**: clicking them only writes a log entry.

- **Branch selector** — shows the checked-out branch (currently the
  placeholder `main`).
- **Fetch**, **Pull**, **Push** — Push shows a badge with the number of
  unpushed commits (currently the placeholder `1`); the badge is hidden when
  there is nothing to push.
- **Branch** (create), **Merge**, **Rebase**.
- **Stash**, **Pop**.
- **Filter field** — "Filter commits, authors, SHAs". You can type in it, but
  it does not filter anything yet. The shortcut hint shows ⌘K on macOS and
  Ctrl+K elsewhere; the shortcut itself is not wired yet.
- **Terminal** and **Agent** toggles — outlined buttons that switch between
  on (accent colored) and off. Both start on. The panels themselves do not
  exist yet, so only the button state changes (session only).

All buttons can be reached with Tab and pressed with Space or Enter. When the
window is narrower than 1180px, buttons show icons only (their names remain
available to screen readers).

### Status bar

The 26px bar at the bottom of the window summarizes the repository state.
Repositories cannot be opened yet, so all values are placeholders.

- **Branch** — the checked-out branch (currently `main`, matching the
  toolbar).
- **Ahead / behind** — commits ahead of and behind the upstream branch, shown
  as `↑1 ↓0`.
- **Changes** — number of changed files and how many are staged, e.g.
  "3 changes · 2 staged".
- **Keyboard hints** — "⌘J terminal · ⌘I agent · ↑↓ navigate" on macOS, with
  Ctrl instead of ⌘ elsewhere. The shortcuts themselves are not wired yet. In
  narrow windows the hint is shortened with an ellipsis.
- **Agent status** — a dot plus "Agent ready" (green dot) or
  "Agent unavailable" (gray dot); the text always states the status.

Each item has a screen-reader label (e.g. "1 ahead, 0 behind").

## Home screen

Shows a greeting loaded in the background, with loading and error states.

## Saved settings

Preferences are remembered between sessions. Currently saved:

- **Theme** — `system` (follow the OS; the default), `dark`, or `light`.
  Toggling the theme saves an explicit `dark`/`light` choice, which then
  stays fixed even if the OS color scheme changes.

Settings are saved in the background as soon as they change, so the app never
pauses while writing. They are stored in a small, human-readable file:

| OS      | Location                                                  |
| ------- | --------------------------------------------------------- |
| macOS   | `~/Library/Application Support/cherry-git/settings.toml`  |
| Linux   | `$XDG_CONFIG_HOME/cherry-git/settings.toml` (usually `~/.config/...`) |
| Windows | `%APPDATA%\cherry-git\settings.toml`                      |

```toml
version = 1
theme = "dark"
```

Behavior and limitations:

- Missing file → defaults. Delete the file to reset all settings.
- Damaged or unreadable file → the app starts with defaults (a warning is
  logged) and replaces the file the next time a setting changes.
- Unknown values (for example a theme name from a newer version) fall back
  to their default.
- If a setting cannot be saved (for example, the disk is full or read-only),
  a warning is logged; the app keeps working with the new setting for the
  current session. No message is shown in the UI yet.
- On a system with no per-user configuration directory, settings last only
  for the current session.
