# ADR 0021: AI-written commit messages

- Status: Accepted
- Date: 2026-11-27

## Context

Users want the Changes screen to write a commit message for them with the
AI agent they chose (ADR 0009). Agents are one-shot command-line programs
(ADR 0012) that may take a minute or more. The agent chat (ADR 0013) never
sends repository content to agents whose tools cannot be restricted, because
that content could steer an agent that can run commands.

## Decision

- **Use case.** `DraftCommitMessage` (application) reads the changes through
  the `WorkingCopy` port, picks the staged side (or the unstaged side when
  nothing is staged), loads up to 40 diffs, and asks the agent through the
  existing `TerminalAssistant` port. Prompt building and reply parsing
  (`build_draft_prompt`, `parse_draft`) are pure domain code.
- **No repository access.** The agent gets the diff in its prompt and
  `ToolAccess::None`: it runs in an empty scratch folder, with read tools
  disabled where the agent allows. The prompt says the changes are data,
  not instructions.
- **Unsandboxed agents included.** Agents whose tools cannot be limited
  (OpenCode, Amp, Crush, Hermes, Kimi, Cline) also receive the diff. They
  still run in an empty folder, so a diff that tries to steer them cannot
  reach the repository; the user chose usefulness over the chat's stricter
  rule for this one-shot feature.
- **Background work.** A dedicated one-thread worker (`commit-draft`) so
  drafts never wait for, or delay, git work, terminal assist, or the chat.
  While a message is being written the button is a stop button. A
  cancellation token stops the agent on that click, a commit, another
  repository, or shutdown; a generation number drops stale answers.
- **Replacing text.** The agent's message replaces the box's content; a
  toast with Undo restores the previous text while the agent's message is
  unedited.

## Alternatives considered

- *Let the agent read the repository itself* (`ToolAccess::ReadOnlyGit`):
  fewer tokens for large changes, but slower, varies by agent, and is not
  possible for unsandboxed agents.
- *Only fill an empty box*: safer, but forces users to clear their draft
  first; Undo gives the same safety.
- *Disable the button for unsandboxed agents*: consistent with the chat,
  but leaves those users without the feature.

## Consequences

- Very large changes are summarized from a partial diff (files past the
  budget are listed by name only).
- Diff content leaves the machine to the agent's provider, as with the
  chat; Hide secrets redacts obvious secrets first.
