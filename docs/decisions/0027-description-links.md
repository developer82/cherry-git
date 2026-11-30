# ADR 0027: Description links

- Status: Accepted
- Date: 2026-11-30

## Context

Commit messages reference tickets and issues (`ABC-123`, `#42`). Users want
those references to be links in the commit details, configured per
repository: a name, a regular expression, and a link with a placeholder for
the matched text. A team configures this once, so the rules should travel
with the repository. The commit details showed only the subject, so most
references (usually in the body) were not visible at all.

Rules come from a committed file that anyone who can push may change, so
they are untrusted input: a pattern must not be able to hang the UI, and a
link must not be able to open anything but a web page.

## Decision

- **Storage.** Rules live in the shared `.gitconfig` (ADR 0017), one section
  per rule, in list order:

  ```ini
  [cherrygit-link "JIRA"]
  	pattern = "\\b[A-Z][A-Z0-9]+-\\d+\\b"
  	url = "https://jira.example.com/browse/{value}"
  ```

  Git ignores `cherrygit*` sections. Changing rules rewrites only these
  sections (shared `replace_sections` helper, also used by tag folders) and
  stages the file. Adding rules needs repository settings to be on.
- **Placeholder.** `{value}` is replaced by the first capture group when the
  pattern has one, else by the whole match. The value is percent-encoded
  (everything but RFC 3986 unreserved characters), so a match cannot change
  the link's structure.
- **Validation (domain, `DescriptionLink`/`DescriptionLinks`).** Names are
  non-empty, at most 100 characters, without `"`, `\`, control characters,
  or surrounding spaces, and unique ignoring case. Patterns are at most
  1,000 characters and compile with the `regex` crate under a 256 KiB size
  limit. Links must contain `{value}` and be `http`/`https` addresses
  (`is_web_link`). Rules read from the file are kept even when invalid, so
  they can be fixed; they make no links.
- **Matching.** `DescriptionLinks::find_links` runs every valid rule
  (regexes compiled once, when the rules load), keeps non-empty matches,
  sorts them by start (longer first, then earlier rule), drops overlaps, and
  caps the result at 500 links per text.
- **Matching engine.** The `regex` crate guarantees linear-time matching
  (no backreferences or look-around), so shared patterns cannot cause
  catastrophic backtracking. It is new to the domain crate but was already
  in the dependency graph.
- **Display.** `ChangeDetails` gains `body` (`git show -s --format=%b`). The
  GUI presenter turns the subject and each body line into inline Markdown
  for Slint `StyledText`: plain parts are escaped, matches become
  `[text](<url>)`, and indentation becomes no-break spaces. Clicks go
  through `HistoryBridge.description-link-clicked` to the existing
  `OpenLink` use case, which opens only web links, off the UI thread.
- **History rows.** `StyledText` accepts every click, even off its links,
  so it cannot share a row with row selection. History subjects are cut
  into `MessagePart`s (plain text or link) when the history or the rules
  change, not on every render. The row draws them as separate `Text`
  pieces; link pieces carry their own `TouchArea`. The row's content sits
  inside the row's `TouchArea`, which lets children handle a click first:
  a link piece takes it, plain pieces ignore it and the row selects, marks,
  or drags as before.
- **Layers.** Domain: `DescriptionLink`, `DescriptionLinks`, `LinkSpan`.
  Application: query `LoadDescriptionLinks`, command
  `ChangeDescriptionLinks` (add, update, remove, move). GUI: the Description
  links page of the repository settings dialog
  (`repo_settings_controller/description_links.rs`) with live validation and
  a sample-text preview.

## Alternatives considered

- **Store rules per clone** (`.git/config` or app data). Works without
  shared settings, but every teammate would have to set the rules up again.
- **Several placeholders** (`{1}`, `{2}`, named groups). More flexible, but
  one value covers ticket ids and issue numbers and is easier to explain.
- **Backtracking regex engine** (`fancy-regex`). Supports look-around but
  can take exponential time on hostile patterns from a shared file.
- **`StyledText` in history rows.** Simpler, but it swallows clicks on
  plain text, so rows could no longer be selected by clicking the subject.

## Consequences

- Each commit selection runs one more git process for the body.
- Linked history subjects are laid out left to right as pieces; a
  right-to-left subject with links may show its pieces in the wrong order,
  and elision is per piece.
- Link presentation is recomputed on each render; patterns are compiled
  only when rules load, and messages are short.
- Patterns use Rust `regex` syntax, which differs from PCRE (no
  look-around or backreferences); the editor reports such patterns as
  invalid.
