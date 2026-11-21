# Cherry Git

Cross-platform desktop application built with Rust and [Slint](https://slint.dev),
targeting macOS, Linux, and Windows.

See [AGENTS.md](agents.md) for development rules and
[docs/decisions](docs/decisions) for architecture decisions.

## Prerequisites

- Rust 1.95+ (toolchain pinned to 1.96.0 in `rust-toolchain.toml`; rustup picks it up automatically).
- Linux only: `libfontconfig1-dev libxkbcommon-dev libxcb-shape0-dev libxcb-xfixes0-dev`
  (Debian/Ubuntu names).
- Coverage: `cargo install cargo-llvm-cov` and `rustup component add llvm-tools-preview`.

## Layout

| Crate                     | Responsibility                                          |
| ------------------------- | ------------------------------------------------------- |
| `crates/domain`           | Value objects and invariants (no external deps)         |
| `crates/application`      | Queries/use cases and ports (traits)                    |
| `crates/infrastructure`   | Port implementations                                    |
| `crates/gui`              | Slint UI (`ui/`), presenters, view models, bindings     |
| `crates/shared`           | Small cross-cutting constants                           |
| `crates/app`              | `cherry-git` binary: logging, wiring, lifecycle         |

## Build and run

```bash
cargo run -p cherry-git
```

Log level: `CHERRY_GIT_LOG=debug cargo run -p cherry-git` (default `info`, logs to stderr).

User settings live in `settings.toml` in the per-user config directory
(macOS `~/Library/Application Support/cherry-git/`, Linux
`~/.config/cherry-git/`, Windows `%APPDATA%\cherry-git\`). Delete the file to
reset to defaults. See `docs/decisions/0003-user-settings-persistence.md`.

## Checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo llvm-cov --workspace --all-features --all-targets --fail-under-lines 80
```

Without rustup (e.g. Homebrew Rust), point `cargo-llvm-cov` at an LLVM whose
major version matches `rustc -vV`:

```bash
LLVM_COV=$(brew --prefix llvm)/bin/llvm-cov \
LLVM_PROFDATA=$(brew --prefix llvm)/bin/llvm-profdata \
cargo llvm-cov --workspace --all-features --all-targets --fail-under-lines 80
```

### Coverage exclusions

None configured. Slint-generated code is built into `target/` and is ignored
by `cargo-llvm-cov` by default.

## Packaging

Not yet set up. Follow-up: release workflow, macOS bundle/signing/notarization,
Windows installer/signing, Linux package formats.
