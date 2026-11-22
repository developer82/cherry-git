# ADR 0009: AI agent selection and detection

- Status: Accepted
- Date: 2026-11-21

## Context

Cherry Git will hand agent work on a repository to an AI coding agent
running in the background. Users pick which agent in the settings: Claude
(Claude Code), Codex, Gemini, Copilot, OpenCode, Qwen, Amp, Crush, Hermes,
Kimi, or Cline. Agents that are not
installed must be shown but not selectable, so the app has to find out which
ones are installed — on macOS, Linux, and Windows, without blocking the UI.

Two complications:

- **`PATH` of desktop apps.** Apps started from the macOS Dock/Finder or a
  Linux desktop launcher get a minimal `PATH`; the one users rely on (with
  Homebrew, npm, nvm, Volta, Bun, …) is set up by their shell profile.
  Searching only the process `PATH` would report most agents as missing.
- **Disabled choices.** Slint 1.19's standard `ComboBox` takes a list of
  strings and cannot disable individual entries.

## Decision

- **Layers.**
  - `domain`: `AiAgent` value object (eleven agents, `AiAgent::ALL` in display
    order). `UserSettings.ai_agent: Option<AiAgent>`, `None` by default
    (agent work off until the user picks one).
  - `application`: `AgentDetector` port (`installed_agents() ->
    BTreeSet<AiAgent>`; failures count as "not installed") and the
    `DetectInstalledAgents` query.
  - `infrastructure`: `CliAgentDetector` maps each agent to its program
    (`claude`, `codex`, `gemini`, `copilot`, `opencode`, `qwen`, `amp`,
    `crush`, `hermes`, `kimi`, `cline`) and looks
    for it with `platform::find_executable` in
    `platform::program_search_directories()`. The settings file stores
    `ai_agent` (see ADR 0003).
  - `gui`: `AgentDetection` runs detection on a dedicated `agent-detector`
    thread; the settings dialog shows the result through a new `Dropdown`
    component.
- **Search directories** (in order, de-duplicated): the process `PATH`; on
  Unix the `PATH` of the user's interactive login shell; then common
  per-user install folders. The login shell (from `$SHELL` or the account
  database) is run as `$SHELL -i -l -c 'echo <marker>; env'`, and `PATH` is
  read after the marker so text printed by startup files is ignored. It runs
  with stdin closed and a 5-second limit (then it is killed), once per
  process (`OnceLock`). Windows apps inherit the user's `PATH`, so no shell
  is run there; `%APPDATA%\npm` is added for npm global installs.
- **Executable check.** Unix: a regular file (links followed) with an
  execute bit. Windows: a file named with one of the `PATHEXT` extensions
  (default `.COM;.EXE;.BAT;.CMD`), which finds npm's `.cmd` launchers; a
  name that already has an extension is used as is.
- **When.** Detection runs at startup and each time the settings dialog
  opens; a request while one is running is ignored. It runs on its own
  worker so a slow login shell never delays repository work.
- **Selection rules** (presenter `is_agent_available`): `None` is always
  selectable; an agent only when detection has finished and found it. The
  Rust callback re-checks this, so a stale or forged UI request cannot save
  an uninstalled agent. A saved agent that disappears stays selected and the
  dialog warns about it, rather than silently changing the user's choice.
- **Dropdown component** (`ui/components/dropdown.slint`): looks like the
  std (Fluent) `ComboBox` — same height, radius, border, colors (Theme
  `control-*` tokens copied from Slint 1.19's Fluent palette), chevron,
  focus ring, and list items with an accent bar on the current one — but
  opens a `PopupWindow` list whose rows can be disabled. Disabled rows are
  dimmed *and* labelled "Not installed" (not color alone), expose
  `accessible-enabled: false`, and are skipped by Up/Down in the open list.
  The popup gets an explicit height (items × row height) and its content
  fills it: content without a size of its own collapsed, so the menu had no
  background and clicks on rows fell outside the popup and closed it
  instead. At most eight rows show at once; the list scrolls for the rest
  and follows the keyboard highlight. The list fades in (`Theme.menu-appear-duration`). Agent product
  names are not translated; "None" and "Not installed" are.

## Alternatives considered

- **Running `<agent> --version`** — confirms the program works, but starts
  eleven processes, several of them Node.js (seconds), on every
  detection, and some agents print update prompts or need network. Finding the file is enough to decide
  whether the choice is offered.
- **`which`/`where` commands** — one process per agent and still subject to
  the app's minimal `PATH`.
- **Only the process `PATH`** — simplest, but misses most installs on macOS
  when launched from Finder.
- **Std `ComboBox` and rejecting uninstalled choices in Rust** — no way to
  show which entries are unavailable before the user picks one.

## Consequences

- No new dependencies (`dirs`, `portable-pty` were already used).
- Starting an interactive login shell may run user profile code; it is
  bounded by the timeout, has no stdin, and its output is only parsed for
  `PATH`.
- `find_executable` replaced the Windows-only `find_program` helper and is
  shared by the terminal shell lookup.
- The login shell `PATH` is cached per process: an agent installed into a
  folder that was not on any searched path is found after a restart.
- The Windows `PATHEXT` logic is unit-tested only on Windows CI runners.
- Running the selected agent is future work; it will need the resolved
  program path, so the detector may later return paths instead of a set.
