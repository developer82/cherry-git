# ADR 0003: User settings persistence

- Status: Accepted
- Date: 2026-11-21

## Context

User preferences must survive restarts, starting with the color theme
(previously in memory only; every launch followed the OS scheme). More
settings will follow, so the mechanism must be extensible, versioned, and
cross-platform, and must not block the UI thread.

## Decision

- **Layers.**
  - `domain`: `UserSettings` entity and `ThemePreference` value object
    (`System` default, `Dark`, `Light`). No serialization concerns.
  - `application`: `SettingsStore` port (`load -> Option<UserSettings>`,
    `save`), `LoadSettings` query (nothing saved → defaults) and
    `SaveSettings` command.
  - `infrastructure`: `TomlSettingsStore` (file adapter) and
    `InMemorySettingsStore` (session-only fallback);
    `filesystem::settings_file_path()` resolves the location.
  - `app`: picks the store, loads settings at startup, passes them and
    `SaveSettings` to the GUI.
  - `gui`: applies the saved theme, and saves changes through
    `SettingsWriter`.
- **Location.** `dirs::config_dir()/cherry-git/settings.toml` — the
  platform-correct per-user config directory (Application Support on macOS,
  XDG on Linux, `%APPDATA%` on Windows). No hand-written `cfg` code.
- **Format.** TOML with a `version` field (currently `1`). Missing keys take
  defaults; unknown enum values map to the default, so newer or hand-edited
  files still load. A future schema change bumps `version` and adds a
  migration in the adapter.
- **Atomic writes.** Write `settings.toml.tmp`, `sync_all`, then `rename`
  over the target (replaces atomically on all three OSes). On failure the
  temporary file is removed.
- **Threading.** Startup reads the file synchronously in `main`, before the
  window exists: it is tiny, and the theme must apply before the first frame
  to avoid flashing the wrong scheme. Saves never run on the UI thread: UI
  callbacks enqueue the new settings on an `mpsc` channel consumed by a
  dedicated `settings-writer` thread, which saves only the newest queued
  value. On shutdown the channel is closed and the thread joined, so the last
  change is written before exit.
- **Failure handling.** A damaged/unreadable file is logged and replaced by
  defaults; save failures are logged. Neither blocks the app.
- **Theme pinning.** An explicit saved theme is applied with
  `set-color-scheme` at startup even when it matches the OS scheme, so it
  stays fixed if the OS scheme later changes. `System` keeps following the OS.

## Alternatives considered

- **JSON** — equally easy with serde, but less pleasant to read or edit by
  hand; TOML is the Rust ecosystem convention for config.
- **OS preference APIs** (`NSUserDefaults`, registry, GSettings/dconf) —
  three platform adapters, harder to test, and not uniformly available across
  Linux desktops.
- **SQLite** — unnecessary dependency and complexity for a few key/values.
- **Saving synchronously in the UI callback** — simple, but violates the
  no-blocking-I/O-on-the-UI-thread rule (slow or network-mounted home
  directories).

## Consequences

- New dependencies: `serde`, `toml`, `dirs` (infrastructure), `tempfile`
  (dev only).
- Adding a setting = a field on `UserSettings`, a key in the TOML DTO with a
  `serde(default)`, and the GUI wiring to read/save it.
- The `language` key (`en-US` | `he`, see ADR 0005) was added this way
  without bumping `version`: it is optional, so older files still load.
- Save failures are not yet surfaced in the UI (log only).
- The `ai_agent` key (`none` | `claude` | `codex` | `gemini` | `copilot` |
  `opencode` | `qwen` | `amp` | `crush` | `hermes` | `kimi` | `cline`, see
  ADR 0009) was added the same way, also without a
  version bump; missing or unknown values load as `none`.
