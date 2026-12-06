# ADR 0008: Embedded terminal (pseudo-terminal + VT emulation)

- Status: Accepted
- Date: 2026-11-21

## Context

The bottom panel showed a placeholder terminal. Users need a real terminal
already in the open repository, where they can run git or any other
command, including interactive and full-screen programs (pagers, editors,
`git add -p`). It must work on macOS, Linux, and Windows, never block the
Slint UI thread, and follow the app's theme. The same panel's "Git output"
tab should list the git commands the app itself runs.

## Decision

- **Pseudo-terminal: `portable-pty`** (from WezTerm): openpty on Unix,
  ConPTY on Windows, behind one API. The shell is chosen per OS in
  `infrastructure::platform::terminal_shell` (Unix: login shell from
  `$SHELL`/account database; Windows: `pwsh` → `powershell` → `%ComSpec%`).
- **Emulation: `vt100`** turns program output into a grid of styled cells
  with 5,000 lines of scrollback. Cursor position, device status, and
  device attribute queries are answered by the adapter (via `vt100`
  callbacks).
- **Ports.** `application` defines `TerminalLauncher` / `TerminalSession`
  (write, resize, scroll, clear, snapshot, terminate), `Clipboard`, and
  `GitActivityObserver`. Domain types are emulator-neutral:
  `TerminalScreen` (rows of `StyledRun`s, cursor, input modes),
  `TerminalSize`, and the key/paste encoders (`encode_key`, `encode_paste`)
  — pure functions, fully unit tested.
- **Threads.** Per session, infrastructure runs a reader (feeds the
  emulator), a writer (queued input, so a program that stops reading never
  blocks the UI), and a waiter (exit code). A change listener is called
  only on the first change after each snapshot, so bursts of output wake
  the UI once. The GUI's `TerminalController` (UI thread) wakes on a
  `ChangeSignal` future, snapshots, and updates only rows that changed.
- **Rendering.** Slint draws the grid: each run is a `Text` at
  `column × cell-width` (cell size measured from the monospace font). Runs
  never mix ASCII and other text, so wide or fallback-font glyphs stay on
  their cells. Colors resolve against 16 themed ANSI tokens; 256-color and
  RGB values are exact. The panel's state and intents live in a Slint
  global (`TerminalBridge`) rather than being threaded through every screen
  component.
- **Git output.** `GitRunner` reports each command (arguments without the
  adapter's internal options, exit code, duration, error output) to a
  bounded `GitActivityFeed` (500 records) shared with the GUI.
- **Clipboard.** `arboard` (text only), read on a worker thread.

## Alternatives considered

- **Line-based command runner** (run each typed line with `sh -c`): simple,
  but no interactive or full-screen programs, no shell state between
  commands. Rejected.
- **`alacritty_terminal`**: more complete emulation, but a larger, less
  stable API that brings its own PTY event loop and threading model.
- **Rendering to an image in Rust**: needs our own font rasterization and
  loses Slint's text rendering, theming, and accessibility.

## Consequences

- Two new dependencies (`portable-pty`, `vt100`; both MIT); `arboard` was
  already in the dependency graph through Slint. No new system libraries.
- PTY behavior differs per OS; the PTY integration tests run on each CI
  runner, but Windows ConPTY must be checked on Windows itself.
- The grid needs a real monospace font. Slint does not resolve the generic
  `monospace` family everywhere (on macOS it fell back to a proportional
  font, misplacing runs and the cursor), so `Theme.font-family-mono` names
  one per OS: Menlo (macOS; Monaco before ADR 0033), Consolas (Windows),
  DejaVu Sans Mono (Linux).
  Since ADR 0015 it is replaced at startup by the first installed of the
  platform's monospace defaults (for example Courier New when Consolas is
  missing).
  If a Linux system lacks DejaVu, bundling a font is the fallback plan.
- Not yet supported: text selection and copy, mouse reporting to programs,
  multiple sessions. `vt100` resizes rows by truncating rather than
  reflowing them.

## Update: shell integration (ADR 0012)

Sessions of zsh, bash, PowerShell, and cmd now start with shell integration
(OSC 133 prompt marks), which the emulator tracks through `vt100`'s
`unhandled_osc` callback. `TerminalScreen.prompt` exposes the result. See
ADR 0012.

## Update: sessions per repository

- Date: 2026-12-06

Opening another repository used to end every terminal tab. Now each
repository keeps its own tabs: `TerminalController` moves the tabs of the
repository left into an in-memory map keyed by repository root
(`State::kept`) and restores that repository's tabs when it opens again
(resized to the current panel). Kept sessions keep running, and their
output still wakes the change signal, which only refreshes the shown tab.
Putting a tab away cancels its Terminal AI request, reports its pending
agent-chat command with an unknown exit code, and drops a start still in
progress (started again on return); the session itself stays alive.

A saved setting, `keep_terminal_sessions` (default `true`), turns this off;
turning it off ends the kept sessions at once. Sessions are never written
to disk: quitting ends every one of them (`finish`).

Alternatives: one controller per repository (more wiring and duplicate
window bindings for no gain), or persisting scrollback across restarts
(out of scope; a running program cannot be restored anyway). Cost: memory
and processes grow with the repositories opened during a run (bounded by
each emulator's 5,000-line scrollback); turning the setting off frees them.
