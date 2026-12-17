# ADR 0031: Build times, tiered checks, and Slint hot reload

- Status: Accepted
- Date: 2026-12-05

## Context

Small UI changes (moving a button) took minutes to verify. Measured on an
8-core Mac:

- `slint-build` compiles the whole UI into one generated Rust file of about
  53 MB. Any `.slint` change recompiles all of it: about 30–40 s per build
  variant.
- Each variant (`cargo build`, `cargo test --workspace`,
  `cargo test -p <crate>`, Clippy, `cargo llvm-cov`) keeps its own copy of
  the `cherry-git-gui` crate, so switching between them recompiles the UI
  again.
- The GUI test binary (about 1,100 tests) takes about 2 minutes to run.
- The agent instructions required the full gate (format, Clippy,
  workspace tests, coverage) after every change, so one small tweak cost
  several full compiles and two complete test runs.

## Decision

1. **Tiered checks.** `scripts/check.sh quick [FILTER...]` (format plus
   matching workspace tests) for small, local changes;
   `scripts/check.sh full` (format, Clippy, all tests under coverage with
   the 80% threshold) for features, cross-module logic, build changes, and
   before commits/PRs. The full gate runs tests once, through coverage,
   instead of once in `cargo test` and again in `cargo llvm-cov`. CI is
   unchanged and still runs the full gate on every pull request.
2. **One test command form.** Always `cargo test --workspace
   --all-features`, narrowed with a name filter, so test runs share one
   build.
3. **Slint features on the workspace dependency.** `renderer-skia` and
   `unstable-winit-030` are set once in `[workspace.dependencies]` instead
   of per crate, so a build of any subset of crates compiles Slint with the
   same features as the full app.
4. **`[profile.dev] debug = "line-tables-only"`.** Panics and backtraces
   keep file and line; full variable debug info is opt-in with
   `CARGO_PROFILE_DEV_DEBUG=true`.
   Dependencies are built with `opt-level = 2`
   (`[profile.dev.package."*"]`): text shaping, layout, and drawing happen
   in them, and unoptimized they made hovering and scrolling about twice as
   expensive in debug builds. A clean build takes longer (about 4m43s
   instead of 2m55s on the reference Mac); later builds are not affected, as
   the workspace's own crates stay unoptimized.
5. **Slint hot reload for UI work.** `scripts/live-preview.sh` builds with
   the `slint/live-preview` feature and `SLINT_LIVE_PREVIEW=1` into
   `target/live-preview`. The UI is interpreted at run time (generated code
   about 0.8 MB; rebuild after a `.slint` change about 7 s instead of about
   33 s) and saving a `.slint` file reloads the running window. The feature
   is passed on the command line rather than declared as a crate feature,
   so `--all-features` in CI never enables it.

## Alternatives considered

- **Workspace-wide feature unification**
  (`resolver.feature-unification = "workspace"`): still unstable in Cargo
  1.96 (needs `-Zfeature-unification`).
- **A `workspace-hack` crate (cargo-hakari):** unifies features on stable
  but adds a generated crate and tool to maintain; the measured feature
  mismatches were small once the Slint features were unified.
- **Splitting the UI into several Slint compile units or crates:** would
  shrink each recompile but needs a large restructuring of `app.slint` and
  the bindings. Revisit if the quick loop is still too slow.
- **cargo-nextest:** not evaluated yet; GUI tests may not parallelize
  better per process because each process starts the Slint testing
  backend.

## Consequences

- Small UI changes are verified with one build and a filtered test run.
- The full gate is still mandatory for features and before commits/PRs,
  and CI still enforces it on all three operating systems.
- The live-preview build is development-only: it interprets the UI and
  must not be packaged.
- Debugger sessions need `CARGO_PROFILE_DEV_DEBUG=true` for variable info.
