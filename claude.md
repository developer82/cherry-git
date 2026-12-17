# AGENTS.md

Development instructions for a cross-platform desktop application built
with **Rust** and **Slint**, targeting **macOS, Linux, and Windows**.

These instructions apply to all contributors and coding agents working
in this repository. Follow existing project conventions where they are
sound; when changing an architectural convention, update this document
and the relevant documentation in the same change.

------------------------------------------------------------------------

## 1. Project goals and engineering principles

Build a maintainable, secure, responsive, accessible, and reliable
native desktop application with:

-   Rust for application logic, domain behavior, infrastructure, and
    platform integration.
-   Slint for declarative UI and presentation.
-   Support for macOS, Linux, and Windows as first-class targets.
-   Clear separation between domain, application, infrastructure, and
    presentation concerns.
-   Automated tests, with **at least 80% unit-test coverage**.
-   Reproducible builds, consistent formatting, strict linting, and CI
    on all supported operating systems.

### Non-negotiable principles

1.  **Keep business logic out of the UI.** Slint components display
    state and emit user intent; they do not implement business rules or
    access infrastructure directly.
2.  **Keep the domain independent.** Domain code must not depend on
    Slint, a database, the filesystem, an OS API, or a particular async
    runtime.
3.  **Keep platform-specific code at the edges.** Isolate OS-specific
    behavior behind Rust interfaces and small platform-specific modules.
4.  **Do not block the UI thread.** File, database, network, and
    expensive compute work must run outside the UI event loop.
5.  **Prefer explicit dependencies.** Construct services at startup and
    pass them to the application layer. Avoid service locators and
    mutable global state.
6.  **Make behavior testable.** Core logic must be testable without
    creating a window, starting the Slint event loop, or requiring a
    real external service.
7.  **Treat all three operating systems as supported.** Do not merge
    changes that knowingly break one platform without documenting an
    approved, tracked exception.

------------------------------------------------------------------------

## 2. Recommended repository structure

Use a Cargo workspace. Keep crates focused on stable architectural
boundaries rather than creating a crate for every small module.

``` text
project/
├── AGENTS.md
├── Cargo.toml                  # Workspace manifest and shared dependency versions
├── Cargo.lock                  # Commit for this application
├── rust-toolchain.toml         # Pinned toolchain/channel where appropriate
├── rustfmt.toml                # Only if project-specific formatting is needed
├── clippy.toml                 # Only if project-specific lint configuration is needed
├── README.md
├── LICENSE
├── .gitignore
│
├── crates/
│   ├── app/                    # Binary, bootstrap, dependency wiring, lifecycle
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs
│   │       ├── lib.rs
│   │       ├── bootstrap.rs
│   │       └── lifecycle.rs
│   │
│   ├── domain/                 # Entities, value objects, invariants, domain services
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── entities/
│   │       ├── value_objects/
│   │       ├── services/
│   │       └── errors.rs
│   │
│   ├── application/            # Use cases, ports, orchestration, application state
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── use_cases/
│   │       ├── commands/
│   │       ├── queries/
│   │       ├── ports/
│   │       ├── state/
│   │       └── errors.rs
│   │
│   ├── infrastructure/         # Adapters for persistence, OS, network, logging
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── persistence/
│   │       ├── filesystem/
│   │       ├── networking/
│   │       ├── credentials/
│   │       ├── notifications/
│   │       └── platform/
│   │           ├── mod.rs
│   │           ├── windows.rs
│   │           ├── macos.rs
│   │           └── linux.rs
│   │
│   ├── gui/                     # Slint integration, views, UI state and mapping
│   │   ├── Cargo.toml
│   │   ├── build.rs             # Slint compiler integration, if required
│   │   ├── ui/
│   │   │   ├── app.slint
│   │   │   ├── components/
│   │   │   ├── screens/
│   │   │   ├── dialogs/
│   │   │   ├── themes/
│   │   │   └── resources/
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── app.rs
│   │       ├── bindings/
│   │       ├── presenters/
│   │       ├── view_models/
│   │       └── state/
│   │
│   ├── webview-capture/         # Pictures of the OS web view (only crate with unsafe code)
│   │
│   └── shared/                  # Small, genuinely cross-cutting types/utilities
│       ├── Cargo.toml
│       └── src/
│           ├── lib.rs
│           ├── types.rs
│           └── constants.rs
│
├── web/editor/                  # Monaco page for the embedded code editor (TypeScript)
├── assets/                      # Source assets: icons, images, fonts
├── docs/                        # Architecture decisions, setup, release notes
├── tests/                       # Optional workspace-level acceptance tests
└── .github/
    └── workflows/
        ├── ci.yml
        └── release.yml
```

