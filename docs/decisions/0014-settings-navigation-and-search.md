# ADR 0014: Settings dialog categories and search

- Status: Accepted
- Date: 2026-11-26

## Context

The settings dialog was one scrolling card with eight sections and fourteen
settings, and more settings are planned. Finding one meant scrolling past
the rest. Users should be able to navigate the settings quickly and search
them. The texts to search are translated in Slint (`@tr`), in six
languages, while matching rules belong in Rust (AGENTS.md §4). Slint 1.19
strings offer `to-lowercase`, `starts-with`, and `replace-all`, but no
`contains`.

## Decision

- **Sidebar categories.** The card (760 × 540 px, fixed so it does not
  jump) has a category sidebar at the reading start: General (Appearance,
  Language, Startup), AI (AI agent, Terminal AI), Display (Author photos,
  Status bar), Storage. The existing sections stay as overline groups
  inside each category. The selected category and the search text are
  presentation state kept in Slint, in the element recreated each time the
  dialog is presented, so both start over on every opening.
- **Matching in Rust through a pure-callback global.** `SettingsSearch`
  (`ui/components/settings/settings_search.slint`) declares
  `active(query)` and `matches(query, text)`; Rust implements them with
  `presenters::settings_search::{is_search_active, matches_query}`: every
  whitespace-separated word must be a case-insensitive (Unicode lowercase)
  substring of the text. Slint passes each setting's translated category,
  section, title, caption, and option names, defined once per setting as
  properties that are shown by its row and searched.
- **One set of rows for both modes.** A row shows when its category is
  selected (no search) or when it matches (search); rows are created with
  `if`, since invisible elements still take layout space. Search results
  are grouped under category headings, the sidebar shows match counts, and
  an empty state appears when nothing matches.
- The `SettingsDialog` properties and callbacks used by `app.slint` and
  Rust are unchanged.

## Alternatives considered

- **Collapsible sections (accordion)** in the existing narrow card: less
  change, but still one long list as settings grow, and search results
  would have to expand sections.
- **Matching in Slint** with `replace-all` (text without the query differs
  from the text): works, but puts the matching rules in markup and cannot
  be unit tested without a window.
- **A Rust-owned settings index** (ids, categories, texts) sent as a model:
  Rust would need the translated texts, which live in the Slint catalogs.

## Consequences

- A new setting needs its texts as properties, a `hit-…` property, and its
  place in its category's count (`…-hits`) in `settings_dialog.slint`.
- Cache kinds are searched together (`hit-caches`); a new `CacheKind`'s
  title must be added there.
- Matching is substring-based: no fuzzy matching or diacritic folding
  ("espanol" does not find "Español").
