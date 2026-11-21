# ADR 0002: Frameless main window and design-reference color tokens

- Status: Accepted
- Date: 2026-11-21

## Context

The design reference (`docs/Git Client Design Mock.html`) shows a custom
38px title bar with window controls, menu labels, the window title, a layout
switcher, and a theme toggle, rendered in the app's own dark and light color
sets. ADR 0001 took colors from Slint's `Palette`, which does not match the
reference.

## Decision

- `ui/components/title_bar.slint` is the window chrome on every OS:
  - Dragging the bar moves the window (Slint 1.19 `WindowMoveArea`).
  - Double-clicking empty bar space toggles maximize.
  - Close / minimize / maximize buttons call `slint::Window` APIs from Rust
    (`gui::bindings::perform_window_action`).
- The native frame differs per OS, chosen in
  `infrastructure/src/platform/` through a winit window-attributes hook
  (`install_window_backend`, called by the `app` composition root before any
  window exists; the GUI receives the result as `gui::WindowFrame`):
  - **macOS — native overlay.** A titled window with a transparent,
    full-size title bar; native title and buttons hidden. The OS provides
    rounded corners, the shadow, edge resizing, and the animated zoom used for
    maximize. `no-frame` stays `false`. AppKit still handles double-clicks
    in the native title-bar strip (top 28px) itself, honoring the user's
    "double-click a window's title bar" setting; the app's double-click
    handler only acts below that strip, so maximize is never toggled twice.
  - **Windows — frameless** (`no-frame: true`) with
    `CornerPreference::Round` (DWM rounds corners on Windows 11; ignored on
    Windows 10). Edge resizing comes from winit.
  - **Linux/other — frameless** with a transparent window; the app clips its
    own rounded corners (`Theme.radius-window`, square when maximized or
    full screen). Needs a compositing window manager.
- This uses Slint's `unstable-winit-030` feature (enabled only by
  `infrastructure`). Because that API may change in Slint minor releases,
  `slint`/`slint-build` are constrained to `~1.19`.
- Window controls gray out while the window is inactive, like macOS.
  Slint does not expose window activation publicly, so
  `infrastructure::platform::observe_window_activation` reads winit
  `Focused` events; `app` passes it to `gui::run` as an `ActivationSource`
  closure, keeping `gui` independent of `infrastructure`.
- Light/dark switches cross-fade: color tokens blend dark and light values by
  `Theme.dark-amount`, which `MainWindow` animates (250 ms, ease-in-out) and
  pushes into the global through a `changed` handler, because Slint globals
  cannot hold animations.
- Colors are design tokens in `ui/themes/theme.slint` (`Theme` global),
  converted from the reference's oklch values to sRGB hex, with a dark and a
  light set. `Theme.dark` follows `Palette.color-scheme`, so the app starts in
  the OS scheme. The theme toggle calls `MainWindow.set-color-scheme`, which
  overrides `Palette.color-scheme` so std widgets stay consistent.
- Title bar state (theme, selected layout, repository name) is presentation
  state owned by the UI thread in `gui::app`; transitions are pure functions
  in `gui::presenters::title_bar`. The repository name is mocked
  (`MOCK_REPO_NAME`) until repository loading exists.
- GUI tests use the headless `i-slint-backend-testing` backend (dev-dependency,
  pinned to the exact Slint version) to exercise window wiring without a
  display.

## Alternatives considered

- Keep the native frame and render the bar as an in-window header: simpler,
  but duplicates OS controls and diverges from the design.
- Keep `Palette` colors: cannot match the reference.
- `changed` handler to sync the color scheme: Slint runs `changed` handlers
  deferred, so the scheme would lag one event-loop pass and is harder to test;
  a public function is synchronous.

## Consequences

- macOS: native traffic lights and the full-screen button are hidden (the app
  draws its own controls); zoom fills the visible screen area (excluding menu
  bar and Dock). The system menu bar still shows the default app menu.
- Windows and Linux: whether maximize animates depends on the OS/compositor;
  the app does not animate the window frame itself. Not yet verified on
  those systems.
- Linux: moving and resizing depend on the compositor (X11/Wayland support
  via winit); without compositing, rounded corners show the transparent
  background as black or square.
- Rapid double-clicks on app controls inside the native strip (e.g. the
  theme button) also reach AppKit and may zoom the window.
- Slint element debug info is emitted for debug-profile builds
  (`crates/gui/build.rs`) so GUI tests can find elements by accessible label;
  release builds omit it.
- `infrastructure::platform::install_window_backend` and
  `observe_window_activation` need a real display and winit window and are
  not unit-tested (like `app/src/main.rs`); the per-OS attribute hooks are.
- The bar's menus are labels only until menus are implemented.
