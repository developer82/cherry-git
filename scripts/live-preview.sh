#!/usr/bin/env bash
# Runs Cherry Git with Slint hot reload: edits to `.slint` files show up in
# the running app on save, with no rebuild.
#
#   scripts/live-preview.sh [APP_ARGS...]
#
# The UI is interpreted at run time instead of compiled into Rust, so
# rebuilding after a `.slint` change takes seconds instead of the full
# generated-code compile. For development only: never ship this build.
#
# Builds into its own target directory (target/live-preview) so switching
# between this and normal builds does not rebuild either one.
set -euo pipefail

cd "$(dirname "$0")/.."

export SLINT_LIVE_PREVIEW=1
export CARGO_TARGET_DIR=target/live-preview

exec cargo run -p cherry-git --features slint/live-preview -- "$@"
