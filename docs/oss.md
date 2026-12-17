# Open-source inventory

Every open-source component Cherry Git uses: Rust crates it depends on,
assets bundled into the app, and external programs it runs or is built
with. Keep this file current in the same change that adds, upgrades, or
removes a component (rules in `CLAUDE.md` / `AGENTS.md`, section 12,
"Open-source inventory").

- Cherry Git's own license: MIT (`Cargo.toml`, `[workspace.package]`).
- Last reviewed: 2026-12-16.
- Check: `scripts/oss-summary.sh` lists direct crate dependencies with their
  locked version and license, flags any missing from this file, and
  summarizes the licenses of all crates in `Cargo.lock`.

## Columns

| Column | Meaning |
| --- | --- |
| Requirement | Version requirement in `Cargo.toml` (`[workspace.dependencies]`). |
| Locked | Version resolved in `Cargo.lock`. |
| License | SPDX expression as published by the project. `A OR B`: we may use either. |
| Kind | `runtime` (shipped in the app), `dev` (tests only), `build` (build scripts or tooling, not shipped). |
| Used by | Workspace crates that declare the dependency. |
| Added / Removed | Date of the commit that added it, and of the one that removed it (`—` while in use). |
| Usage | What it does for Cherry Git, and notable feature choices. |
| Obligations | What the license asks of us beyond keeping notices (attribution, source offer, …). |

## Rust crates (direct dependencies)

Workspace-internal crates (`cherry-git-*`) are not listed.

