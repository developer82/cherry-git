# ADR 0022: Remembered window size and position

- Status: Accepted
- Date: 2026-11-27

## Context

The main window should reopen with the size, position, and maximized state
it had when the app quit. Without saved state it should cover 80% of the
primary display, centered. Choosing that geometry needs the connected
displays, which winit 0.30 only lists while its event loop runs, while the
window must get its geometry before it first appears so it does not jump.

Slint creates the native window lazily, when the event loop starts
(`ApplicationHandler::resumed`). The winit backend's
`CustomApplicationHandler` (Slint `unstable-winit-030`, already used for the
window attributes hook) sees `resumed` before Slint creates its windows, and
sees every window event and the loop's exit.

## Decision

- **Domain.** `WindowGeometry` (frame position in physical desktop pixels,
  optional for Wayland; content size in logical pixels; maximized),
  `WindowObservation`, and `Display`. `initial_window_geometry` chooses the
  starting geometry: saved geometry when at least the top 100×40 physical
  pixels are on a display, otherwise centered on the primary display; 80%
  of the primary display without saved geometry; sizes limited to the
  display. `WindowGeometry::remember` keeps the un-maximized geometry while
  the window is maximized and ignores minimized and full-screen states.
- **Application.** `WindowStateStore` port, `LoadWindowState` query, and
  `RememberWindowState`, which follows observations and saves only when the
  geometry changed.
- **Infrastructure.** `TomlWindowStateStore` writes a versioned
  `window_state.toml` next to the settings file (atomic replacement;
  malformed files load as "nothing saved"). A platform-neutral
  `WindowPlacementHandler` (`platform/window_placement.rs`) lists the
  displays in `resumed` (primary first) for `DisplayRequests`, reports
  `Moved`/`Resized` window events as observations, and reports the loop's
  exit.
- **GUI.** `run` takes a `PlacementSource`; the window registers a listener
  that applies the geometry (`set_size`, `set_position`, `set_maximized`)
  before it is shown. The GUI does not depend on infrastructure.
- **App.** The composition root loads the saved geometry synchronously at
  startup (a tiny read, like the settings), connects the handler to
  `RememberWindowState`, and saves when the event loop exits.

## Alternatives considered

- **Store the geometry in `settings.toml`.** Rejected: it is machine state,
  not a preference, changes often, and would be rewritten with every
  setting.
- **Place the window after it is shown.** Rejected: the window would
  visibly jump from its default size and place.
- **Track geometry with `WinitWindowAccessor::on_winit_window_event`.**
  Rejected: a window has a single such filter, already used for activation.
- **Save on every move and resize.** Rejected for now: saving once at exit
  is enough for non-critical state and avoids writes during drags.

## Consequences

- A crash or forced kill loses changes made to the window since startup;
  the previous geometry is used next time.
- Positions use winit's physical desktop coordinates; on macOS with displays
  of different scale factors these are approximate, but a window off every
  display is recentered.
- The code depends on Slint's `unstable-winit-030` API (pinned to `~1.19`).