### Structure rules

-   Keep `app` as the composition root: it constructs concrete adapters
    and injects them into application services.
-   `domain` must remain the innermost crate and must not depend on any
    other project crate.
-   `application` may depend on `domain` and `shared`; it defines traits
    (ports) for capabilities it needs.
-   `infrastructure` implements application ports and may depend on
    `application`, `domain`, and `shared`.
-   `gui` may depend on `application` and `domain` for types, but must
    not depend on concrete infrastructure implementations.
-   `app` may depend on all required crates to wire the application
    together.
-   `shared` must not become a dumping ground. Move a type there only
    when it is truly shared and has no more appropriate owner.
-   Avoid circular dependencies. If two crates need each other,
    reconsider the boundary or introduce a small interface crate/module.
-   A smaller project may initially combine `app` and `gui`, or
    `application` and `domain`, but preserve the dependency rules and
    split only when the boundary provides real value.

### Embedded code editor

Code is shown by Monaco in the OS web view, with Slint views as the fallback
(`docs/decisions/0039-embedded-code-editor.md`).

-   The page's sources are in `web/editor/`. Its built output in
    `crates/infrastructure/assets/editor/` is committed on purpose, so that
    `cargo build` needs no Node.js. After changing the page, run
    `npx tsc --noEmit`, `npm test`, and `npm run build` there and commit the
    output; CI fails when it differs.
-   A web view always lies above Slint's drawing. New dialogs, popups, and
    drag previews must report themselves through `CodeBridge` (as
    `ModalFrame` does), or they appear beneath the code.
-   Keep the Slint fallback views working: they are used on Wayland and
    wherever the web view is missing.
-   `crates/webview-capture` is the only crate that may contain `unsafe`.

### Dependency direction

``` text
                 app (composition root)
                  /       |        \
                 v        v         v
               gui   infrastructure  application
                 \        |          /
                  \       v         /
                   ---> domain <---
```

More precisely: `application` defines ports; `infrastructure` implements
them. `gui` invokes application use cases. The `app` crate wires
concrete implementations into the application and GUI.

------------------------------------------------------------------------

## 3. Rust and Cargo conventions

-   Use the Rust edition and minimum supported Rust version declared in
    the workspace manifest. Do not silently raise the minimum version.
-   Centralize shared dependency versions under
    `[workspace.dependencies]`.
-   Prefer well-maintained crates with active maintenance, clear
    licenses, and a focused purpose.
-   Enable only the dependency features that are required.
-   Keep `Cargo.lock` committed and review dependency updates.
-   Use feature flags for genuinely optional capabilities, not to hide
    architectural coupling.
-   Prefer safe Rust. Do not introduce `unsafe` unless there is a
    documented, reviewed necessity and a safe alternative is not
    practical.
-   Do not use `unwrap()` or `expect()` on fallible operations in
    production paths. They may be appropriate in tests or for invariants
    that are explicitly justified.
-   Use `Result` for recoverable failures and meaningful error types.
-   Use `thiserror` for errors exposed by libraries/crates. Add context
    at application boundaries; use `anyhow` only where an
    application-level dynamic error is appropriate.
-   Use `Option` to represent genuine absence rather than sentinel
    values.
-   Prefer borrowing and ownership transfer over unnecessary cloning. Do
    not contort code to avoid inexpensive, clear clones.
-   Avoid premature abstraction, over-generalized traits, and
    unnecessary generic parameters.
-   Keep public APIs small. Make implementation details private by
    default.
-   Document public APIs and non-obvious invariants.
-   Use `#[must_use]` where ignoring a result would likely be a bug.
-   Do not suppress compiler or Clippy warnings without a specific
    explanation.

### Naming

-   Modules, functions, variables, and fields: `snake_case`.
-   Types, traits, and enum variants: `PascalCase`.
-   Constants and statics: `SCREAMING_SNAKE_CASE`.
-   Use descriptive names. Avoid unexplained abbreviations.

