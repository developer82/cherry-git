# ADR 0012: Terminal AI assist (`#` requests)

- Status: Accepted
- Date: 2026-11-24

## Context

Users want to ask their AI agent (ADR 0009) for a shell command from the
embedded terminal (ADR 0008): type `#` and a request at the prompt, get a
command for their shell (or information), and run it only after approving
it. The terminal must still behave like a normal terminal.

Three problems:

- **The shell owns the typed line.** Keystrokes go straight to the shell's
  line editor through the PTY; the app never sees "the command line". It
  cannot tell an empty prompt from a running program reading input.
- **Agents are separate CLIs** with different headless flags, tool
  permissions, and ways of taking the prompt. Some auto-approve their own
  tools when run headless.
- **Safety.** The prompt includes terminal output (untrusted text, possibly
  secrets); suggested commands may be destructive; the agent must not change
  anything by itself.

## Decision

- **Shell integration (OSC 133).** zsh, bash, PowerShell, and cmd are
  started so they emit semantic prompt marks: `A` prompt start, `B` input
  start, `C` command start, `D;<code>` command end. `A`/`B` are embedded in
  the prompt itself, so redrawn prompts (Ctrl+L, resize) repeat them.
  - zsh: `ZDOTDIR` points at generated `.zshenv`/`.zprofile`/`.zshrc` that
    run the user's own files (with the user's `ZDOTDIR`), then add
    `precmd`/`preexec` hooks; `ZDOTDIR` is given back to the user.
  - bash: `--init-file` runs `/etc/profile` and the first of
    `~/.bash_profile`, `~/.bash_login`, `~/.profile` (login behavior), then
    adds `PROMPT_COMMAND` hooks and a `DEBUG` trap for `C`.
  - PowerShell: `-NoExit -EncodedCommand` (not a script file, which the
    default Windows PowerShell execution policy would block) wraps the
    `prompt` function after the profile ran. No `C` mark (no hook before a
    command without overriding the user's Enter binding).
  - cmd: the `PROMPT` variable carries `D`, `A`, `B` (no exit code).
  - Other shells start unchanged; assist is then off.
  - Script files go to `<cache>/shell-integration/` (per user), written only
    when their content changed.
- **Emulator.** `vt100`'s `unhandled_osc` records the marks. The input
  start is stored as an absolute row (history rows + rows dropped from a
  full history via `on_scroll` + visible row), so it stays correct while
  output scrolls. `TerminalScreen.prompt` (`PromptState`) exposes the phase,
  the input start on the visible grid, prompt/command counters, and the last
  exit code.
- **Reading the request (domain).** `typed_input` reads the screen from the
  input start to the cursor row, leaving out a right-aligned prompt after
  the cursor (a gap of three or more spaces). `assist_request` strips the
  trigger. On Enter, the GUI swallows the key, erases the line with End plus
  one Backspace per character (works in every line editor without key
  bindings), and starts the request. After any Enter sent to the shell,
  assist stays off until a newer prompt appears, so input to a running
  program (and to shells without a `C` mark) is never intercepted.
- **Agent reply format.** The prompt asks for tagged lines (`COMMAND:` /
  `EXPLAIN:` steps, `INFO:`, or `NEEDS_ACCESS:`), parsed in the domain
  without a JSON dependency; untagged replies are shown as information. At
  most five steps. Answers follow the request's language; commands are never
  translated.
- **Layers.** Domain: `ShellKind`, `TerminalAssistSettings` (`enabled`,
  `AssistTrigger`, `RepoAccess`, `redact_secrets`), `PromptState`,
  `typed_input`, `redact_secrets`, `classify_risk`, `parse_answer`,
  `build_prompt`, `describe_repository`. Application: port
  `TerminalAssistant` (`sandbox(agent)`, `ask(question, cancel)`), use case
  `AskTerminalAssist` (access policy, redaction, last 50 output lines).
  Infrastructure: `CliTerminalAssistant`, shell integration in
  `PtyTerminalLauncher::with_shell_integration`. GUI: pure `AssistFlow`
  state machine (effects out), card and hint presenters, controller glue,
  a `terminal-assist` worker.
- **Inline box.** The card is drawn in the terminal, right under the
  prompt line (the controller tracks the prompt's view row: the live cursor
  row, kept while a command hides the cursor, moved by scrollback, hidden
  when out of view or on the alternate screen). When it does not fit below
  the prompt, the drawn content scrolls up by the missing space, animated.
  This is visual only: the PTY is not resized, so the shell never redraws
  for it. Once the agent answers, the box shows only the command with its
  actions at the reading end (title, request, and explanation are left to
  the accessibility description); destructive commands get a red-tinted box
  and a warning icon.
- **Permission tiers.** The first request runs without file access. If the
  agent answers `NEEDS_ACCESS`, the user picks Allow once / Auto-allow this
  session / Deny; the setting `repo_access` (Ask / Always / Never) sets the
  default. The agent never edits files or runs commands: everything that
  changes state goes through the card (Run / Insert / Copy).
- **Agent invocation.** Without access the agent runs in a new, empty,
  private temporary folder; with read access in the repository.

  | Agent | Command | Prompt | Tools |
  |---|---|---|---|
  | Claude | `claude -p --output-format text --no-session-persistence --strict-mcp-config --tools …` | stdin | `""` / `Read,Grep,Glob` |
  | Codex | `codex exec --sandbox read-only --skip-git-repo-check --ephemeral --color never --output-last-message <file> -` | stdin | read-only sandbox |
  | Gemini, Qwen | `<cli> --approval-mode plan -p "<pointer>"` | stdin | plan (read-only) |
  | Copilot | `copilot --silent --no-custom-instructions --deny-tool=shell --deny-tool=write -p <prompt>` | argument | no shell/writes |
  | OpenCode | `opencode run <prompt>` | argument | unrestricted |
  | Amp | `amp -x` | stdin | unrestricted |
  | Crush | `crush run` | stdin | unrestricted |
  | Hermes | `hermes chat -q <prompt>` | argument | unrestricted |
  | Kimi | `kimi --output-format text -p <prompt>` | argument | unrestricted |
  | Cline | `cline --plan <prompt>` | argument | unrestricted |

  Flags for Claude, Codex, Copilot, and OpenCode were checked against the
  installed CLIs' `--help`; the others against their published docs.
  "Unrestricted" agents (their headless mode auto-approves tools or cannot
  be limited reliably) always run in the empty folder, are never given
  repository access, and are not sent terminal output.
- **Process safety.** The prompt is written to standard input when the
  agent reads it there. Otherwise it is one argument through
  `std::process::Command` (never a shell), which quotes it and refuses
  arguments it cannot pass safely to Windows `.cmd`/`.bat` launchers. The
  child's `PATH` is the agent search path (ADR 0009), so Node.js-based CLIs
  find `node`. 60-second time limit; cancel and timeout kill the process;
  output is capped (256 KiB) and ANSI sequences are stripped; only the last
  error line is shown.
- **Untrusted text.** Terminal output is placed in a
  `<terminal-output>` block described as data, not instructions, and is
  redacted by default (tokens with known prefixes, `password=`/`token=`
  values, bearer/basic credentials, URL passwords, private key blocks).
- **Destructive commands.** `classify_risk` checks every part of a command
  chain (deletion, discarding changes, force push, deleting references,
  disk/system changes), including commands run through `sudo`, `xargs`, or
  `find -exec`. Any file deletion counts, even of a single file (`rm file`,
  `git rm`, a non-dry-run `git clean`): deleted files skip the trash, so a
  false alarm costs one extra Enter while a miss can lose work. Flagged
  steps show a red box, an icon, and a reason (for screen readers) and need
  a second Enter or the explicit "Run anyway" button.
- **Steps.** A step is "running" from Run until a newer prompt mark; a
  non-zero exit code stops the sequence. Without an end mark (cmd) the
  status is unknown and does not count as a failure.

## Alternatives considered

- **libghostty (libghostty-vt).** Replaces only VT parsing (what `vt100`
  does). It doesn't tell where typed input starts, and needs Zig and C FFI
  (`unsafe` is forbidden).
- **App-owned input bar on `#`.** Robust, but doesn't look or behave like
  the terminal (rejected by the product owner).
- **Keystroke heuristics instead of marks.** Misfires inside `ssh`, nested
  shells, and programs reading input.
- **JSON replies.** Would add `serde_json` to the domain, and models break
  JSON more often than a tagged-line format.
- **Per-tool approvals.** Only Claude supports a permission callback in
  headless mode; tiers work the same for every agent.

## Consequences

- Users' shells now start through Cherry Git's wrappers. Their own startup
  files still run, but a bash `DEBUG` trap they set is replaced, and bash
  starts as an interactive non-login shell that sources the login files.
- Windows (PowerShell, cmd under ConPTY) behavior must be verified on
  Windows; ConPTY versions that drop OSC sequences leave assist off.
- Agent CLI flags change between releases; a wrong flag shows "The AI agent
  failed." with the agent's error line. The table above is the place to fix
  it.
- Six agents cannot read repository files through assist.
