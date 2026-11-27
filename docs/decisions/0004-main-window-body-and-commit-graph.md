# ADR 0004: Main window body layout and commit graph rendering

- Status: Accepted
- Date: 2026-11-21

## Context

The main window body (sidebar, history with commit graph and terminal,
inspector with commit details and agent) is built from the design reference
(`docs/Git Client Design Mock.html`). No git backend exists yet, so every
pane shows placeholder data. We need to decide where the graph layout lives,
how to draw it in Slint, and how the body fits the 900px minimum window
width when the design assumes 1240px.

## Decision

- **Graph lane layout in the domain.** `domain::services::commit_graph`
  (`layout_commit_graph`) assigns lanes and edges per row from commit ids and
  parents. It is pure and UI-free, so it can be reused with real history.
  Duplicate ids are rejected with `DomainError::DuplicateCommit`.
- **Graph geometry in presenters.** The history presenter turns edges into
  SVG-style path command strings in pixel coordinates (vertical lines,
  S-curves between lanes). Slint draws one `Path` per stroke, colored by
  lane from `Theme.lanes`, with `fit: preserve` so the coordinates are used
  as is (the default fit shrinks the path by the stroke width, which leaves
  gaps between rows). Slint paths have no dash
  pattern, so the dashed working-tree line is drawn as short subpaths.
- **Data contract.** Slint structs and enums for all panes live in
  `ui/models.slint`. They carry data only; UI strings (section titles,
  column headers, button labels) come from enums through `@tr` in the
  components. Rust view models (`gui/src/view_models`) stay free of Slint
  types; `bindings/main_area.rs` converts them.
- **Responsive panes instead of a larger minimum width.** Below 1180px the
  sidebar narrows (244 → 208px); the inspector is `clamp(35% of width, 320,
  430)`. The history hides its Author and then Date columns when narrow.
  Width-dependent layouts set explicit geometry on their inner layout to
  avoid Slint binding loops.
- **Resizable panes** (amendment). A reusable `Splitter` component
  (`ui/components/splitter.slint`) is overlaid on each pane border; it takes
  no layout space and reports a clamped size through `resize`. Pane sizes
  are presentation state, so they live in Slint properties of the owning
  component (`MainScreen`, `MainContent`, `Inspector`) and are not saved:
  sizes reset each launch. The sidebar and inspector keep the responsive
  defaults until dragged (double-click returns to them); effective sizes
  are re-clamped against the window so the history keeps
  `Theme.history-min-width` × `Theme.history-min-height`. The stacked agent
  stores a ratio so it scales with the window height. Drags use absolute
  pointer positions because the splitter moves with the pointer.
- **Inspector layouts** (Tabs, Stacked, Floating) are driven by the existing
  main-window `layout-mode` (picked in the settings dialog) and toolbar `agent-open` properties. The floating
  agent is drawn by `MainScreen` on top of the history.
- **Greeting scaffold removed.** The placeholder home screen and its
  greeting query, port, adapter, and value object were dead code once the
  body was replaced, so they were deleted.

## Alternatives considered

- *Draw the graph with one canvas/image per row in Rust.* More flexible
  (real dashes), but adds a rendering dependency and moves drawing out of
  Slint. Paths are enough for now.
- *Raise the minimum window width to 1240px.* Simpler, but unusable on
  small screens and inconsistent with the existing compact toolbar.

## Consequences

- Real history can be plugged in by feeding `present_history` with
  repository data; the graph layout is already tested against the design's
  reference implementation.
- State icons are swapped (chevron right / expand more) rather than
  rotated: a rotated image did not render rotated in an offscreen
  software-renderer check, and swapping works with every renderer.
- Placeholder content lives in `gui/src/presenters/mock_data.rs` and must
  be replaced as repository features land.