### Suggested workspace manifest

Adapt versions and features to the actual dependency set; do not copy
unverified version or feature assumptions blindly.

``` toml
[workspace]
resolver = "3"
members = [
    "crates/app",
    "crates/domain",
    "crates/application",
    "crates/infrastructure",
    "crates/gui",
    "crates/shared",
]

[workspace.package]
version = "0.1.0"
edition = "2024"
license = "MIT"

[workspace.dependencies]
serde = { version = "1", features = ["derive"] }
thiserror = "2"
tracing = "0.1"
uuid = { version = "1", features = ["v4", "serde"] }

[workspace.lints.rust]
unsafe_code = "forbid"

[workspace.lints.clippy]
all = "warn"

[profile.release]
lto = "thin"
codegen-units = 1
strip = true
```

Apply workspace lints in each crate:

``` toml
[lints]
workspace = true
```

Do not add Tokio or another async runtime by default. Choose an async
strategy based on the libraries and threading model actually used.
Slint's event loop and thread-affinity requirements must be respected.

------------------------------------------------------------------------

## 4. Slint UI development rules

### UI responsibilities

Slint files define presentation: layout, styling, reusable visual
components, bindings, and user interaction signals. Rust owns
application behavior, validation, persistence, and business rules.

-   Keep `.slint` files focused and composable.
-   Build reusable controls in `ui/components/`.
-   Build full-page or window-level compositions in `ui/screens/`.
-   Put modal and transient surfaces in `ui/dialogs/`.
-   Keep colors, typography, spacing, radii, and other design tokens
    centralized in themes.
-   Avoid duplicating large blocks of markup.
-   Keep UI components independent of infrastructure and database types.
-   Use explicit, typed properties and callbacks/signals at the
    Rust/Slint boundary.
-   Keep conversions between domain types and UI-friendly models in Rust
    presenters or view-models.
-   Do not expose internal domain entities directly to Slint when a
    small presentation model is more appropriate.
-   Avoid embedding business rules in Slint expressions.
-   Keep component APIs small and document non-obvious properties and
    callbacks.

### UI responsiveness

-   Never perform blocking filesystem, database, network, or CPU-heavy
    work in a Slint callback.
-   Start background work through an application service or task
    coordinator.
-   Return results to the UI using Slint-supported event-loop mechanisms
    (for example, the appropriate event-loop proxy or
    `invoke_from_event_loop` API for the Slint version in use).
-   Update UI-owned state on the thread required by Slint.
-   Do not assume Slint UI handles or models are safe to access from
    arbitrary threads.
-   Do not hold a mutex or lock while invoking UI callbacks or doing
    slow I/O.
-   Support cancellation for long-running operations where practical.
-   Show loading, success, empty, and error states for asynchronous
    operations.

### UI quality

-   Support keyboard navigation and sensible focus order.
-   Provide accessible labels and meaningful names for controls.
-   Do not communicate status through color alone.
-   Ensure usable contrast, readable text, and sensible scaling.
-   Test minimum and maximum window sizes, resizing, and high-DPI
    displays.
-   Respect OS conventions for menus, shortcuts, dialogs, and window
    behavior where practical.
-   Avoid hard-coded pixel assumptions that break on different scaling
    factors.
-   Test both light and dark themes if the application supports them.
-   Keep UI strings ready for localization; do not scatter user-facing
    text throughout Rust logic.

### Motion and animation

Animation is part of the user experience, not decoration added later.
When building or changing UI, add animations and micro-animations
wherever they fit: they make state changes easy to follow and the app
feel responsive and polished.

-   Animate state changes the user triggers or should notice: expanding
    and collapsing, opening and closing panels, dialogs, and menus,
    showing and hiding content, selection and hover feedback, and
    theme changes.
-   Prefer short, subtle motion (roughly 100–300 ms, easing such as
    `ease-in-out`). Animation must never delay or block the user.
-   Keep durations (and shared easing choices) as tokens in
    `ui/themes/theme.slint`; do not hard-code them in components.
-   Animated elements must persist across renders. Replacing a Slint
    model rebuilds its views, which start at their final state and skip
    the animation; update model rows in place instead.
