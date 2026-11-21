# ADR 0001: Workspace layout and Slint integration

- Status: Accepted
- Date: 2026-11-20

## Context

Cherry Git is a cross-platform (macOS, Linux, Windows) desktop app built with
Rust and Slint. AGENTS.md requires layered architecture, a non-blocking UI
thread, and ≥80% line coverage.

## Decision

- Cargo workspace with six crates: `domain`, `application`, `infrastructure`,
  `gui`, `shared`, and `app` (binary + composition root, package `cherry-git`).
- Slint 1.19 UI compiled ahead of time via `slint-build` in `crates/gui/build.rs`.
  Generated code is included privately in `gui` and only touched from
  `gui::bindings`.
- Data flow: Slint window → `gui::app` spawns a worker thread → application
  query → presenter → view model → `slint::invoke_from_event_loop` → bindings
  set Slint properties.
- No async runtime. Plain `std::thread` workers until a real need appears.
- `gui` overrides the workspace `unsafe_code = "forbid"` lint with `deny`,
  because Slint-generated code contains `#[allow(unsafe_code)]`, which is a
  hard error under `forbid`.
- Colors come from Slint's `Palette` (follows OS light/dark scheme); spacing,
  typography and window sizes live in `ui/themes/theme.slint`.
  *(Colors superseded by ADR 0002: design-reference color tokens in `Theme`.)*
- User-facing strings in `.slint` files use `@tr(...)` for future localization.
- MSRV is Rust 1.95 (required by Slint 1.19); toolchain pinned to 1.96.0.

## Alternatives considered

- Single crate: simpler, but would blur layer boundaries the project mandates.
- Tokio for background work: unnecessary for current workloads.
- `slint::slint!` inline macro: harder to keep `.slint` files composable and
  tooling-friendly than separate files compiled by `slint-build`.

## Consequences

- Slint-generated code lives in `target/` and is excluded from coverage by
  `cargo-llvm-cov`'s default target-directory filter (no extra exclusions).
- `gui::app::run` and `app/src/main.rs` require a real windowing backend and
  are not covered by unit tests; the window-free logic (presenters, view-model
  → property mapping) is tested.
