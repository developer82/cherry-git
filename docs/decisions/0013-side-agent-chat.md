# ADR 0013: Agent chat in the inspector (side agent)

- Status: Accepted
- Date: 2026-11-25

## Context

The inspector's Agent panel was a static mock. Users want a real chat with
their chosen AI agent (ADR 0009) about the open repository: it should know
the conversation, the repository state, and commits the user points at;
propose git (and other) commands the user runs with one click; learn the
results; and suggest what to ask next. Agent CLIs are one-shot processes
(ADR 0012), differ in flags and in how far their tools can be limited, and
must never change anything on their own.

## Decision

- **Memory by replay.** Each turn re-sends the conversation (newest turns
  first within a 24,000-character budget) with fresh repository state and
  the pinned context. No agent-side sessions: the same behavior for all
  eleven agents, nothing hidden outside the app.
- **Reply format.** Tagged sections, parsed in the domain without JSON:
  `TEXT:` (light Markdown, multi-line), `COMMAND:`/`EXPLAIN:` steps (at
  most 5), `SUGGEST:` follow-ups (2–4, ≤ 60 characters), `NEEDS_ACCESS:`.
  Untagged replies are text.
- **Rendering.** Answers are split into blocks in the domain (paragraphs,
  list items, code). Paragraphs are re-emitted as escaped inline Markdown
  for Slint 1.19's `StyledText` (every ASCII punctuation character of the
  agent's text is backslash-escaped, so only our own bold/code/links are
  interpreted; no HTML from the agent). Commit ids and branch names known
  to the repository become `commit:`/`branch:` links that select them in
  the history. Code blocks are separate, monospace, never mirrored.
- **Context.** `ContextItem` (commit, working tree, branch, file,
  conflicts, operation error). Commits and the working tree are sent with
  message, file stat, and diff (≤ 400 lines per item, ≤ 1,500 in all),
  redacted with `redact_secrets` when Hide secrets is on. Ways to pin: `@`
  mentions, row context menu, Cmd/Ctrl/Shift-click marking, drag and drop,
  Explain/Review, the resolver's and failure toasts' "Ask agent".
- **Access tiers** as in ADR 0012 (`RepoAccess` Ask/Always/Never). With
  access the agent may also run read-only git commands
  (`ToolAccess::ReadOnlyGit`): Claude gets `--tools Read,Grep,Glob,Bash`,
  `--permission-mode dontAsk`, and `--allowedTools Bash(git log:*)`, …
  (13 read-only subcommands); Codex's read-only sandbox already permits
  read-only commands; Gemini/Qwen plan mode and Copilot (shell denied) are
  unchanged. Unrestricted agents never get access and receive no diffs,
  commit bodies, command output, or error text (prompt-injection could
  steer their unrestricted tools); the panel says so.
- **Progress.** `TerminalAssistant::ask_with_progress` (default: plain
  `ask`). Claude runs with `--output-format stream-json --verbose`, Codex
  with `exec --json`; their JSONL events become `AgentActivity` (reading,
  searching, running, thinking), parsed with `serde_json` in infrastructure
  and ignored when unknown. The answer is Claude's `result` event or
  Codex's last-message file. Time limit 5 minutes; Stop cancels.
- **Running commands.** New port `CommandRunner`; `ShellCommandRunner`
  runs the line through the user's shell (`<shell> -l -c` on Unix,
  PowerShell `-Command` or `cmd /D /S /C` on Windows, via `platform`),
  stdin closed, `GIT_TERMINAL_PROMPT=0`, `GIT_EDITOR=true`, pagers `cat`,
  the askpass helper for credentials, output streamed and capped (64 KiB
  kept, 16,000 characters in the result). Unix commands run in their own
  process group so Stop ends the whole tree (`kill -TERM -<pgid>` through
  the `kill` program, no `unsafe`); Windows uses `taskkill /T`. Runs use
  the operation worker, so they never overlap the toolbar's git
  operations, and reload the repository afterwards. Commands needing a
  terminal (`needs_terminal`: editors, pagers, interactive git) go to the
  embedded terminal, which reports the exit code from the next prompt mark
  (OSC 133 `D`); without marks the result is "unknown" and does not stop
  "Run all".
- **State machine.** `ChatFlow` (GUI, pure) owns transcript, pinned items,
  request status, step statuses, and the current batch (single step or Run
  all). Effects out: ask, cancel, run (background/terminal), insert, copy,
  save, reload. When a batch ends its results join the transcript and the
  agent is asked to continue (not when the user stopped it). Destructive
  steps wait for "Run anyway" in every mode.
- **Persistence.** Port `ChatStore`; `JsonChatStore` writes one file per
  conversation, `<data dir>/cherry-git/chats/<sha256(root)>/<id>.json`
  (versioned, atomic, ≤ 200 turns), in memory without a data directory.
  Step statuses are derived again from saved results; risk is recomputed
  on load. See ADR 0016 for sessions and the chat history.
- **UI.** A `AgentBridge` global (like `TerminalBridge`) so the panel works
  in all three inspector layouts without property threading. Rows are
  updated in place (`set_row_data`/push/remove) so message, bubble, chip,
  and status animations run once. Durations are theme tokens. Live output
  and activity are written by workers into a mutex-guarded buffer and shown
  by a 120 ms UI timer while something runs. History drag and drop is done
  in Slint with pointer tracking and an absolute-position hit test against
  the panel (Slint's `DragArea` needs `DataTransfer`, which is only in
  Slint's private API).

- **Auto-run (agent loop).** A saved setting (`agent_auto_run`, header
  switch, on by default) makes every answer's steps start as "Run all" by themselves;
  batch results always go back to the agent, so it loops (propose → run →
  observe → continue) until it answers without commands. The prompt then
  tells the agent its commands run automatically and to work step by step
  and finish with TEXT only. Kept in Cherry Git's loop rather than the
  agents' own tool permissions so it works the same for all agents, every
  command stays visible, and `classify_risk` still stops destructive
  commands for confirmation. A loop guard pauses after 20 automatic rounds
  per user message (`AutoPaused`, Continue). Restored conversations never
  start old steps. With auto-run off, answers made only of read-only
  commands (`is_read_only`: an allow-list of read-only git subcommands and
  text filters, no redirection or command substitution) still run by
  themselves.

## Alternatives considered

- **Agent sessions** (`claude --resume`, `codex exec resume`): cheaper
  memory, but only for two agents, with state outside the app.
- **JSON replies**: a JSON dependency in the domain and brittle output.
- **Running commands only in the terminal**: no captured output to feed
  back to the agent; background runs keep the terminal free.
- **Slint `DragArea`/`DropArea`**: needs `slint::private_unstable_api`.
- **Auto-run through the agents' own tools** (Claude with Bash/Edit
  allowed, `codex --full-auto`): closest to a terminal coding agent and
  allows direct file edits, but only for some agents, bypasses the
  destructive-command check, and shows only what the agent reports.

## Consequences

- A Claude `Bash(git diff:*)` rule also allows `git diff --output=<file>`
  (prefix rules cannot exclude options); the risk is a file write within
  what the user's account can write. Codex enforces read-only in its
  sandbox.
- Background commands run with the login shell's profile; slow profiles
  delay each run. Windows shell behavior is not yet verified on Windows.
- Background runs do not appear in the Git output tab.
- Agent CLI event formats may change; unknown events only reduce progress
  detail.
