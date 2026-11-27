# ADR 0023: Native menu bar and application name on macOS

- Status: Accepted
- Date: 2026-11-27

## Context

macOS applications show their menus in the system menu bar at the top of the
screen, with an application menu named after the app next to the Apple logo.
Cherry Git drew its menus (File, Edit, View, Repository, Branch, Help) as
labels in its own title bar on every OS, and when run outside an `.app`
bundle (for example with `cargo run`) macOS named it after the executable,
`cherry-git`.

Slint 1.19 has a `MenuBar` element. With the winit backend on macOS it
becomes the native menu bar (through `muda`), and Slint adds the standard
application menu (About, Services, Hide, Quit); `MenuItem` roles place
items such as Settings in it. On other platforms, and in the headless test
backend, a `MenuBar` is drawn inside the window. A `MenuBar` may be
conditional (`if cond: MenuBar { … }`).

AppKit names the application menu after `CFBundleName` from the main bundle's
information. An executable without a bundle can carry that information in a
`__TEXT,__info_plist` section, which the bundle APIs read.

## Decision

- **Infrastructure.** Each platform module declares `NATIVE_MENU_BAR`
  (`true` on macOS only); `WindowBackend` reports it.
- **App.** `bootstrap::menu_bar_placement` maps it to the GUI's
  `MenuBarPlacement` (`InWindow` or `Native`), passed to `gui::run`.
  `crates/app/build.rs` generates an `Info.plist` (name "Cherry Git",
  version from Cargo) and links it into the macOS executable's
  `__TEXT,__info_plist` section.
- **GUI.** `MainWindow.native-menu-bar` (set from `MenuBarPlacement`)
  enables a conditional `MenuBar` and hides the title bar's menu labels.
  The menus only hold actions the window already has, calling the existing
  callbacks; Settings uses the `preferences` role. Menus without items are
  left out, since macOS hides empty menus. The property defaults to `false`,
  so GUI tests keep the in-window title bar.

## Alternatives considered

- **`Platform.os == macos` in Slint.** Simpler, but GUI tests on a macOS
  host would then draw Slint's in-window menu bar (the testing backend has
  no native one), changing the layout under test, and the choice would not
  come from the platform layer.
- **Calling AppKit to rename the process** (`NSProcessInfo.processName`).
  Needs `unsafe` Objective-C calls and does not change the name
  LaunchServices reports.
- **Shipping only an `.app` bundle.** Packaging does not exist yet, and
  development runs would still show `cherry-git`.

## Consequences

- On macOS the menu bar reads "Cherry Git  File  View  Repository  Branch";
  Windows and Linux are unchanged.
- In unbundled runs LaunchServices still reports the executable name, so the
  default "About", "Hide", and "Quit" items that Slint builds from it read
  "cherry-git". A future `.app` bundle needs its own `Info.plist` with the
  same name, which fixes these labels too.
- New menu items must call existing callbacks and be translated in the
  `MainWindow` context.
