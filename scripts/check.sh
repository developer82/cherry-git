#!/usr/bin/env bash
# Runs the project's checks locally.
#
#   scripts/check.sh quick [TEST_FILTER...]   Format check + workspace tests
#                                             (optionally only tests whose
#                                             names match a filter).
#   scripts/check.sh full                     The full pre-commit/PR gate:
#                                             format, Clippy (warnings denied),
#                                             and every test under coverage
#                                             with the 80% line threshold.
#
# Every cargo command here uses the same `--workspace --all-features`
# arguments, so quick and full share build artifacts instead of rebuilding.
# Coverage builds into its own target directory (target/llvm-cov-target) and
# does not disturb normal builds.
set -euo pipefail

cd "$(dirname "$0")/.."

mode="${1:-quick}"
[[ $# -gt 0 ]] && shift

step() { printf '\n==> %s\n' "$*"; }

# cargo-llvm-cov needs llvm-cov/llvm-profdata. With rustup they come from the
# llvm-tools-preview component (rust-toolchain.toml). Without rustup (e.g.
# Homebrew Rust), fall back to Homebrew's LLVM, whose major version must
# match `rustc -vV`.
configure_llvm_tools() {
    if command -v rustup >/dev/null 2>&1 || [[ -n "${LLVM_COV:-}" ]]; then
        return
    fi
    if command -v brew >/dev/null 2>&1; then
        local llvm
        llvm="$(brew --prefix llvm 2>/dev/null || true)"
        if [[ -x "$llvm/bin/llvm-cov" ]]; then
            export LLVM_COV="$llvm/bin/llvm-cov"
            export LLVM_PROFDATA="$llvm/bin/llvm-profdata"
        fi
    fi
}

case "$mode" in
    quick)
        step "Format"
        cargo fmt --all -- --check
        step "Tests${*:+ matching: $*}"
        cargo test --workspace --all-features -- "$@"
        ;;
    full)
        step "Format"
        cargo fmt --all -- --check
        step "Clippy"
        cargo clippy --workspace --all-targets --all-features -- -D warnings
        # Runs every unit and integration test (a failing test fails this
        # step), then enforces the threshold, so a separate `cargo test`
        # run would only repeat the same tests.
        step "Tests with coverage (>= 80% lines)"
        configure_llvm_tools
        cargo llvm-cov --workspace --all-features --all-targets --fail-under-lines 80
        ;;
    *)
        echo "usage: scripts/check.sh [quick [TEST_FILTER...] | full]" >&2
        exit 2
        ;;
esac

step "All checks passed ($mode)"