-   When content is removed after an animation (for example, collapsed
    items), keep it until the animation ends, then remove it so hidden
    content is not left in the accessibility tree.
-   Test animated UI deterministically with the testing backend's mock
    clock (`mock_elapsed_time`), checking the in-between and final
    states; never use real sleeps.

### Design reference

`docs/Git Client Design Mock.html` is the visual design reference for
the application (layout, look and feel, styling).

-   Use it only as a reference when building UI that the user has
    explicitly requested.
-   Do **not** implement the mock, any of its screens, components, or
    its functionality unless the user specifically asks for it.
-   When the user asks for a specific part, implement only that part,
    in the way the user specifies. Do not add adjacent features from the
    mock speculatively.
-   The mock is large; read it in portions or search it rather than
    loading it whole.

### Localization and right-to-left layout

The UI supports English (US, default and source language), Spanish,
Chinese (Simplified), Hindi, Russian, and Hebrew (right to left). See `docs/decisions/0005-localization-and-rtl.md`.

-   Write every user-facing string in `.slint` files with `@tr(...)`, and
    add its translation to every catalog under
    `crates/gui/translations/*/LC_MESSAGES/cherry-git-gui.po` in the same
    change (workflow in `README.md`). A test fails on untranslated strings.
-   Lay out rows with `DirectionalRow`
    (`ui/components/directional_row.slint`) instead of `HorizontalLayout`,
    and use its `padding-start`/`padding-end` for asymmetric padding.
    Keep `HorizontalLayout` only for content that must stay left to right
    (window controls, code, diffs, terminal output, paths), with a comment.
-   `DirectionalRow` is a `FlexboxLayout`: it sizes children from their
    layout constraints, not from a component's own `height:`/`width:`.
    Give fixed-size components `min-*`/`max-*` sizes, and children use
    `cross-axis-self-alignment` instead of setting `y`.
-   Make absolute `x` positions, one-sided borders and paddings, stretched
    text alignment (`Locale.text-start`), and directional icons depend on
    `Locale.rtl`.
-   Check new UI in English and Hebrew (mirroring), and with a long-text
    language (Spanish or Hindi) for width.

### Slint version discipline

Slint APIs and compiler integration can evolve. Use the version pinned
in `Cargo.lock` and consult documentation for that exact version. Do not
invent APIs based on examples from another release. Keep the Slint
runtime and compiler versions aligned as required by the selected
release.

------------------------------------------------------------------------

## 5. Architecture and state management

Use a unidirectional flow:

``` text
User interaction
      |
      v
Slint callback / UI event
      |
      v
Rust presenter or UI adapter
      |
      v
Application use case
      |
      v
Domain rules + application ports
      |
      v
Infrastructure adapter
      |
      v
Result / application event
      |
      v
Presenter updates UI model on Slint event loop
      |
      v
UI renders updated state
```

### Separate state types

Keep these concerns distinct:

-   **Domain state:** business entities, value objects, and invariants.
-   **Application state:** workflows, operation status, orchestration,
    and use-case data.
-   **Presentation state:** selected tab, active dialog, search text,
    sorting, focus, and visual preferences.

Do not add UI-only fields to domain entities. Do not make domain objects
depend on Slint types.

### Use cases and ports

-   Represent meaningful user actions as application use cases or
    commands.
-   Keep each use case focused on one business operation.
-   Define ports in `application` for storage, clock, network,
    credential, or OS capabilities required by a use case.
-   Inject port implementations; do not instantiate infrastructure
    inside domain or use-case logic.
-   Keep queries separate from state-changing commands when that
    improves clarity.
-   Make side effects explicit and observable.
-   Use domain events only when they represent meaningful domain facts;
    do not introduce an event bus without a real need.

### Concurrency

-   Document which thread owns each stateful resource.
-   Use message passing or channels where it simplifies ownership.
-   Use locks only around small, well-defined shared state.
-   Never hold a lock across `.await`, blocking I/O, or UI event-loop
    dispatch.
-   Handle task errors and cancellation; do not silently discard failed
    background work.
-   Ensure application shutdown stops or joins background tasks where
    appropriate.

------------------------------------------------------------------------

## 6. Cross-platform requirements

All platform-specific code must be isolated under
`infrastructure/platform/` or behind a dedicated port.

