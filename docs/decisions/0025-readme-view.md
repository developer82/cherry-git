# ADR 0025: Readme view

- Status: Accepted
- Date: 2026-11-28

## Context

Users asked for a **Readme** entry under **Dashboard** in the sidebar,
shown when the open repository has a `readme.md` (in any case), that opens
a screen with the README as formatted Markdown. A setting hides the entry.
Clicking a web link should open it in the browser.

Slint 1.19's `StyledText` parses a subset of CommonMark: inline emphasis,
strikethrough, code, links, and lists. It refuses headings, code blocks,
tables, block quotes, rules, and images, which most READMEs use.

## Decision

- **Parsing in the domain.** `services::readme::parse_readme` reads the
  README with `pulldown-cmark` (tables, strikethrough, task lists,
  footnotes) into blocks: heading, paragraph, list item (depth, marker),
  quote, code, rule, and table. Inline text is a list of styled spans
  (bold, italic, strikethrough, code, link target). Images become their
  alternative text and HTML is reduced to its text. Input is capped at
  512 KB. `pulldown-cmark` is a pure parser, already in the dependency
  graph through Slint, with default features (its HTML renderer) off.
- **Blocks laid out by Slint, inline text by `StyledText`.** The presenter
  turns each block's spans into escaped inline Markdown (every ASCII
  punctuation character escaped, so only the presenter's own markup is
  interpreted); headings and table headers are made bold. The Slint
  `ReadmeBlocks` component lays out headings, quotes, code, rules, and
  tables itself. Table rows use a `HorizontalLayout` with fixed column
  widths, mirrored in right-to-left languages by reading the cells from
  the end, because a flexbox cannot size several wrapping cells.
- **Finding the README.** A new `RepositoryFiles::find_root_file` port
  method lists the working tree's top directory and matches names ignoring
  case. Only regular files inside the repository count. The Readme
  controller looks for the README each time the repository loads, and
  offers the sidebar entry when one exists and the `show_readme` setting
  (default `true`) is on.
- **Links.** A new `UrlOpener` port and `OpenLink` command open links. The
  domain's `is_web_link` allows only `http`/`https` with a host and no
  whitespace, control, quote, angle-bracket, backslash, or backtick
  characters. The presenter also renders only such links as links. The
  infrastructure adapter runs `open` (macOS), `xdg-open` (Linux), or
  `rundll32 url.dll,FileProtocolHandler` (Windows), passing the URL as one
  argument and never through a shell.
- **Leaving the screen.** When the entry goes away while the screen is
  shown, the controller invokes the sidebar's `view-selected` callback with
  the Dashboard. Every screen then follows the same path as a click. The
  Dashboard's "show this branch in the History" path now uses this callback
  too.

## Alternatives considered

- **Extending the agent chat's light Markdown parser.** Rejected, because
  real READMEs use nested lists, tables, HTML, and setext headings, which
  that parser does not handle.
- **Rendering HTML in a web view.** Rejected, because it would add a
  browser engine dependency and mean loading remote content.
- **Opening relative links (files in the repository) or anchors.**
  Deferred. Only web links are followed for now.
- **A field on `RepositorySnapshot` for the README.** Rejected, because it
  would make every repository read list the directory, and it would mean
  updating every snapshot fixture.

## Consequences

- Images are not shown, and HTML layout (for example centered logos) is
  lost; only its text remains.
- Some unusual emphasis next to punctuation may show its asterisks
  literally (a limit of CommonMark's flanking rules, applied to the
  escaped text).
- Headings beyond level 3 share one size.
