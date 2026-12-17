# ADR 0034: Sidebar file tree and quick file editor

- Status: Accepted. Amended by ADR 0039: the quick editor is drawn by Monaco where a web view is available; the Slint editor described here is the fallback.
- Date: 2026-12-06

## Context

Users asked for a **Files** entry in the sidebar that shows every file of
the repository as a tree, with uncommitted changes highlighted, and for a
small tabbed editor with syntax highlighting that opens when a file is
double-clicked anywhere in the app. The editor is for quick changes, not a
replacement for an IDE.

Slint 1.19 has no code editor widget. `TextInput` and `TextEdit` draw all
their text in one color, and `StyledText` only renders a Markdown subset
and cannot be edited.

## Decision

- **Listing with git.** A new `RepositoryListing` port, implemented by
  `GitCli` with `git ls-files --cached --others --exclude-standard -z`,
  lists tracked and untracked, non-ignored files. The `LoadFileTree` query
  adds each file's change from `WorkingCopy::changes`
  (`domain::annotate_files`), keeping deleted files listed.
- **Tree in the sidebar, not a screen.** Picking **Files** shows the tree
  in the sidebar in place of the sections (cross-fade); the main area keeps
  its screen, so a file can be browsed next to Changes or History. It is a
  toggle owned by the file tree controller (`FileExplorerBridge.shown`),
  not an `ActiveView`. The tree is a `ListView` with its own scrolling
  (virtualized rows); the workspace entries stay above it.
- **Tree in a presenter.** `presenters::file_tree` turns the sorted paths
  into visible rows (folders first, case-insensitive). The model is updated
  in place by path, and a closing folder's rows stay, marked hidden, until
  the disclosure animation ends (220 ms), like the sidebar's sections.
- **Editor rules in the domain and application.** `TextDocument` decodes
  files (2 MB cap, NUL in the first 8 KB = binary, UTF-8 only, BOM and
  CRLF remembered) and encodes them back on save. `OpenFile` and `SaveFile`
  use the existing `RepositoryFiles` port; `SaveFile` compares the disk
  with what was opened and refuses with `ChangedOnDisk` unless told to
  overwrite. Atomic writes now keep the file's permissions, and writes
  through a link inside the repository keep the link.
- **Highlighting with syntect and two-face.** A `SyntaxHighlighter` port
  returns styled spans per line (`SyntaxStyle`: keyword, string, comment,
  …). `SyntectHighlighter` uses syntect's parser (pure-Rust `fancy-regex`,
  no Oniguruma C library) with the `bat` grammar set from `two-face`, and
  maps TextMate scopes to `SyntaxStyle`; no syntect theme is used, so the
  colors are theme tokens (`Theme.syntax-*`) in light and dark mode. It
  runs on its own worker, cancellable, 150 ms after typing stops.
- **Live colors by overlay.** The editor is a `TextInput` whose text is
  transparent, over the lines in view (±20) drawn line by line: one `Text`
  per style the line uses, holding the line up to that style's last
  character, with characters of other styles replaced by blanks of the
  same width (space; U+3000 for wide characters; tabs kept), so each run
  lines up with the input in the same monospace font. Lines go into
  reusable slots (line `n` in slot `n % slots`), and only slots whose line
  changed are set, so typing redraws one line and scrolling only the lines
  coming into view. A first version used one `Text` per style for all
  lines in view; every keystroke laid out all of them again (fourteen
  texts of some 140 lines), which made typing slow. While re-highlighting
  is pending, unchanged lines before and after the edit keep their colors
  (`HighlightCache::align`). The input's own cursor is drawn in the text
  color, which is transparent, on every platform, so the editor draws its
  own blinking cursor. The line height is measured from hidden text inputs
  (one line and 101 lines, divided by 100): a text input spaces lines a
  little differently from a `Text`, and sizes are rounded to whole pixels,
  so a two-line measurement drifted by a line every few dozen lines.
- **A window of lines in the text input.** Slint's `TextInput` lays out
  (shapes) all of its text on every change, so a key press in a 9,500-line
  file took over 100 ms in a release build and froze a debug build. The
  input now holds only the lines around the view (`presenters::edit_window`:
  200 lines above and below; it moves when the view comes within 50 lines
  of its edge). The
  controller keeps the whole text and splices each edit of the window back
  into it; the input is placed at the window's first line, and the
  scrollable size comes from the file's line count and widest line, not the
  input's own size. A focused `TextInput` scrolls its `Flickable` to the
  cursor whenever the cursor is set, so moving the window keeps the
  selection only when its cursor end is in view; otherwise the cursor
  moves to the first whole line in view (keeping it out of view snapped
  the view back while scrolling fast). Rust also turns off the editor's own
  cursor following (`FileEditorBridge.follow-cursor`) before replacing the
  text; the next key press turns it on.
- **View first highlighting.** For a file with more than 500 lines past
  the view, highlighting runs twice in the same cancellable job sequence:
  the text up to the lines drawn (shown at once, the rest plain), then the
  whole file (`HighlightCache::partial`). A partial result never replaces a
  complete one.
- **Tabs outlive the dialog.** Closing the dialog hides it; the tabs and
  their unsaved changes stay in the controller, and the next file opened
  adds a tab. Only a tab's own close button closes it (asking first when it
  has unsaved changes), so the dialog needs no "discard all" question.
- **Tabs per repository, in memory.** Like the terminal's kept sessions,
  the controller keeps the tabs of each repository left
  (`State::kept`, by root) and restores them when it opens again; reads and
  saves that finish after a switch find their tab by repository root and
  path, so two repositories with the same path never mix. Nothing is saved
  to disk.
- **One entry point.** `FileEditorBridge.open-path` is called from every
  place a file is shown (tree, commit file list, diff headers, conflict
  resolver), and the Changes rows gained an **Edit** context menu item.
  Double-click on a Changes row still stages or unstages.

## Alternatives considered

- **A Files screen in the main area** — built first; replaced at the
  user's request so the tree sits in the navigation panel.
- **A collapsible Files section among Branches, Tags, …** — the tree's
  rows would scroll with the other sections and could not be virtualized.

- **A view mode with colors and a separate edit mode** — simpler, but no
  colors while editing; kept as the fallback if the overlay misaligned.
- **The whole file in the text input** — simplest, and selection and undo
  cover the whole file, but each key press costs time in proportion to the
  file's size (see above).
- **One `Text` per run placed at its column** — needs each run's x
  position, which tabs and wide characters make unreliable; leading blanks
  keep runs aligned by the font itself.
- **syntect's default grammars or tree-sitter** — the defaults lack TOML,
  TypeScript, and others; tree-sitter needs a C compiler and a grammar
  crate per language.
- **Oniguruma regex engine** — faster, but a C library to build on all
  three platforms.

## Consequences

- Two new runtime crates (`syntect`, `two-face`) and about 1 MB of
  compressed grammar data in the binary. The grammars carry their own licenses, which
  should be shown with the app's licenses (follow-up).
- Because of the window of lines, select all and copying cover only the
  lines around the view, a selection cannot reach past them, and undo
  history starts over when the window moves.
- Undo history is lost when switching tabs, there is no find and replace
  and no line and column display, and files over 2 MB or not UTF-8 are
  not opened.
- The overlay depends on the monospace font giving every character of a
  style the same advance as its blank; characters wider than the font's
  cell other than CJK may drift.