Use conditional compilation in the platform module rather than
scattering OS checks throughout the codebase:

``` rust
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
mod linux;
```

Expose a stable, platform-neutral interface to the rest of the
application.

### Platform behavior to account for

-   Application data, configuration, cache, and log directories.
-   File paths, path separators, permissions, and case sensitivity.
-   File dialogs and drag-and-drop.
-   Clipboard access and supported formats.
-   Notifications and system tray behavior.
-   Credential storage using the OS credential store where available.
-   Window decorations, menus, shortcuts, focus, and multi-monitor
    behavior.
-   High-DPI scaling and display changes.
-   Startup, shutdown, suspend/resume, and application activation.
-   File associations, deep links, and URL opening if required.
-   Packaging, signing, notarization, and installer behavior.

### Rules

-   Use established cross-platform libraries when they meet
    requirements.
-   Do not assume Linux distributions share identical desktop
    environments or dependencies.
-   Do not assume macOS is always Apple Silicon; build for the
    architectures the product officially supports.
-   Do not assume Windows paths are UTF-8.
-   Do not construct OS paths by concatenating strings; use `Path` and
    `PathBuf`.
-   Do not hard-code home-directory paths.
-   Avoid platform-specific behavior in domain logic.
-   If a capability is unavailable on one platform, expose that
    limitation explicitly and provide a graceful fallback.
-   Test platform-specific behavior on the actual operating system;
    cross-compilation alone is insufficient.

------------------------------------------------------------------------

## 7. Errors, logging, configuration, and lifecycle

### Error handling

-   Define errors at the layer where their meaning is known.
-   Preserve useful source errors and context.
-   Do not expose raw internal errors or secrets to end users.
-   Convert failures into actionable, localized UI messages at the
    presentation boundary.
-   Log diagnostic details without leaking passwords, tokens, personal
    data, or sensitive query contents.
-   Distinguish validation errors, expected operational failures, and
    unexpected internal failures.

### Logging and diagnostics

Use structured logging (for example, `tracing`) rather than scattered
`println!` calls.

-   Initialize tracing once during bootstrap.
-   Support configurable log levels.
-   Include useful operation context and error chains.
-   Write logs to an appropriate per-user log directory.
-   Apply rotation or size limits.
-   Avoid logging secrets or sensitive user data.
-   Make it possible to collect diagnostics without requiring a
    developer build.

### Configuration

-   Separate built-in defaults from user settings.
-   Store user configuration in the platform-appropriate configuration
    directory.
-   Use a versioned configuration schema.
-   Handle missing, malformed, and older configuration files gracefully.
-   Provide migrations when configuration formats change.
-   Write configuration safely (prefer atomic replacement where
    appropriate).
-   Store credentials in the OS credential store, not in plain-text
    configuration.
-   Keep machine-specific and user-specific state out of the repository.

### Application lifecycle

-   Initialize logging, configuration, infrastructure, and application
    services in the composition root.
-   Handle startup failures explicitly.
-   Avoid doing expensive work before the UI can show feedback unless it
    is required to start.
-   Save appropriate state during orderly shutdown.
-   Cancel or finish background work safely.
-   Do not rely solely on shutdown callbacks for critical persistence;
    save important data at appropriate points during normal operation.

------------------------------------------------------------------------

## 8. Testing policy --- minimum 80% unit-test coverage

**The project must maintain at least 80% unit-test coverage.** Treat
this as a required quality gate, not an aspirational target.

### Coverage definition

-   Measure line coverage for Rust source code using `cargo-llvm-cov`.
-   The combined workspace line coverage must be **at least 80%**.
-   Also report coverage per crate so a highly tested crate cannot
    conceal an untested critical crate.
-   Exclude generated code, Slint compiler output, build scripts where
    appropriate, and other genuinely non-testable generated artifacts
    using explicit, reviewed exclusions.
-   Do not broadly exclude modules, files, or branches simply to raise
    the percentage.
-   Keep exclusions documented and minimal.
-   Where practical, track branch coverage as an additional metric; the
    mandatory threshold is line coverage unless CI explicitly adopts a
    stricter policy.

### Required test levels

1.  **Unit tests:** Test domain rules, value objects, validation, use
    cases, state transitions, mapping, and error behavior.
2.  **Integration tests:** Test interactions between application
    services and infrastructure adapters using temporary directories,
    test databases, and local test servers as appropriate.
