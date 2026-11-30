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
- **Links in history rows too.** A click there selects the row; links would
  compete with selection and need hover targets in a virtualized list.

## Consequences

- Each commit selection runs one more git process for the body.
- Link presentation is recomputed on each render; patterns are compiled
  only when rules load, and messages are short.
- Patterns use Rust `regex` syntax, which differs from PCRE (no
  look-around or backreferences); the editor reports such patterns as
  invalid.
