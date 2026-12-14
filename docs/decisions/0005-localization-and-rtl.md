# ADR 0005: Localization and right-to-left layout

- Status: Accepted
- Date: 2026-11-21

## Context

The interface must be available in English (US, the default), Hebrew,
Spanish, Chinese (Simplified), Hindi, and Russian, selectable in Settings, applied
without a restart, and remembered. Hebrew is written right to left, so the
layout must be mirrored; the others are left to right. UI strings were
already wrapped in `@tr(...)` in the `.slint` files.

Slint 1.19 (pinned) offers gettext translations bundled at build time
(`CompilerConfiguration::with_bundled_translations`) and switched at run time
(`slint::select_bundled_translation`), with `@tr` bindings re-evaluated
live. Its text shaping handles bidirectional text, but it has no layout
direction or mirroring support.

## Decision

- **Language is a user setting.** `domain` has a `Language` value object
  (`EnglishUs` default, `Spanish`, `ChineseSimplified`, `Hindi`, `Russian`,
  `Hebrew`)
  with its BCP 47 code and `TextDirection`; `UserSettings.language` is saved
  as `language = "en-US" | "es" | "zh-CN" | "hi" | "ru" | "he"` in the
  settings file (additive; schema stays version 1, see ADR 0003).
- **Translations are bundled gettext catalogs.** English (US) is the source
  language of the `@tr` strings. `crates/gui/translations/cherry-git-gui.pot`
  is the extracted template (`slint-tr-extractor`, default context = component
  name) and `translations/<folder>/LC_MESSAGES/cherry-git-gui.po` are the
  catalogs (`es`, `zh_CN`, `hi`, `ru`, `he`; gettext folder names, mapped from the
  domain language in `gui::bindings::locale`). `build.rs` bundles them; nothing is read from disk at run time.
  A unit test fails when a template string is missing or empty in any
  catalog, or a catalog declares the wrong language or plural forms.
- **Applying a language** (`gui::bindings::apply_language`, UI thread):
  select the bundled translation (`""` for English) and set the
  `Locale.rtl` global. If selection fails, fall back to English and log.
  This runs at startup before the window is shown, and when the user picks a
  language; the choice is then saved through the existing `SettingsWriter`.
- **Mirroring is explicit, driven by `Locale.rtl`:**
  - `DirectionalRow`, a `FlexboxLayout` whose `flex-direction` is `row` or
    `row-reverse`, replaces `HorizontalLayout` for rows, with reading-relative
    `padding-start`/`padding-end`.
  - The three main panes are positioned explicitly (sidebar/inspector swap
    sides); splitters flip their position and drag direction.
  - Absolute `x` positions, one-sided borders/paddings, and stretched text
    alignment (`Locale.text-start`/`text-end`) depend on `Locale.rtl`.
  - Collapsed chevrons rotate; the commit graph cell is mirrored with
    `transform-scale-x: -100%` (set where the cell is used, since transforms
    on a component's root element are ignored).
  - Not mirrored: macOS window controls (stay in the OS position), and content that
    reads left to right (diff, terminal, proposed commands, file paths) —
    these keep `HorizontalLayout`. Windows-style caption buttons (Windows
    and Linux) are mirrored, as Windows mirrors them.
- **Language names are shown in themselves** ("English (US)", "Español",
  "简体中文", "हिन्दी", "Русский", "עברית") and are not translated. They are
  offered in a dropdown list (std `ComboBox`), which scales to more
  languages and has keyboard and screen-reader support built in.

## Alternatives considered

- **Mirroring the whole window with a negative scale transform** and
  counter-flipping every text and image: fewer layout edits, but every
  `Text`/`Image` needs a counter-transform, code areas need to be
  un-mirrored twice, and it depends on renderer transform support.
- **Duplicating rows under `if Locale.rtl`**: doubles the markup and lets
  the two variants drift apart.
- **Text-only RTL** (translate and right-align, no mirroring): much smaller,
  but not a real right-to-left interface; rejected by the product owner.
- **Loading `.po`/`.mo` files at run time with gettext**: needs the files to
  be installed next to the binary on every OS and a native gettext
  dependency; bundling keeps a single self-contained binary.
- **Applying the language after a restart**: simpler state handling, worse
  experience; Slint supports switching live.

## Consequences

- `FlexboxLayout` sizes items from their layout constraints, not from a
  component's own `height:`/`width:`, and it does not allow children to set
  `y`. Fixed-size components therefore declare `min-*`/`max-*` sizes, and
  centered children use `cross-axis-self-alignment`. Unlike
  `HorizontalLayout`, every item may shrink when a row is too narrow, so
  texts that must not elide early get a `min-width`.
- New UI must follow the conventions in `AGENTS.md` (`@tr` + a translation
  in every catalog, `DirectionalRow`, `Locale`-aware positions) and be checked in
  both languages.
- Hebrew, Chinese, and Devanagari glyphs rely on OS font fallback (Linux
  may need Noto fonts installed). Chinese is Simplified only. Dates and numbers are not
  localized yet. Repository content (commit messages, names) is not
  translated.
- Only macOS was checked visually; Linux and Windows rendering of Hebrew,
  Chinese, Hindi, and mirrored layouts still needs a manual check on those
  systems.