3.  **UI/presentation tests:** Test Rust presenters, view-model mapping,
    event handling, and important UI workflows. Keep most logic testable
    without rendering a window.
4.  **Platform tests:** Test OS-specific adapters on their target
    operating systems.
5.  **Smoke tests:** Verify that the packaged application starts and can
    perform essential workflows on each supported OS.

### Unit-test expectations

-   Test success paths, failure paths, boundary values, empty inputs,
    and invalid inputs.
-   Test state transitions and side effects.
-   Test error mapping and recovery behavior.
-   Use deterministic tests: inject clocks, IDs, random sources, and
    external dependencies when needed.
-   Avoid network access and external services in ordinary unit tests.
-   Use fakes or mocks for application ports; prefer small hand-written
    fakes when they are simpler than a mocking framework.
-   Use temporary directories and isolated test databases for
    persistence tests.
-   Do not make tests depend on execution order.
-   Do not use arbitrary sleeps to coordinate asynchronous tests; use
    synchronization primitives or deterministic test hooks.
-   Keep tests readable and name them by behavior.
-   Every bug fix should include a regression test when feasible.

### Coverage tooling

Install and run:

``` bash
rustup component add llvm-tools-preview
cargo install cargo-llvm-cov
```

Run the workspace tests with coverage:

``` bash
cargo llvm-cov --workspace --all-features --all-targets
```

Generate an HTML report:

``` bash
cargo llvm-cov --workspace --all-features --all-targets --html
```

Enforce the minimum threshold:

``` bash
cargo llvm-cov --workspace --all-features --all-targets --fail-under-lines 80
```

If the project uses multiple test commands or targets, ensure the CI
coverage job includes all relevant unit and integration test suites. Do
not run separate partial coverage jobs and report the best result as
total workspace coverage.

### Coverage gate policy

-   CI must fail when measured workspace line coverage is below 80%.
-   New production code must include tests appropriate to its behavior.
-   Do not lower the threshold to accommodate untested code.
-   Do not add coverage exclusions without reviewer approval and a
    written reason.
-   Review uncovered lines and prioritize meaningful behavior, not
    test-only code designed to inflate metrics.
-   A test that only executes a line without asserting meaningful
    behavior is insufficient.
-   If a platform-specific module cannot run on the current CI host, run
    its tests on the corresponding OS runner and report that coverage
    separately; do not silently count it as covered.
-   Keep the coverage command and exclusions in version control so local
    and CI results are consistent.

------------------------------------------------------------------------

## 9. CI, formatting, linting, and build checks

Every pull request must pass the applicable checks.

### Required Rust checks

``` bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo llvm-cov --workspace --all-features --all-targets --fail-under-lines 80
```

Also run:

``` bash
cargo check --workspace --all-targets --all-features
```

If the project has features that cannot be enabled together, define and
test supported feature combinations rather than blindly enabling all
features.

### CI matrix

Run CI on:

-   Windows runner.
-   macOS runner.
-   Linux runner.

At minimum, each platform must run formatting/linting as appropriate,
compile checks, unit tests, and relevant integration tests. Run
OS-specific adapter tests on the matching OS. Run the 80% coverage gate
in a consistent designated job, and ensure platform-only code is not
accidentally omitted from the coverage strategy.

### Build and release

-   Build release artifacts on supported OS runners.
-   Test installers and packaged applications, not just `cargo build`.
-   Sign and notarize macOS distributions when required by the
    distribution channel.
-   Sign Windows binaries/installers when required.
-   Document Linux packaging formats and runtime dependencies.
-   Keep release versioning consistent across Cargo metadata,
    application metadata, and installers.
-   Do not commit signing keys, certificates, tokens, or secrets. Use CI
    secret storage.

------------------------------------------------------------------------

## 10. Security and dependency hygiene

-   Treat files, network responses, imported data, and user input as
    untrusted.
-   Validate inputs at application boundaries and enforce business
    invariants in the domain.
-   Use parameterized database queries; never concatenate untrusted
    values into SQL.
-   Use TLS for network communication.
-   Do not store credentials in source code, logs, crash reports, or
    plain-text settings.
-   Minimize permissions and avoid unnecessary OS capabilities.
-   Keep dependencies current, but review changelogs and breaking
    changes before upgrades.
