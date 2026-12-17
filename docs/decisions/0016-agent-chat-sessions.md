# ADR 0016: Agent chat sessions and history

- Status: Accepted
- Date: 2026-11-26

## Context

ADR 0013 kept one conversation per repository and reopened it every time
the repository opened, including after a restart. "New chat" erased it.
Users want each launch to start with a fresh conversation, while keeping
earlier conversations to look up and continue.

## Decision

- **Sessions.** A repository has any number of saved conversations
  (`ChatSessionId`, `ChatSessionSummary`: title, created, updated, turn
  count). `ChatStore` lists, loads, saves, and deletes them by id.
  `ChatHistory` (application) gives new conversations an id (milliseconds
  since the epoch, process id, counter: ordered by time, unique between
  processes) with the injected `WallClock`, sets the title (the first user
  message, one line, ≤ 60 characters, `ChatTranscript::title` in the
  domain) and the update time when saving, and does not keep conversations
  nothing was said in.
- **Fresh start.** Opening a repository starts a new conversation; nothing
  is loaded from disk. The controller remembers, in memory only, which
  conversation was shown in each repository left during this run, and
  shows it again when the repository is opened again. A conversation gets
  its id when it is first saved.
- **Storage.** `<data dir>/cherry-git/chats/<sha256(root)>/<id>.json`,
  schema version 2 (version 1 plus `title`, `created_at`, `updated_at`,
  `turn_count`). Listing parses only those header fields. Ids are limited
  to `[0-9a-z-]` (≤ 64 characters), so a file name can never leave the
  folder. Unreadable or newer files are skipped in the list and left in
  place. The version 1 file `<sha256(root)>.json` is moved into the folder
  the first time the history is listed (damaged ones stay).
- **Retention.** Unlimited; the user deletes conversations from the menu.
- **Resuming.** `ChatFlow::resume` replaces the shown conversation: the
  request and command in flight are stopped, the generation moves on so
  late answers are ignored, auto-run is kept, and old steps never start.
  Further saves go to the resumed conversation's file.
- **Branching.** "Branch" on a user message resumes the turns before it as a
  conversation without a session, so saving gives it a new id and file; the
  original file is not touched and no link between the two is stored. The
  message goes to the message box and is not sent.
- **UI.** A clock button in the agent panel header opens a popup
  (`ChatHistoryMenu`) with a search field and the rows (title, relative age
  in Slint plural strings, "Current" tag, delete). The list is read when
  the menu opens and filtered in Rust (`present_chat_sessions`); rows are
  updated in place.

## Alternatives considered

- **Keep reopening the last conversation and add a history:** does not
  give the fresh start users asked for.
- **One file with all conversations of a repository:** every save rewrites
  every conversation, and one damaged file loses the whole history.
- **A limit on kept conversations:** the user chose unlimited; files are
  small (≤ 200 turns, command output capped).
- **Random ids (`getrandom`):** would add a dependency to the application
  crate; time, process id, and counter are unique enough and sort by time.

## Consequences

- The history grows until the user deletes conversations.
- The menu shows the list as read when it opened; conversations saved by
  another Cherry Git window while it is open appear the next time.
- Pinned items alone (no message) are no longer saved.
