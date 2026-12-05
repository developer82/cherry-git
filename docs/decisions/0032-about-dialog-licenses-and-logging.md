# ADR 0032: About dialog, bundled licenses and release notes, file logging

- Status: Accepted
- Date: 2026-12-05

## Context

The About dialog showed only the logo, the version, and two hard-coded
links. A professional About experience needs build details, system
information to paste into bug reports, update status, release notes, a way
to reach the logs, and the open-source license notices for everything the
app ships. Several of those had no source in the app:

- No build number or build date was recorded.
- Logs went only to stderr, so a user of a packaged app had no log folder.
- Release notes lived only in `docs/`.
- No license list or texts were in the binary, and Slint's Royalty-free
  license asks for an attribution that was not shown (an open item in
  `docs/oss.md`).
- The repository had no `LICENSE` file.

## Decision

1. **Layers.** Domain types (`AppMetadata`, `BuildInfo`, `ProjectLinks`,
   `SystemInfo`, `ReleaseNotes`, `ThirdPartyComponent`, `LicenseText`) and
   a pure `format_system_report`. Application ports `SystemInfoProvider`,
   `ReleaseNotesSource`, `LicenseCatalog`, and `LogLocation`, with queries
   (`LoadAboutInfo`, `LoadReleaseNotes`, `LoadLicenses`) and commands
   (`CopySystemReport`, `OpenLogFolder`, `OpenProjectLink`). Infrastructure
   adapters bundle their data; the GUI's `AboutController` runs everything
   on the repository worker and fills the `AboutBridge` Slint global.
2. **Build metadata** comes from `crates/app/build.rs`: the short commit
   hash (with `-dirty`) and the UTC date, overridable with
   `CHERRY_GIT_BUILD_NUMBER`, `CHERRY_GIT_BUILD_DATE`, and
   `SOURCE_DATE_EPOCH`. Without `git` both are left out, not invented.
3. **Links** are derived from the GitHub repository that already hosts
   releases (repository, issues, new bug report, feature request) plus the
   website. The model also has documentation, support email, privacy, and
   terms links; unset ones are hidden. Only `http(s)` and plain `mailto:`
   links are opened.
4. **System report**: English labels, only non-sensitive values (versions,
   OS, architecture, toolchain, framework, profile, language). No paths,
   user names, repository data, or settings. It is only copied to the
   clipboard; nothing is uploaded.
5. **File logging**: a second `tracing-subscriber` layer writes to the
   per-user log folder (platform module: `~/Library/Logs/cherry-git`,
   `$XDG_STATE_HOME/cherry-git/logs`, `%LOCALAPPDATA%\cherry-git\logs`)
   through a small hand-written `RotatingLogFile` (5 MiB, one previous
   file). If the folder cannot be created, logging stays stderr-only.
6. **Release notes** (`docs/release_notes_v*.md`) are embedded by
   `crates/infrastructure/build.rs` and rendered with the README Markdown
   pipeline in a What's New dialog.
7. **Licenses**: `scripts/generate-licenses.py` lists every crate compiled
   into the app on any supported target (`cargo tree -e normal,no-proc-macro`)
   with its published license files, or the standard SPDX texts when it
   publishes none, plus Skia and the Material Symbols icons. The output,
   `crates/infrastructure/licenses/third_party.json`, is checked in and
   embedded; `scripts/oss-summary.sh` fails when it is stale. Nothing is
   guessed: an identifier without a text is an error.
8. **Slint attribution**: the About dialog shows the `AboutSlint` widget.
9. **Updates** reuse `UpdateController`: the About update row mirrors the
   title bar's update phase plus the outcome of the last check.

## Alternatives considered

- `cargo-about` / `cargo-deny` for license lists: another tool to install
  in CI and on every developer machine; a stdlib Python script is enough.
- Reading licenses from `~/.cargo/registry` at run time: not available on
  users' machines.
- `tracing-appender` for the log file: a new dependency for a small amount
  of code; its rotation is time-based, not size-based.
- Fetching release notes from GitHub releases: needs the network and shows
  nothing offline.
- A separate About window or settings page: the existing modal dialog keeps
  the app's single-window model.

## Consequences

- After any `Cargo.lock` change, run `scripts/generate-licenses.py`
  (about 915 KiB embedded in the binary).
- New SPDX identifiers in the dependency graph need their text added to
  `crates/infrastructure/licenses/spdx/`.
- Log files exist on users' machines; they must keep excluding secrets.
- Build numbers differ between dirty and clean builds; reproducible builds
  set `SOURCE_DATE_EPOCH` and `CHERRY_GIT_BUILD_NUMBER`.
- Windows and Linux log folders and OS-version strings are untested on
  their own systems so far.