-   Review dependency licenses and known vulnerabilities.
-   Avoid executing shell commands with untrusted input.
-   Handle file paths safely, including traversal and symlink concerns
    where relevant.
-   Ensure exported diagnostic bundles do not contain secrets by
    default.

Useful optional checks include `cargo audit` and `cargo deny`. Configure
policy appropriate to the product and review exceptions explicitly.

------------------------------------------------------------------------

## 11. Performance and resource management

-   Profile before optimizing.
-   Keep the UI event loop responsive.
-   Avoid unnecessary allocations and cloning in hot paths, but
    prioritize clarity until profiling identifies a bottleneck.
-   Paginate or virtualize large collections rather than rendering
    unbounded lists.
-   Avoid repeatedly rebuilding expensive data that can be cached
    safely.
-   Bound background queues and concurrent work.
-   Release file handles, database connections, and other resources
    predictably.
-   Avoid unbounded caches and memory growth.
-   Benchmark critical algorithms with representative data.
-   Test startup time, idle resource usage, and large-workload behavior
    on realistic hardware.

------------------------------------------------------------------------

## 12. Documentation and architectural decisions

Update documentation when changing:

-   Crate responsibilities or dependency direction.
-   Public APIs or application ports.
-   Supported operating systems or CPU architectures.
-   Configuration formats or migrations.
-   Database schema or persistence behavior.
-   Build, packaging, signing, or release procedures.
-   Test strategy, coverage measurement, or coverage exclusions.

For significant architectural choices, add a short Architecture Decision
Record (ADR) under `docs/decisions/`. Each ADR should state the context,
decision, alternatives considered, and consequences.

Maintain `docs/features.md` file that documents the features of the application in detail.
This file should provide a comprehensive overview of the functionality and capabilities
of the application, including any specific behaviors, limitations, or requirements.
Document any new features or changes to existing features in the `docs/features.md` file
as they are implemented. This will help ensure that the documentation remains up-to-date
and accurate, providing users with the most current information about the application's
capabilities.
Use clear and concise language in the documentation to make it easy for users to understand
the features and functionality of the application. This will help ensure that the documentation
is accessible and useful to a wide range of users, regardless of their technical background
or familiarity with the application.

Manage release note file for a version. The file should be placed under `/docs` folder, and
if it doesn't exist create it. The file name should be in the following format:
`release_notes_vX.Y.Z.md` where "X.Y.Z" is the version number taken from `package.json` file.
In the release notes maintain a list of features that are added so it can later be used as
the application official release notes.

### Open-source inventory

`docs/oss.md` lists every open-source component the application uses:
direct Rust crate dependencies, bundled assets (icons, fonts, images),
and external programs it runs or is built with (Git, OS tools, toolchain,
CI actions). Update it in the same change that adds, upgrades, or removes
one of them.

-   **Adding:** add a row with every column filled: name, version
    requirement, locked version, SPDX license, kind (runtime, dev, build),
    crates that use it, date added (the commit date), how it is used, the
    project URL, and license obligations (for example attribution).
-   **Upgrading:** update the requirement and locked version. If the
    license changed, update it and note the change in the row.
-   **Removing:** move the row to the "Removed" table, add the removal date
    and the reason. Never delete rows: the file is the history.
-   **Changing what it is used for or which crates use it:** update the row.
-   After any `Cargo.lock` change, run `scripts/oss-summary.sh`. It fails
    when a direct dependency is missing from `docs/oss.md`, and prints the
    license summary used to refresh the "Transitive dependencies" section.
-   A new copyleft (GPL, LGPL, MPL, …), custom, or missing license in the
    dependency graph needs explicit approval before merging; record the
    review in the "Transitive dependencies" section.
-   Update the "Last reviewed" date when you refresh the file.

Keep the README useful for a new contributor: prerequisites, setup,
build, run, test, lint, coverage, and packaging instructions.

------------------------------------------------------------------------

## 13. Instructions for AI coding agents

Before changing code:

1.  Inspect the repository structure, workspace manifest, existing
    conventions, and relevant tests.
2.  Read this file and any more-specific `AGENTS.md` files in
    directories being changed.
3.  Identify the correct architectural layer and crate for the change.
4.  Check the pinned Rust and Slint versions and use their matching
    APIs.
