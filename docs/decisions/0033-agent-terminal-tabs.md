# ADR 0033: AI agents in terminal tabs, agent state, and desktop notifications

- Status: Accepted
- Date: 2026-12-06

## Context

Users run interactive AI coding agents (Claude Code, Codex, Gemini CLI, …)
in a terminal and switch between repositories while they work. Cherry Git
already had terminal tabs per repository (ADR 0008, kept across repository
switches) and agent detection, but no way to start an agent as a tab, no
idea of what an agent was doing, no per-tab close, and nothing that warned
before quitting or switching would stop an agent.

Knowing an agent's state is the hard part: there is no common protocol.
Claude Code has a hook system, Codex can run a `notify` program when a turn
ends, and the others only show text on a terminal.

## Decision

1. **Agent tabs are terminal sessions running another program.**
   `TerminalLaunch` gains `program: TerminalProgram` (`Shell` or
   `Agent(AgentLaunch { agent, resume, report_id })`). The PTY launcher
   runs the agent's executable directly (found on the login `PATH`; `.cmd`
   and `.bat` through `%ComSpec% /D /C` on Windows), in the repository or
   a new worktree. Everything else (screens, tabs per repository, keeping
   sessions) is shared with shell tabs.
2. **Hybrid state.** A pure domain `AgentTracker` turns signals into
   `AgentRunState` (`Starting`, `Idle`, `Working`, `NeedsAttention`,
   `Done`, `Exited`) and an *unread* flag:
   - **Hooks** where the agent has them, added for that session only on the
     command line, so user configuration files are never changed: Claude
     Code gets `--settings` JSON with `SessionStart`, `UserPromptSubmit`,
     `PreToolUse`, `Notification`, and `Stop` hooks (full reports: the
     tracker stops guessing once a hook arrives); Codex gets
     `-c notify=[…]` (turn ends only).
   - **Terminal heuristics** otherwise: Enter → working; BEL or OSC 9 /
     OSC 777 notifications → needs attention; a quiet period
     (`AGENT_QUIET_AFTER`, 8 s) after output → done (needs attention for an
     agent that reports turn ends but has not reported this one).
   The quiet period is checked with a `slint::Timer` that runs only while
   some agent needs it, against an injected clock (tests use a manual one).
3. **Hook channel: reuse the askpass IPC.** Hooks run Cherry Git's own
   executable as `--agent-hook <event>`; it connects to a loopback TCP
   server in the running app and sends a 256-bit token, the session's
   report id, and the event, using the askpass frame protocol (ADR 0011).
   Reports go into a bounded application `AgentHookFeed`, which wakes the
   terminal controller on the UI thread. The channel is internal, not an
   API. The hook process always exits with success, so a failed report
   never disturbs the agent.
4. **Notifications through a port.** `SystemNotifier` (application) is
   implemented by `DesktopNotifier` (infrastructure, `notify-rust`), which
   shows each notification on a short-lived thread that waits for a click
   (at most 32 wait at once). Per-OS preparation lives in
   `infrastructure/platform` (macOS: the app's bundle id; Linux: a default
   action so clicks are reported). The GUI `AgentNotifications` controller
   decides *whether* to notify (finished or needs attention, the user not
   looking, the setting on), queues clicks from any thread, and on the UI
   thread focuses the window, opens the repository and panel, and selects
   the tab. If a notification was missed while the window was in the
   background, activating the window shows the agent instead (fallback for
   systems that do not report clicks).
5. **Guards.** One confirmation dialog (`AgentStopDialog`) serves three
   cases: closing a busy agent's tab, opening another repository while
   sessions are not kept and agents run (`RepositoryController` asks
   through a leave guard before loading), and quitting while any agent
   works or waits. All quit paths go through `MainWindow.close-requested`:
   the title bar, ⌘Q (a `MenuItem` with `role: quit`), the OS
   (`Window::on_close_requested` returns `KeepWindowShown` and forwards),
   and the update relaunch.
6. **Worktrees for agents.** `CreateWorktree::execute_for_agent` picks
   `<parent>/<repo>.worktrees/<agent>-<n>` and branch `agent/<agent>-<n>`
   (first free folder; up to five numbers tried when git refuses) and runs
   `git worktree add -b <branch> -- <path> HEAD`.

7. **Glyphs agents print.** Agent programs draw logos with block elements
   and status lines with Powerline separators, which are in no standard
   font, and Slint falls back only to the system interface font. The
   terminal view draws block elements (U+2580–U+259F), Powerline
   separators and slants (U+E0B0–U+E0BF), and `⏵ ⏴ ⎿` as cell-sized paths (the
   `cell_glyphs` presenter maps each character to an SVG path), as
   iTerm2, WezTerm, and Ghostty do. On macOS the code font is now Menlo
   before Monaco: Monaco lacks `❯`, `✻`, and the block elements.

## Alternatives considered

- **Edit the user's agent configuration** (e.g. `~/.claude/settings.json`)
  to install hooks: rejected; it changes files the user owns and affects
  agents started outside Cherry Git.
- **Only heuristics**: simpler but wrong too often for Claude Code, whose
  permission prompts and long tool runs look like silence.
- **Named pipes / Unix sockets for reports**: would need per-OS code; the
  askpass loopback channel already works on all three systems.
- **Platform notification crates per OS** (`mac-notification-sys`,
  `winrt-notification`, `zbus` directly): `notify-rust` wraps all three
  with click reports; pinned to `~4.18` to reuse the `zbus` 5 already in
  the dependency graph.

## Consequences

- Agent state is exact for Claude Code, partly reported for Codex, and a
  guess for the others; the documentation says so.
- Notification clicks depend on the OS: macOS needs the bundled app (a
  development build notifies as Finder), and macOS may not show banners
  while the app is active; Linux needs a notification service with actions.
- Notifications, the macOS bundle lookup, and click delivery are tested by
  hand on each OS; the decision logic and the controller flows have unit
  tests with a fake notifier and fake terminal sessions.
- New strings are translated in every catalog; the Agent menu and dialog
  use `DirectionalRow` and mirror in Hebrew.
