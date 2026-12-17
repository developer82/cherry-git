# ADR 0039: Monaco in the system's web view for code

- Status: Accepted
- Date: 2026-12-16

## Context

Code was drawn by hand-written Slint views. Their limits are recorded in
ADR 0034 and ADR 0037: select all and copy covered only nearby lines, undo
was lost when scrolling or switching tabs, there was no find, and diffs,
files, and blames had no syntax colors. A complete code editor is too large
to build and maintain here.

## Decision

- **Monaco 0.58 runs in the operating system's web view** (WKWebView,
  WebView2, WebKitGTK) through `wry`, as a native child of the main window.
  It shows the file editor, the diffs of the Changes screen, the commit
  details and the file view, files and blames at a commit, and the conflict
  resolver.
- **One shared web view**, created two seconds after a repository opens (or
  when code is first shown, if that is sooner) and moved to the pane that
  needs it. Creating it blocks the UI thread for about 0.1 s, which is not
  noticed then. The order is file editor, conflict resolver, file view,
  Changes, commit details. When two panes show code at once, the second keeps
  the Slint view.
- **Boundaries:** `CodeSurface` (application) is the port, with typed commands
  and events. `WebviewSurface` (infrastructure) implements it.
  `CodeSurfaceController` (gui) owns placement and content; `CodeHost` and
  `CodeBridge` (Slint) report where a pane is and what covers it. `app` passes
  a factory that returns `None` when there is no usable web view.
- **The app owns the text.** The page sends edits as UTF-16 offsets with the
  resulting length. When they do not fit, the app asks for the whole text.
  A revision number drops edits and hunk clicks that refer to replaced text.
- **Git still decides the hunks.** Monaco compares the full texts for display
  (`LoadDiffTexts`); the stage, unstage, and discard buttons come from git's
  hunks, placed by line number.
- **Overlays.** A native view always lies above Slint's drawing. When a
  dialog, menu, or dragged item overlaps it, the pane shows a picture of the
  view and the view is hidden. A picture that takes over 100 ms is skipped.
  Toasts shrink the pane instead, as an error toast can stay up indefinitely.
- **The Slint views stay as the fallback:** on Wayland, without WebView2, when
  the page fails to load within its time limit, and for text Monaco would
  change (a lone carriage return, a leading byte-order mark).
- **The Slint views build only the rows in view** and cut lines after 2,000
  characters: files too large for Monaco, often minified, end up there.
- **The built page is committed** under `crates/infrastructure/assets/editor/`,
  an exception to the rule against committing build output, so `cargo build`
  needs no Node.js. Sources are in `web/editor/`. CI rebuilds the page and
  fails when the result differs.
- **Security:** the page is served from memory with a strict content security
  policy and makes no network requests. Navigation and new windows are
  blocked, messages are validated, and file text travels only as data.
- **Unsafe code:** wry cannot take pictures of a view, and the macOS and
  Windows calls for it are unsafe. They are isolated in
  `crates/webview-capture`, the only crate that does not forbid unsafe code.

## Alternatives considered

- **Extending the Slint editor:** no new dependency, but find, full
  selection, undo, and colored diffs would each be a project.
- **CodeMirror 6:** smaller, but its merge view and language coverage need
  more work to match what the app shows.
- **A web view per pane:** simpler placement, but each costs a process and
  tens of megabytes.
- **Bundling a browser engine (CEF, Electron):** identical everywhere, at
  well over 100 MB per download.

## Consequences

- Linux builds link to WebKitGTK 4.1 and GTK 3, so packages must depend on
  them even when the app runs on Wayland.
- The app ships about 5 MB more, and the web view's processes use memory of
  their own from shortly after a repository opens.
- Monaco has fewer grammars than `two-face`; small ones for common gaps are in
  `web/editor/src/grammars.ts`. Other languages show without colors.
- Monaco's own find box and menu are not translated into Hindi or Hebrew.
- On macOS the web view's content does not appear in the window's
  accessibility tree, so screen readers do not reach it. This is a regression
  from the Slint views and needs follow-up.
- On Linux, context menus are drawn inside the window and can lie beneath the
  web view.
