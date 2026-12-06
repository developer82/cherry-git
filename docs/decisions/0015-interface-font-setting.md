# ADR 0015: Interface font setting

- Status: Accepted
- Date: 2026-11-26

## Context

Users want to choose the font of the whole interface. The first version
made VS Code's editor font the default (Monaco, Consolas, the Linux
monospace font). In use, it looked too large and unprofessional: monospace
fonts give every glyph the width of an "M" and have a taller x-height, and
the interface size tokens (13 px controls, 12 px secondary, 11 px captions)
are tuned for proportional fonts. VS Code itself uses the system UI font
for its interface and the monospace font only in the editor. The design
reference uses a proportional font (Geist) for the interface and a
monospace one (Geist Mono) for code.

Slint takes a single family name (`default-font-family`); an empty name
means the platform's interface font. It cannot resolve the generic
`monospace` alias everywhere (ADR 0008), and offers no API that lists
installed fonts. Reading every installed font is too slow for the UI thread
or before the window shows.

## Decision

- **Two fonts.** Interface text uses `Theme.font-family-ui`: the user's
  pick, or empty for the **system font** (SF Pro, Segoe UI, the fontconfig
  sans-serif font). Code-like text (terminal grid, diffs, code, hashes,
  paths, branch names) uses `Theme.font-family-mono`, VS Code's editor font,
  whatever the user picks. Interface text that used to be mono for style
  (counts, badges, meta text, key hints) follows the interface font.
- **Domain:** a validated `FontFamilyName` and a `FontPreference`
  (`Default` = system font, or `Family`) stored in `UserSettings.font`. The
  pure `choose_default_font` picks the first installed candidate, ignoring
  case.
- **Application:** a `FontCatalog` port (installed family names, and the
  platform's monospace candidates). The `ListFonts` query returns a sorted,
  deduplicated `FontCatalogSnapshot` with the resolved monospace family.
  `FontCatalogSnapshot::resolve` returns `None` (the system font) for the
  default, or for a pick that is no longer installed, without changing the
  saved preference.
- **Infrastructure:** `SystemFontCatalog` lists installed families with
  `fontdb`. Slint already pulls it in through `usvg`, so it adds no new code;
  only the `std` and `fs` features are enabled. The monospace candidates
  live in the platform modules: Menlo, Monaco (Menlo first since the agent
  tabs, ADR 0033: Monaco lacks the symbols and block elements agents
  print); Consolas, Courier New; and on
  Linux `fc-match -f '%{family[0]}' monospace` (fixed arguments) followed by
  common monospace families.
- **Persistence:** an optional `font` key in `settings.toml`, written only
  for a picked family. As with earlier keys, the schema version is not
  bumped.
- **GUI:** `MainWindow.default-font-family` binds to `Theme.font-family-ui`.
  At startup the saved pick is applied immediately. `FontController` scans
  on a dedicated `font-scan` worker, then fills the dropdown and applies the
  resolved interface and monospace families. The translated "System font"
  item comes from a Slint global (`FontTexts.system-label`), the same idea
  as `ToastTexts`. Rust rebuilds the list when the language changes.
  Popups have no font of their own, so they follow the window.
- `UserSettings` loses `Copy` because it now holds a `String`. The GUI keeps
  it in a `RefCell` instead of a `Cell`.

## Alternatives considered

- **VS Code's editor font as the interface default:** tried first and
  rejected. It looked oversized at the existing sizes and unlike native
  apps.
- **Bundling Geist and Geist Mono (as in the design mock):** looks the same
  on every OS and matches the mock, but ships extra font files (SIL OFL,
  about 200–400 KB). It can be added later as an option.
- **Free-text family field:** simpler, but typos fall back silently and the
  user cannot see what is installed.
- **Scanning before the window shows:** exact fonts from the first frame,
  but delays startup.
- **The `fontconfig` feature of fontdb for Linux:** adds a parser and does
  not expose fontconfig's alias preferences. `fc-match` gives the
  configured answer directly.

## Consequences

- With the defaults, the interface looks native on every OS, and code keeps
  a fixed-width font.
- The code font can change once the scan finishes (on Linux, or when Monaco
  or Consolas is missing), usually well under a second after start.
- Picking a monospace font for the interface makes labels wider, so texts
  that do not fit are shortened.
- The font list has no type-to-search yet. Interface and code font sizes are
  fixed tokens; there is no size setting yet.
- The Linux `fc-match` path and the Windows fallback are covered by tests
  that run only on those OS runners.
