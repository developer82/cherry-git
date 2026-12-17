# Cherry Git

Cross-platform desktop application built with Rust and [Slint](https://slint.dev),
targeting macOS, Linux, and Windows.

See [AGENTS.md](agents.md) for development rules and
[docs/decisions](docs/decisions) for architecture decisions.

## Prerequisites

- Rust 1.95+ (toolchain pinned to 1.96.0 in `rust-toolchain.toml`; rustup picks it up automatically).
- Linux only: `libfontconfig1-dev libxkbcommon-dev libxcb-shape0-dev libxcb-xfixes0-dev libwebkit2gtk-4.1-dev`
  (Debian/Ubuntu names).
- Network access on the first build: the app uses Slint's Skia renderer,
  whose build downloads prebuilt Skia binaries from GitHub (ADR 0019).
  Set `SKIA_BINARIES_URL` to a local copy for offline builds.
- Runtime: [Git](https://git-scm.com/) 2.30 or later on the `PATH` (Cherry
  Git runs the `git` command for all repository access; the integration tests
  in `crates/infrastructure/tests/` need it too). Force push uses
  `--force-if-includes` (2.30) and merge with stashing uses `--autostash`
  (2.27). Credential prompts reuse the `cherry-git` executable as git's
  `GIT_ASKPASS` / `SSH_ASKPASS` helper (OpenSSH 8.4+ for `SSH_ASKPASS_REQUIRE`).
- Linux runtime: WebKitGTK 4.1 (`libwebkit2gtk-4.1-0`) and GTK 3. The app links
  to them, so packages must depend on them. The embedded code editor needs X11;
  on Wayland the app shows its simple code views.
- Windows runtime: the WebView2 runtime (part of Windows 11) for the embedded
  code editor; without it the app shows its simple code views.
- Only for changing the editor page (`web/editor`): Node.js 26.
- Linux runtime: the "Open repository…" folder chooser uses the XDG desktop
  portal (`xdg-desktop-portal` plus a backend such as
  `xdg-desktop-portal-gtk` or `-kde`).
- Coverage: `cargo install cargo-llvm-cov` and `rustup component add llvm-tools-preview`.

## Layout

| Crate                     | Responsibility                                          |
| ------------------------- | ------------------------------------------------------- |
| `crates/domain`           | Value objects and invariants (no external deps)         |
| `crates/application`      | Queries/use cases and ports (traits)                    |
| `crates/infrastructure`   | Port implementations                                    |
| `crates/gui`              | Slint UI (`ui/`), presenters, view models, bindings     |
| `crates/shared`           | Small cross-cutting constants                           |
| `crates/webview-capture`  | Pictures of the web view (the only `unsafe` code)        |
| `web/editor`              | The Monaco page shown in the web view (TypeScript)      |
| `crates/app`              | `cherry-git` binary: logging, wiring, lifecycle         |

## Build and run

```bash
cargo run -p cherry-git
```

Log level: `CHERRY_GIT_LOG=debug cargo run -p cherry-git` (default `info`). Logs go to stderr
and to a rotating file in the per-user log folder (macOS `~/Library/Logs/cherry-git`, Linux
`~/.local/state/cherry-git/logs`, Windows `%LOCALAPPDATA%\cherry-git\logs`).

Build metadata shown in the About dialog comes from `crates/app/build.rs`: the short commit
hash (needs `git`; set `CHERRY_GIT_BUILD_NUMBER` in CI to override) and the UTC build date
(`SOURCE_DATE_EPOCH` or `CHERRY_GIT_BUILD_DATE` override it).

### UI hot reload

For layout and styling work, run the app with Slint's live preview:

```bash
scripts/live-preview.sh
```

Saving a `.slint` file reloads the running window, with no rebuild. The UI
is interpreted instead of compiled, so this build is for development only.
It uses its own target directory (`target/live-preview`) and does not
invalidate normal builds. It is a macOS/Linux shell script; on Windows, set
`SLINT_LIVE_PREVIEW=1` and `CARGO_TARGET_DIR=target/live-preview`, then run
`cargo run -p cherry-git --features slint/live-preview`.

User settings live in `settings.toml` in the per-user config directory
(macOS `~/Library/Application Support/cherry-git/`, Linux
`~/.config/cherry-git/`, Windows `%APPDATA%\cherry-git\`). Delete the file to
reset to defaults. See `docs/decisions/0003-user-settings-persistence.md`.

Disposable data (commit authors' photos) lives in the per-user cache
directory (macOS `~/Library/Caches/cherry-git/`, Linux `~/.cache/cherry-git/`,
Windows `%LOCALAPPDATA%\cherry-git\`). It can be cleared from Settings →
Storage or by deleting the folder. See
`docs/decisions/0007-author-photos-and-app-cache.md`.

## Editor page

The embedded code editor is a web page built from `web/editor`. Its output is
committed in `crates/infrastructure/assets/editor/`, so building the app needs
no Node.js. After changing the page, rebuild it and commit both:

```bash
cd web/editor
npm ci --ignore-scripts
npx tsc --noEmit
npm test
npm run build
```

See `docs/decisions/0039-embedded-code-editor.md`.

## Checks

`scripts/check.sh` runs the checks in two tiers (macOS and Linux; on
Windows, run the commands below directly):

```bash
scripts/check.sh quick              # format + all workspace tests
scripts/check.sh quick sidebar_     # format + only tests whose names match
scripts/check.sh full               # the full gate CI enforces
```

The full gate is:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo llvm-cov --workspace --all-features --all-targets --fail-under-lines 80
```

The coverage step runs every unit and integration test, so a separate
`cargo test --workspace --all-features` is not needed when it runs.

Build times: the Slint UI compiles into one large generated Rust file, and
each build variant (`cargo build`, `cargo test --workspace`,
`cargo test -p <crate>`, Clippy, coverage) recompiles it separately after any
`.slint` change. Use `cargo test --workspace --all-features` with a test name
filter (`-- <filter>`) rather than `cargo test -p <crate>` so test runs share
one build.

Without rustup (e.g. Homebrew Rust), point `cargo-llvm-cov` at an LLVM whose
major version matches `rustc -vV` (`scripts/check.sh full` does this
automatically when Homebrew's `llvm` is installed):

```bash
LLVM_COV=$(brew --prefix llvm)/bin/llvm-cov \
LLVM_PROFDATA=$(brew --prefix llvm)/bin/llvm-profdata \
cargo llvm-cov --workspace --all-features --all-targets --fail-under-lines 80
```

Tests never use the network. Checks of the author photo sources against the
real services are ignored by default; run them with:

```bash
cargo test -p cherry-git-infrastructure --test avatars_online -- --ignored
```

### Coverage exclusions

None configured. Slint-generated code is built into `target/` and is ignored
by `cargo-llvm-cov` by default. `infrastructure/src/dialogs` (the native
folder chooser) shows a real OS dialog and is not exercised by tests; it is
counted, not excluded. Likewise, the success path of
`infrastructure/src/networking/http.rs` (real HTTPS requests) is covered only
by the ignored online checks above; it is counted, not excluded.

### Open-source inventory

`docs/oss.md` lists every open-source component (crates, bundled assets,
external programs) with its license, version, and the dates it was added
and removed. Update it whenever you add, upgrade, or remove one, then run
(needs `jq` and Python 3):

```bash
scripts/generate-licenses.py   # after any Cargo.lock change: the About dialog's license list
scripts/oss-summary.sh         # fails if a direct dependency is missing from docs/oss.md,
                               # or the license list is out of date
```

The Open Source Licenses dialog reads `crates/infrastructure/licenses/third_party.json`,
which the script builds from the crates compiled into the app (all supported targets) and
their license files; crates without license files get the standard SPDX texts from
`crates/infrastructure/licenses/spdx/`. Release notes (`docs/release_notes_v*.md`) are bundled
for the What's New dialog by `crates/infrastructure/build.rs`.

## Translations

UI strings are written in English (US) with `@tr(...)` in the `.slint`
files. Translations are gettext catalogs bundled into the binary at build
time (`crates/gui/translations/<lang>/LC_MESSAGES/cherry-git-gui.po`); see
`docs/decisions/0005-localization-and-rtl.md`.

Catalogs: `es` (Spanish), `zh_CN` (Chinese, Simplified), `hi` (Hindi),
`ru` (Russian), `he` (Hebrew). After adding or changing a `@tr` string:

```bash
cargo install slint-tr-extractor --version 1.19.0 --locked   # once; match the Slint version
cd crates/gui
slint-tr-extractor $(find ui -name '*.slint' | sort) \
    --package-name cherry-git-gui --package-version 0.1.0 -o translations/cherry-git-gui.pot
msgcat --no-wrap -o translations/cherry-git-gui.pot translations/cherry-git-gui.pot
for po in translations/*/LC_MESSAGES/cherry-git-gui.po; do
    msgmerge --update --no-wrap --backup=none "$po" translations/cherry-git-gui.pot
done
```

Keep every field on one line (`--no-wrap`): the catalog tests read single-line
fields only.

Then translate the new or fuzzy entries in every catalog (remove the
`fuzzy` flags). Each catalog keeps its own `Plural-Forms` header (Chinese:
one form; Russian: three; the others: two). The test
`every_language_translates_every_template_string` fails while any template
string is missing or empty in a catalog.

To add a language: add a `Language` variant (domain), its settings-file value
(infrastructure), its `LanguageChoice` and catalog folder (gui, including the
Settings dialog list), then create
`translations/<folder>/LC_MESSAGES/cherry-git-gui.po` with
`msginit -i translations/cherry-git-gui.pot -l <folder> -o <that path>`.

## Repository settings (shared `.gitconfig`)

Repositories can commit shared Git settings and Cherry Git data (tag
folders) in `.gitconfig` at the repository root, next to `.editorconfig`;
see `docs/decisions/0017-repository-shared-settings.md`. Git reads the file
only after a clone opts in. Cherry Git offers to do this; from the command
line run:

```bash
git config --local include.path ../.gitconfig
```

Review the file first: Git configuration can make Git run programs.

## Packaging

### macOS

```bash
scripts/package-macos.sh
```

Builds a release binary, wraps it in `Cherry Git.app` (icon from
`assets/icons/app-icon-1024.png`), signs it, and writes
`target/dist/Cherry Git-<version>-<arch>.dmg` for the host architecture.

- Signing uses the first "Developer ID Application" identity in the keychain,
  or ad-hoc signing when there is none. Override with `CODESIGN_IDENTITY`.
- Set `NOTARY_PROFILE` to a `xcrun notarytool store-credentials` profile to
  notarize and staple the DMG. Without notarization, other Macs block the
  first launch: right-click the app and choose Open, or run
  `xattr -dr com.apple.quarantine "/Applications/Cherry Git.app"`.

It also writes the in-app update archive
`target/dist/cherry-git-<version>-macos-<arch>.zip` and its checksum line
(`….zip.sha256`).

### Publishing a release (in-app updates)

The app updates itself from this repository's GitHub releases
(`docs/decisions/0030-auto-updates.md`). Nothing is offered unless a
release follows this convention:

- Tag `vX.Y.Z`, or `vX.Y.Z-beta.N` with **Set as a pre-release** checked
  for beta versions (offered only to users who turn on **Include beta
  versions**).
- Attach an archive per platform, named
  `cherry-git-<version>-<os>-<arch>.<ext>` with `<arch>` = `aarch64` or
  `x86_64`:
  - macOS: `cherry-git-<version>-macos-<arch>.zip` holding `Cherry Git.app`
    (from `scripts/package-macos.sh`);
  - Windows: `cherry-git-<version>-windows-<arch>.zip` holding
    `cherry-git.exe`;
  - Linux: `cherry-git-<version>-linux-<arch>.tar.gz` holding `cherry-git`
    (`tar -czf … -C target/release cherry-git`).
- Attach `SHA256SUMS` listing every archive:
  `shasum -a 256 cherry-git-<version>-* > SHA256SUMS` (or concatenate the
  `.sha256` files).

To try an update without publishing to this repository, start the app with
`CHERRY_GIT_UPDATE_REPOSITORY=<owner>/<repo>` pointing at a test repository
whose releases follow the convention. On macOS, development builds started
with `cargo run` are not inside an app bundle and report that updates
aren't available; package an older version and start it with
`CHERRY_GIT_UPDATE_REPOSITORY=… "/Applications/Cherry Git.app/Contents/MacOS/cherry-git"`.

Not yet set up: release workflow, universal (arm64 + x86_64) builds, Windows
installer/signing, Linux package formats.
