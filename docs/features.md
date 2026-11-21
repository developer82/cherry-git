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
  The app starts in the OS color scheme; the choice is not saved between
  sessions.

Drag empty space in the bar to move the window. Double-click empty space to
maximize or restore it. On macOS, double-clicking the top part of the bar
follows the system setting ("Double-click a window's title bar to"), like
other Mac apps.

## Home screen

Shows a greeting loaded in the background, with loading and error states.