| Name | Requirement | Locked | License | Kind | Used by | Added | Removed | Usage | Obligations |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `slint` | `~1.19` (features `renderer-skia`, `unstable-winit-030`) | 1.19.0 | GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0 | runtime | app, gui, infrastructure | 2026-11-21 | — | UI toolkit: runtime for all `.slint` UI, Skia renderer (OS text rasterizers), winit window attributes per OS. `~` pins patch updates because the `unstable-winit-030` API can change. [github.com/slint-ui/slint](https://github.com/slint-ui/slint) | Used under the Royalty-free license (Cherry Git is MIT, so not GPL-3.0). That license requires a Slint attribution; the About dialog shows the `AboutSlint` widget (option (a) of the license). |
| `slint-build` | `~1.19` | 1.19.0 | GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0 | build | gui (`build.rs`) | 2026-11-21 | — | Compiles `.slint` files to Rust at build time and extracts translatable strings. [github.com/slint-ui/slint](https://github.com/slint-ui/slint) | As `slint`. |
| `i-slint-backend-testing` | `=1.19.0` | 1.19.0 | GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0 | dev | gui | 2026-11-21 | — | Headless Slint backend and mock clock for UI tests. Must match `slint` exactly. [github.com/slint-ui/slint](https://github.com/slint-ui/slint) | Not shipped. |
| `thiserror` | `2` | 2.0.21 | MIT OR Apache-2.0 | runtime | domain, application, gui | 2026-11-21 | — | Derives error types for each layer. [github.com/dtolnay/thiserror](https://github.com/dtolnay/thiserror) | Keep notices. |
| `tracing` | `0.1` | 0.1.44 | MIT | runtime | application, gui, infrastructure, app | 2026-11-21 | — | Structured logging. [github.com/tokio-rs/tracing](https://github.com/tokio-rs/tracing) | Keep notices. |
| `tracing-subscriber` | `0.3` (features `fmt`, `env-filter`, `ansi`) | 0.3.23 | MIT | runtime | app | 2026-11-21 | — | Log formatting and level filtering, set up once in bootstrap; writes to stderr and to the rotating log file. [github.com/tokio-rs/tracing](https://github.com/tokio-rs/tracing) | Keep notices. |
| `serde` | `1` (feature `derive`) | 1.0.229 | MIT OR Apache-2.0 | runtime | infrastructure | 2026-11-21 | — | Serializes settings and stored data. [github.com/serde-rs/serde](https://github.com/serde-rs/serde) | Keep notices. |
| `toml` | `1` | 1.2.1 | MIT OR Apache-2.0 | runtime | infrastructure | 2026-11-21 | — | User settings file format. [github.com/toml-rs/toml](https://github.com/toml-rs/toml) | Keep notices. |
| `dirs` | `6` | 6.0.0 | MIT OR Apache-2.0 | runtime | infrastructure | 2026-11-21 | — | Per-OS config, data, cache, and log directories (log files since 2026-12-05). [github.com/soc/dirs-rs](https://github.com/soc/dirs-rs) | Keep notices. |
| `tempfile` | `3` | 3.27.0 | MIT OR Apache-2.0 | dev | app, application, gui, infrastructure | 2026-11-21 | — | Temporary directories and files in tests. [github.com/Stebalien/tempfile](https://github.com/Stebalien/tempfile) | Not shipped. |
| `rfd` | `0.16` | 0.16.1 | MIT | runtime | infrastructure | 2026-11-21 | — | Native folder chooser (XDG desktop portal on Linux, so no GTK build dependency). [github.com/PolyMeilex/rfd](https://github.com/PolyMeilex/rfd) | Keep notices. |
| `chrono` | `0.4` (feature `clock` only) | 0.4.45 | MIT OR Apache-2.0 | runtime | infrastructure | 2026-11-21 | — | Local time of day for the Welcome greeting. [github.com/chronotope/chrono](https://github.com/chronotope/chrono) | Keep notices. |
| `whoami` | `2.1` (feature `std` only) | 2.1.3 | Apache-2.0 OR BSL-1.0 OR MIT | runtime | infrastructure | 2026-11-21 | — | OS account's full and login names, without hand-written `unsafe`; the OS name and release for the About dialog's system information. [github.com/ardaku/whoami](https://github.com/ardaku/whoami) | Keep notices. |
| `ureq` | `3.5` (feature `rustls` only) | 3.5.2 | MIT OR Apache-2.0 | runtime | infrastructure | 2026-11-21 | — | Blocking HTTPS client for author photos, GitHub/GitLab APIs, and update checks. rustls with bundled web PKI roots. [github.com/algesten/ureq](https://github.com/algesten/ureq) | Keep notices. |
| `image` | `0.25` (features `png`, `jpeg`, `gif`, `ico`, `webp`, `bmp`) | 0.25.10 | MIT OR Apache-2.0 | runtime | infrastructure | 2026-11-21 | — | Decodes, validates, and resizes downloaded photos. [github.com/image-rs/image](https://github.com/image-rs/image) | Keep notices. |
| `sha2` | `0.11` | 0.11.1 | MIT OR Apache-2.0 | runtime | infrastructure | 2026-11-21 | — | Email hashes for Gravatar/Libravatar and cache file names. [github.com/RustCrypto/hashes](https://github.com/RustCrypto/hashes) | Keep notices. |
| `serde_json` | `1` | 1.0.154 | MIT OR Apache-2.0 | runtime | infrastructure | 2026-11-21 | — | Parses GitHub and GitLab API responses, and the bundled third-party license list. [github.com/serde-rs/json](https://github.com/serde-rs/json) | Keep notices. |
| `portable-pty` | `0.9` | 0.9.0 | MIT | runtime | infrastructure | 2026-11-21 | — | Pseudo-terminals for the embedded terminal (openpty on Unix, ConPTY on Windows). Part of the WezTerm project. [github.com/wezterm/wezterm](https://github.com/wezterm/wezterm) | Keep notices. |
| `vt100` | `0.18` | 0.18.1 | MIT | runtime | infrastructure | 2026-11-21 | — | VT/xterm screen emulator for the embedded terminal. [github.com/doy/vt100-rust](https://github.com/doy/vt100-rust) | Keep notices. |
| `arboard` | `3.6` (no default features: text only) | 3.7.0 | MIT OR Apache-2.0 | runtime | infrastructure | 2026-11-21 | — | Clipboard text for pasting into the terminal and for the About dialog's Copy System Information. [github.com/1Password/arboard](https://github.com/1Password/arboard) | Keep notices. |
| `getrandom` | `0.3` | 0.3.4 | MIT OR Apache-2.0 | runtime | infrastructure | 2026-11-22 | — | Secret token for the askpass helper connection. [github.com/rust-random/getrandom](https://github.com/rust-random/getrandom) | Keep notices. |
| `fontdb` | `0.24` (features `std`, `fs`) | 0.24.0 | MIT | runtime | infrastructure | 2026-11-26 | — | Enumerates installed font families for the interface font setting. [github.com/RazrFalcon/fontdb](https://github.com/RazrFalcon/fontdb) | Keep notices. |
| `notify` | `9` | 9.0.0 | CC0-1.0 | runtime | infrastructure | 2026-11-27 | — | Watches the working copy for outside changes (FSEvents, inotify, ReadDirectoryChangesW). [github.com/notify-rs/notify](https://github.com/notify-rs/notify) | None (public domain dedication). |
| `notify-rust` | `~4.18` (default features: pure-Rust `zbus` D-Bus on Linux) | 4.18.2 | MIT OR Apache-2.0 | runtime | infrastructure | 2026-12-06 | — | Desktop notifications when an AI agent in a terminal tab finishes or needs the user, with click reports to show its tab: `NSUserNotificationCenter` (via `mac-notification-sys`) on macOS, toasts (via `tauri-winrt-notification`) on Windows, the freedesktop notification service on Linux. `~4.18` keeps the `zbus` 5 already in the graph (4.19 pulls `zbus` 6). [github.com/hoodie/notify-rust](https://github.com/hoodie/notify-rust) | Keep notices. |
| `pulldown-cmark` | `0.13` (no default features) | 0.13.6 | MIT | runtime | domain | 2026-11-28 | — | Parses README Markdown into blocks for the Readme screen. [github.com/raphlinus/pulldown-cmark](https://github.com/raphlinus/pulldown-cmark) | Keep notices. |
| `regex` | `1` (features `std`, `perf`, `unicode-perl`, `unicode-case`) | 1.13.2 | MIT OR Apache-2.0 | runtime | domain | 2026-11-30 | — | Description-link patterns in commit messages; linear-time matching. [github.com/rust-lang/regex](https://github.com/rust-lang/regex) | Keep notices. |
| `syntect` | `5.3` (no default features; `parsing`, `dump-load`, `regex-fancy`) | 5.3.0 | MIT | runtime | infrastructure | 2026-12-06 | — | Syntax highlighting in the quick file editor: parses text with Sublime Text grammars into TextMate scopes, which Cherry Git maps to its own theme colors (no syntect themes). `regex-fancy` uses the pure-Rust `fancy-regex` engine instead of the Oniguruma C library. [github.com/trishume/syntect](https://github.com/trishume/syntect) | Keep notices. |
| `trash` | `5.4` (no default features; `coinit_apartmentthreaded`, `freedesktop`) | 5.4.0 | MIT | runtime | infrastructure | 2026-12-07 | — | Moves files and folders to the system Trash from the file tree's **Delete…**: `NSFileManager` on macOS (no Finder automation prompt), the shell's file operations (Recycle Bin) on Windows, the freedesktop.org Trash spec on Linux. Without `jiff`, which only dates listed trash items. [github.com/ArturKovacs/trash](https://github.com/ArturKovacs/trash) | Keep notices. |
| `two-face` | `0.5` (no default features; `syntect-fancy`) | 0.5.3+bat-0.27.0 | MIT OR Apache-2.0 | runtime | infrastructure | 2026-12-06 | — | The grammar set from `bat` (many more languages than syntect's defaults, including TOML, TypeScript, Dockerfile), precompiled for `fancy-regex`. [codeberg.org/CosmicHarper/two-face](https://codeberg.org/CosmicHarper/two-face) | Keep notices. The bundled grammars carry their own licenses (MIT, BSD, Apache-2.0, and others), listed in two-face's `acknowledgements_full.md`; distributions should include that list (follow-up: show it in the About dialog). |
| `similar` | `3.2` (no default features; `std`) | 3.2.1 | Apache-2.0 | runtime | domain | 2026-12-07 | — | Line diffs (Myers, with a deadline) for the quick file editor's change markers (which lines differ from the file in the last commit) and for the file view's comparisons (`text_diff`: two versions of a file, with git-style hunks). No dependencies of its own; the `text` feature is left out because the domain splits lines itself. [github.com/mitsuhiko/similar](https://github.com/mitsuhiko/similar) | Keep the license and any NOTICE with distributions (Apache-2.0). |
| `wry` | `0.58` | 0.58.2 | Apache-2.0 OR MIT | runtime | infrastructure, webview-capture | 2026-12-16 | — | The OS web view that shows the embedded code editor (WKWebView, WebView2, WebKitGTK). [github.com/tauri-apps/wry](https://github.com/tauri-apps/wry) | Keep notices. |
| `block2` | `0.6` | 0.6.2 | MIT | runtime | webview-capture (macOS) | 2026-12-16 | — | Completion handler for web view pictures. [github.com/madsmtm/objc2](https://github.com/madsmtm/objc2) | Keep notices. |
| `objc2-app-kit` | `0.3.2` (no default features) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | runtime | webview-capture (macOS) | 2026-12-16 | — | Converts web view pictures to pixels. [github.com/madsmtm/objc2](https://github.com/madsmtm/objc2) | Keep notices. |
| `objc2-foundation` | `0.3.2` (no default features) | 0.3.2 | MIT | runtime | webview-capture (macOS) | 2026-12-16 | — | Data and error types for web view pictures. [github.com/madsmtm/objc2](https://github.com/madsmtm/objc2) | Keep notices. |
| `objc2-web-kit` | `0.3.2` (no default features) | 0.3.2 | Zlib OR Apache-2.0 OR MIT | runtime | webview-capture (macOS) | 2026-12-16 | — | Takes pictures of WKWebView. [github.com/madsmtm/objc2](https://github.com/madsmtm/objc2) | Keep notices. |
| `webview2-com` | `0.39` | 0.39.1 | MIT | runtime | webview-capture (Windows) | 2026-12-16 | — | Takes pictures of WebView2. Must match the version wry uses. [github.com/wravery/webview2-rs](https://github.com/wravery/webview2-rs) | Keep notices. |
| `windows` | `0.62` | 0.62.2 | MIT OR Apache-2.0 | runtime | webview-capture (Windows) | 2026-12-16 | — | Memory stream for WebView2 pictures. Must match the version wry uses. [github.com/microsoft/windows-rs](https://github.com/microsoft/windows-rs) | Keep notices. |
| `gtk` | `0.19` | 0.19.0 | MIT | runtime | infrastructure, webview-capture (Linux) | 2026-12-16 | — | Starts GTK and runs its event loop for the web view. Must match the version wry uses. [github.com/tauri-apps/gtk3-rs](https://github.com/tauri-apps/gtk3-rs) | Keep notices. |
| `webkit2gtk` | `3` (feature `v2_38`) | 3.1.0 | MIT | runtime | webview-capture (Linux) | 2026-12-16 | — | Takes pictures of WebKitGTK. Must match the version wry uses. [github.com/tauri-apps/webkit2gtk-rs](https://github.com/tauri-apps/webkit2gtk-rs) | Keep notices. |

## Bundled assets

| Name | Version | License | Kind | Location | Added | Removed | Modified | Usage | Obligations |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Material Symbols (Rounded, 24px, weight 400, unfilled) by Google | Not pinned; taken from the repository's `symbols/web/` folder | Apache-2.0 | runtime | `crates/gui/ui/resources/icons/` (list of files in its `README.md`) | 2026-11-21 | — | No | UI icons, compiled into the app. `dark_mode.svg` and `light_mode.svg` are drawn for this project and are not covered. [github.com/google/material-design-icons](https://github.com/google/material-design-icons) | Attribution kept in `crates/gui/ui/resources/icons/README.md`. |
| Simple Icons (AI agent logos: Claude, Gemini, Qwen, Kimi, Cline, OpenCode, GitHub Copilot) | 16.39.0 (`icons/` folder) | CC0-1.0; the GitHub Copilot logo is MIT (from GitHub's Octicons) | runtime | `crates/gui/ui/resources/agents/` (files and sources in its `README.md`) | 2026-12-06 | — | No | Logos of the AI agents in the terminal panel's Agent button and menu, compiled into the app. Agents without a logo there (Codex, Amp, Crush, Hermes) get a drawn letter badge. [simpleicons.org](https://simpleicons.org) | MIT notice for the Copilot logo (in the Open Source Licenses list). The logos are trademarks of their owners, used only to name each product (notice in the folder's `README.md`). |

| Monaco Editor | 0.58.0 | MIT; bundled parts are listed in its notices (including Codicons, marked, and DOMPurify 3.5.1 under MPL-2.0 OR Apache-2.0, used under Apache-2.0) | runtime | `crates/infrastructure/assets/editor/` (built from `web/editor/`) | 2026-12-16 | — | Bundled and minified | The embedded code editor. [github.com/microsoft/monaco-editor](https://github.com/microsoft/monaco-editor) | License and notices ship next to the page and in the Open Source Licenses dialog. |
| SPDX license texts | SPDX License List (`license-list-data`, `text/` folder), fetched 2026-12-05 | CC0-1.0 (the list data); each text is its license's own text | runtime | `crates/infrastructure/licenses/spdx/` | 2026-12-05 | — | No | Standard texts of the licenses third-party crates declare, shown in the Open Source Licenses dialog for crates that publish no license file. The two Slint licenses come from the `slint` crate's `LICENSES/` folder. [github.com/spdx/license-list-data](https://github.com/spdx/license-list-data) | None. |
| Skia license | From the Skia source that `skia-bindings` 0.157.0 builds | BSD-3-Clause | runtime | `crates/infrastructure/licenses/extra/Skia-LICENSE.txt` | 2026-12-05 | — | No | Skia's notice, shown in the Open Source Licenses dialog. | This file is the notice BSD-3-Clause asks us to reproduce. |
| Third-party license list | Generated from `Cargo.lock` | Each entry's own license | runtime | `crates/infrastructure/licenses/third_party.json` | 2026-12-05 | — | Generated | Every crate compiled into the app (all supported targets; no build scripts, proc macros, or test-only crates), with its license files, listed in the Open Source Licenses dialog. Regenerate with `scripts/generate-licenses.py` after a `Cargo.lock` change; `scripts/oss-summary.sh` fails while it is stale. | Shipping it is how the app meets the notice requirements of MIT, Apache-2.0, BSD, and similar licenses. |
| Slint attribution (`AboutSlint` widget) | Slint 1.19 | As `slint` | runtime | Shown in `crates/gui/ui/dialogs/about_dialog.slint` | 2026-12-05 | — | No | The "Made with Slint" logo in the About dialog. | Required by the Slint Royalty-free license. |

No fonts are bundled. The UI uses fonts installed on the OS (for example
Monaco, Consolas, or the `fc-match` monospace default).

## External programs

Programs Cherry Git runs as separate processes or uses to build. They are
not linked into or shipped with the app, so their licenses do not apply to
Cherry Git's binary.

| Name | Version | License | Kind | Added | Removed | Usage |
| --- | --- | --- | --- | --- | --- | --- |
| Git | Whatever the user has installed | GPL-2.0-only | runtime (user-installed) | 2026-11-21 | — | All repository operations run the `git` command line. [git-scm.com](https://git-scm.com) |
| fontconfig `fc-match` (Linux) | OS-provided | MIT-style (fontconfig license) | runtime (OS) | 2026-11-26 | — | Default monospace and UI font on Linux. [fontconfig.org](https://www.freedesktop.org/wiki/Software/fontconfig/) |
| xdg-utils `xdg-open` (Linux) | OS-provided | MIT | runtime (OS) | 2026-11-28 | — | Opens URLs and folders in the user's apps. [freedesktop.org/wiki/Software/xdg-utils](https://www.freedesktop.org/wiki/Software/xdg-utils/) |
| `tar` (Linux) | OS-provided (usually GNU tar) | GPL-3.0-or-later (GNU tar) | runtime (OS) | 2026-12-04 | — | Unpacks downloaded update archives. [gnu.org/software/tar](https://www.gnu.org/software/tar/) |
| AI coding-agent CLIs (`claude`, `codex`, `gemini`, `copilot`, `opencode`, `qwen`, `amp`, `crush`, `hermes`, `kimi`, `cline`, …) | Whatever the user has installed | Varies by tool; some are not open source | runtime (optional, user-installed) | 2026-11-22 | — | The assistant features run the agent the user picks (`crates/infrastructure/src/agents/`); since 2026-12-06 agents also run interactively in terminal tabs (Claude Code and Codex get progress hooks for that session only, through `--settings` / `-c notify=…`). Not distributed with Cherry Git. |
| Rust toolchain (rustc, Cargo, rustfmt, Clippy, llvm-tools) | 1.96.0 (`rust-toolchain.toml`) | MIT OR Apache-2.0 | build | 2026-11-21 | — | Compiler, formatter, linter, and coverage tools. [github.com/rust-lang/rust](https://github.com/rust-lang/rust) |
| cargo-llvm-cov | Latest, installed by CI | MIT OR Apache-2.0 | build | 2026-11-21 | — | Line-coverage gate (80%). [github.com/taiki-e/cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov) |
| jq | Any | MIT | build | 2026-12-05 | — | Used by `scripts/oss-summary.sh`. [github.com/jqlang/jq](https://github.com/jqlang/jq) |
| Python 3 | 3.9 or later | PSF-2.0 | build | 2026-12-05 | — | Runs `scripts/generate-licenses.py` (standard library only). [python.org](https://www.python.org) |
| `git` (build) | Whatever the builder has installed | GPL-2.0-only | build | 2026-12-05 | — | `crates/app/build.rs` reads the commit hash for the About dialog's build number; optional. [git-scm.com](https://git-scm.com) |
| WebKitGTK 4.1 and GTK 3 (Linux) | OS-provided | LGPL-2.1-or-later (WebKit parts BSD-2-Clause) | runtime (OS, linked dynamically) | 2026-12-16 | — | The web view of the embedded code editor. Packages must depend on it. [webkitgtk.org](https://webkitgtk.org) |
| WebView2 Runtime (Windows) | OS-provided | Proprietary (Microsoft) | runtime (OS) | 2026-12-16 | — | The web view of the embedded code editor. Not distributed with Cherry Git. |
| Node.js, npm | 26 | MIT; npm Artistic-2.0 | build (editor page only) | 2026-12-16 | — | Builds and tests `web/editor`; not needed for `cargo build`. [nodejs.org](https://nodejs.org) |
| esbuild | 0.28.2 | MIT | build (editor page only) | 2026-12-16 | — | Bundles the editor page. [github.com/evanw/esbuild](https://github.com/evanw/esbuild) |
| TypeScript | 7.0.2 | Apache-2.0 | build (editor page only) | 2026-12-16 | — | Type-checks the editor page. [github.com/microsoft/TypeScript](https://github.com/microsoft/TypeScript) |
| GitHub Action `actions/setup-node` | `v4` | MIT | build (CI) | 2026-12-16 | — | Installs Node.js in CI. [github.com/actions/setup-node](https://github.com/actions/setup-node) |
| GitHub Action `actions/checkout` | `v4` | MIT | build (CI) | 2026-11-21 | — | Checks out the repository in CI. [github.com/actions/checkout](https://github.com/actions/checkout) |
| GitHub Action `dtolnay/rust-toolchain` | `1.96.0` | MIT | build (CI) | 2026-11-21 | — | Installs the pinned toolchain in CI. [github.com/dtolnay/rust-toolchain](https://github.com/dtolnay/rust-toolchain) |
| GitHub Action `Swatinem/rust-cache` | `v2` | LGPL-3.0-only | build (CI) | 2026-11-21 | — | Caches Cargo builds in CI. [github.com/Swatinem/rust-cache](https://github.com/Swatinem/rust-cache) |
| GitHub Action `taiki-e/install-action` | `cargo-llvm-cov` tag | MIT OR Apache-2.0 | build (CI) | 2026-11-21 | — | Installs cargo-llvm-cov in CI. [github.com/taiki-e/install-action](https://github.com/taiki-e/install-action) |

## Transitive dependencies

Summary of all 724 third-party crates in `Cargo.lock` (direct and
transitive, all target platforms) on 2026-12-16, from
`scripts/oss-summary.sh`. Most come from Slint. They are not tracked one by
one; refresh this summary whenever `Cargo.lock` changes.

| License expression | Crates |
| --- | --- |
| MIT OR Apache-2.0 (incl. `Apache-2.0 OR MIT`, `MIT/Apache-2.0`, and other spellings) | 399 |
| MIT | 183 |
| Unicode-3.0 | 27 |
| Zlib OR Apache-2.0 OR MIT (any order) | 25 |
| Apache-2.0 | 17 |
| GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0 (Slint) | 14 |
| Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT | 9 |
| BSD-3-Clause | 6 |
| Unlicense OR MIT (incl. `Unlicense/MIT`) | 6 |
| ISC | 5 |
| Zlib | 3 |
| BSL-1.0 | 3 |
| Other permissive combinations (BSD-2/BSD-3/ISC/BSL/0BSD/CC0 with MIT or Apache-2.0) | 12 |
| MIT OR Apache-2.0 OR LGPL-2.1-or-later | 2 |
| Unlicense, BSD-2-Clause, CC0-1.0, CDLA-Permissive-2.0, Apache-2.0 AND MIT, Apache-2.0 AND ISC, Apache-2.0 WITH LLVM-exception, (MIT OR Apache-2.0) AND Unicode-3.0 | 1 each (8) |
| MPL-2.0 | 5 |

`bstr` (MIT OR Apache-2.0) is counted: `Cargo.lock` lists it as an optional
dependency of `similar`, but it is not built (its feature is off).

Reviewed (copyleft, custom, or weak-copyleft licenses):

- Slint crates (`slint`, `slint-build`, `slint-macros`, `i-slint-*`): used
  under the Slint Royalty-free license; see the `slint` row for the
  attribution obligation.
- `r-efi` (MIT OR Apache-2.0 OR LGPL-2.1-or-later): used under MIT or
  Apache-2.0. UEFI only; not built for Cherry Git's targets.
- `option-ext` (MPL-2.0, via `dirs`): file-level copyleft. Used unmodified,
  so only the license notice and source availability (crates.io) apply.
- `cssparser`, `cssparser-macros`, `dtoa-short`, `selectors` (MPL-2.0, via
  `wry` and `dom_query`, since 2026-12-16): Android only; not built for Cherry
  Git's targets. **Approval pending.**
- Skia: the `renderer-skia` feature builds Google's Skia C++ library
  (BSD-3-Clause) into the app through the `skia-bindings` crate; keep its
  notice with distributions.

## Removed

Components no longer used. Rows move here from the tables above with their
removal date and reason; they are never deleted.

| Name | Last version | License | Kind | Added | Removed | Usage | Reason removed |
| --- | --- | --- | --- | --- | --- | --- | --- |
| — | | | | | | | None removed yet. |