5.  Prefer a small, focused change over broad refactoring.
6.  Do not introduce a new dependency if the standard library or an
    existing dependency is sufficient.
7.  Do not move business logic into Slint markup or platform-specific
    code into shared layers.

While implementing:

-   Preserve the dependency direction and crate boundaries.
-   Define or reuse application ports for external capabilities.
-   Keep UI callbacks short and non-blocking.
-   Marshal UI updates onto the Slint event loop using the supported
    API.
-   Handle errors explicitly; do not silently ignore failures.
-   Add or update tests with the implementation.
-   Add regression tests for bug fixes.
-   Keep the 80% coverage requirement in mind for every production
    change.
-   Do not weaken lint rules, tests, or coverage thresholds to make a
    change pass.
-   Do not make unrelated formatting or refactoring changes.
-   Do not fabricate successful test results or claim a command was run
    when it was not.

Before completing, scale the checks to the change. Every build variant
(`cargo build`, `cargo test --workspace`, `cargo test -p <crate>`,
Clippy, coverage) recompiles the large Slint-generated UI on its own
(roughly 30–40 s each after any `.slint` change), so do not run more
variants than the change needs.

-   **Always use one test command form:** `cargo test --workspace
    --all-features`, narrowed with a name filter after `--` when only
    some tests matter (for example `cargo test --workspace
    --all-features -- sidebar_`). Do not switch to `cargo test -p
    <crate>`: it builds a separate variant and recompiles the UI again.
-   **Quick checks** (`scripts/check.sh quick [FILTER...]`: format plus
    the matching tests) are enough for small, local changes: layout,
    position, spacing, styling, or copy tweaks in `.slint` files, and
    small fixes confined to one module. Do not run Clippy or coverage
    for these unless asked.
-   For visual iteration on `.slint` files, `scripts/live-preview.sh`
    runs the app with hot reload (no rebuild per edit). Still add or
    update the matching tests before completing.
-   **The full gate** (`scripts/check.sh full`: format, Clippy with
    warnings denied, and all tests under coverage with the 80% line
    threshold) is required for new features, changes to Rust logic
    across modules, dependency or build changes, and before a commit or
    pull request when the user asks for one. Do not also run a separate
    `cargo test` in that case: the coverage step runs every test.

Then:

1.  Run platform-specific checks available in the environment.
2.  Review the diff for accidental generated files, secrets, unrelated
    changes, and architectural violations.
3.  Update documentation when behavior or development procedures
    changed. Small visual tweaks need no `docs/features.md` or release
    notes entry unless they change what a feature does.
4.  If dependencies, bundled assets, or external programs changed, update
    `docs/oss.md` and run `scripts/oss-summary.sh`.

In the final change summary, report:

-   What changed and why.
-   Which crates and platform-specific areas were affected.
-   Tests and checks actually run, including their results.
-   Measured workspace line coverage and whether it meets 80% (when the
    full gate ran; otherwise say that only quick checks ran).
-   Any checks that could not be run and why.
-   Any known limitations or follow-up work.

Never claim cross-platform compatibility based only on a successful
build on one operating system.

------------------------------------------------------------------------

## 14. Definition of done

A change is complete only when all applicable conditions are met:

-   [ ] Implementation is in the correct architectural layer.
-   [ ] Domain and application logic remain independent of Slint and OS
    APIs.
-   [ ] No blocking work runs on the UI thread.
-   [ ] Errors are handled and presented appropriately.
-   [ ] Unit tests cover new and changed behavior.
-   [ ] Relevant integration or platform tests are updated.
-   [ ] Workspace unit-test line coverage remains at or above **80%**.
-   [ ] Formatting passes.
-   [ ] Clippy passes with warnings denied.
-   [ ] Relevant builds and tests pass.
-   [ ] Cross-platform implications have been reviewed.
-   [ ] Documentation and ADRs are updated where needed.
-   [ ] `docs/oss.md` reflects added, upgraded, or removed open-source
    components, and `scripts/oss-summary.sh` passes.
-   [ ] No secrets, generated build artifacts, or unrelated changes are
    included.

**When in doubt, favor clear boundaries, explicit ownership, testable
behavior, and predictable cross-platform behavior over clever
abstractions.**
