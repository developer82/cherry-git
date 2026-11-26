//! Use cases around the side agent's conversation: running a command the
//! agent proposed (in the background), and keeping the conversations of
//! each repository (its chat history) between sessions.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use cherry_git_domain::{CommandResult, redact_secrets};

use crate::ports::cancellation::CancellationToken;
use crate::ports::chat_store::{
    ChatSessionId, ChatSessionSummary, ChatStore, SavedChat, SavedSession,
};
use crate::ports::command_runner::{CommandRunError, CommandRunner};
use crate::ports::wall_clock::WallClock;

/// Most output characters kept for a command run from the chat.
pub const MAX_COMMAND_OUTPUT_CHARS: usize = 16_000;

/// Runs a command the user approved in the chat, in the background.
#[derive(Clone)]
pub struct RunAgentCommand {
    runner: Arc<dyn CommandRunner>,
}

impl RunAgentCommand {
    /// Creates the command with an injected runner.
    #[must_use]
    pub fn new(runner: Arc<dyn CommandRunner>) -> Self {
        Self { runner }
    }

    /// Runs `command` in `repository`, streaming its output to `output`.
    /// The result keeps the end of the output, with secrets removed when
    /// `redact` is set.
    ///
    /// # Errors
    ///
    /// [`CommandRunError`] when the shell cannot be started.
    pub fn execute(
        &self,
        command: &str,
        repository: &Path,
        redact: bool,
        cancel: &CancellationToken,
        output: &dyn Fn(&str),
    ) -> Result<CommandResult, CommandRunError> {
        tracing::info!("running a command from the agent chat");
        let exit = self.runner.run(command, repository, cancel, output)?;
        let text = cherry_git_domain::tail_chars(&exit.output, MAX_COMMAND_OUTPUT_CHARS);
        Ok(CommandResult {
            command: command.to_owned(),
            exit_code: exit.exit_code,
            output: if redact {
                redact_secrets(text)
            } else {
                text.to_owned()
            },
            stopped: exit.stopped,
        })
    }
}

/// A conversation that has (or will get) its place in the chat history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSession {
    /// Its id.
    pub id: ChatSessionId,
    /// When it was started.
    pub created: SystemTime,
}

/// Lists, loads, saves, and deletes each repository's conversations.
#[derive(Clone)]
pub struct ChatHistory {
    store: Arc<dyn ChatStore>,
    clock: Arc<dyn WallClock>,
    next: Arc<AtomicU32>,
}

impl ChatHistory {
    /// Creates the use case with an injected store and clock.
    #[must_use]
    pub fn new(store: Arc<dyn ChatStore>, clock: Arc<dyn WallClock>) -> Self {
        Self {
            store,
            clock,
            next: Arc::default(),
        }
    }

    /// A new conversation, started now. Its id orders by time and is
    /// unique between processes (it holds the process id and a counter).
    #[must_use]
    pub fn start(&self) -> ChatSession {
        let created = self.clock.now();
        let millis = created
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_millis());
        let counter = self.next.fetch_add(1, Ordering::Relaxed);
        let id = ChatSessionId::generated(millis, std::process::id(), counter);
        ChatSession { id, created }
    }

    /// The conversations of `repository`, most recent first; none when the
    /// history cannot be read (the problem is logged).
    #[must_use]
    pub fn list(&self, repository: &Path) -> Vec<ChatSessionSummary> {
        self.store.list(repository).unwrap_or_else(|error| {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "could not list the saved agent conversations"
            );
            Vec::new()
        })
    }

    /// Conversation `id` of `repository`; `None` when it is gone or
    /// cannot be read (the problem is logged).
    #[must_use]
    pub fn load(&self, repository: &Path, id: &ChatSessionId) -> Option<SavedChat> {
        self.store.load(repository, id).unwrap_or_else(|error| {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "could not load the saved agent conversation"
            );
            None
        })
    }

    /// Saves `chat` as `session` of `repository`, changed now. A
    /// conversation nothing was said in is not kept. Failures are logged:
    /// losing the history must not interrupt the user.
    pub fn save(&self, repository: &Path, session: &ChatSession, chat: &SavedChat) {
        if chat.transcript.is_empty() {
            return;
        }
        let saved = SavedSession {
            summary: ChatSessionSummary {
                id: session.id.clone(),
                title: chat.transcript.title(),
                created: session.created,
                updated: self.clock.now(),
                turns: chat.transcript.turns().len(),
            },
            chat: chat.clone(),
        };
        if let Err(error) = self.store.save(repository, &saved) {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "could not save the agent conversation"
            );
        }
    }

    /// Deletes conversation `id` of `repository`; whether that worked
    /// (failures are logged).
    pub fn delete(&self, repository: &Path, id: &ChatSessionId) -> bool {
        match self.store.delete(repository, id) {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "could not delete the agent conversation"
                );
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::Duration;

    use cherry_git_domain::{ChatTranscript, ChatTurn, ContextItem};

    use super::*;
    use crate::ports::chat_store::ChatStoreError;
    use crate::ports::command_runner::CommandExit;

    struct FakeRunner;

    impl CommandRunner for FakeRunner {
        fn run(
            &self,
            command: &str,
            _directory: &Path,
            cancel: &CancellationToken,
            output: &dyn Fn(&str),
        ) -> Result<CommandExit, CommandRunError> {
            if command == "missing" {
                return Err(CommandRunError::Io(std::io::Error::other("no shell")));
            }
            output("password=hunter2\n");
            Ok(CommandExit {
                exit_code: Some(0),
                output: "password=hunter2\n".into(),
                stopped: cancel.is_cancelled(),
            })
        }
    }

    #[test]
    fn command_output_is_streamed_and_redacted() {
        let streamed = Mutex::new(String::new());
        let run = RunAgentCommand::new(Arc::new(FakeRunner));
        let result = run
            .execute(
                "git status",
                Path::new("/repo"),
                true,
                &CancellationToken::new(),
                &|text| {
                    streamed.lock().unwrap().push_str(text);
                },
            )
            .unwrap();
        assert_eq!(streamed.into_inner().unwrap(), "password=hunter2\n");
        assert_eq!(result.command, "git status");
        assert_eq!(result.exit_code, Some(0));
        assert!(!result.output.contains("hunter2"));
        assert!(!result.stopped);

        let cancel = CancellationToken::new();
        cancel.cancel();
        let raw = run
            .execute("x", Path::new("/repo"), false, &cancel, &|_| {})
            .unwrap();
        assert!(raw.output.contains("hunter2"));
        assert!(raw.stopped);
        assert!(
            run.execute(
                "missing",
                Path::new("/repo"),
                true,
                &CancellationToken::new(),
                &|_| {}
            )
            .is_err()
        );
    }

    #[derive(Default)]
    struct FakeStore {
        chats: Mutex<HashMap<(PathBuf, ChatSessionId), SavedSession>>,
        broken: bool,
    }

    impl ChatStore for FakeStore {
        fn list(&self, repository: &Path) -> Result<Vec<ChatSessionSummary>, ChatStoreError> {
            if self.broken {
                return Err(ChatStoreError::Io(std::io::Error::other("gone")));
            }
            let mut list: Vec<_> = self
                .chats
                .lock()
                .unwrap()
                .iter()
                .filter(|((repo, _), _)| repo == repository)
                .map(|(_, session)| session.summary.clone())
                .collect();
            list.sort_by_key(|session| std::cmp::Reverse(session.updated));
            Ok(list)
        }
        fn load(
            &self,
            repository: &Path,
            id: &ChatSessionId,
        ) -> Result<Option<SavedChat>, ChatStoreError> {
            if self.broken {
                return Err(ChatStoreError::Malformed("bad".into()));
            }
            Ok(self
                .chats
                .lock()
                .unwrap()
                .get(&(repository.to_owned(), id.clone()))
                .map(|session| session.chat.clone()))
        }
        fn save(&self, repository: &Path, session: &SavedSession) -> Result<(), ChatStoreError> {
            if self.broken {
                return Err(ChatStoreError::Io(std::io::Error::other("disk full")));
            }
            self.chats.lock().unwrap().insert(
                (repository.to_owned(), session.summary.id.clone()),
                session.clone(),
            );
            Ok(())
        }
        fn delete(&self, repository: &Path, id: &ChatSessionId) -> Result<(), ChatStoreError> {
            if self.broken {
                return Err(ChatStoreError::Io(std::io::Error::other("read-only")));
            }
            self.chats
                .lock()
                .unwrap()
                .remove(&(repository.to_owned(), id.clone()));
            Ok(())
        }
    }

    /// A clock that moves one second on every reading.
    #[derive(Default)]
    struct TickingClock(Mutex<u64>);

    impl WallClock for TickingClock {
        fn now(&self) -> SystemTime {
            let mut seconds = self.0.lock().unwrap();
            *seconds += 1;
            UNIX_EPOCH + Duration::from_secs(1_000 + *seconds)
        }
    }

    fn history(store: &Arc<FakeStore>) -> ChatHistory {
        ChatHistory::new(Arc::clone(store) as _, Arc::new(TickingClock::default()))
    }

    fn chat(text: &str) -> SavedChat {
        SavedChat {
            transcript: ChatTranscript::from_turns(vec![ChatTurn::User {
                text: text.into(),
                context: Vec::new(),
            }]),
            context: vec![ContextItem::WorkingTree],
        }
    }

    #[test]
    fn new_conversations_get_distinct_time_ordered_ids() {
        let history = history(&Arc::default());
        let first = history.start();
        let second = history.start();
        assert_ne!(first.id, second.id);
        assert!(first.created < second.created);
        assert!(first.id < second.id);
    }

    #[test]
    fn conversations_are_saved_listed_loaded_and_deleted() {
        let store = Arc::new(FakeStore::default());
        let history = history(&store);
        let repo = Path::new("/repo");
        assert!(history.list(repo).is_empty());

        let first = history.start();
        history.save(repo, &first, &chat("first question"));
        let second = history.start();
        history.save(repo, &second, &chat("second question"));
        history.save(Path::new("/other"), &history.start(), &chat("elsewhere"));

        let list = history.list(repo);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, second.id, "most recent first");
        assert_eq!(list[0].title, "second question");
        assert_eq!(list[0].turns, 1);
        assert_eq!(list[0].created, second.created);
        assert!(list[0].updated > second.created);

        assert_eq!(history.load(repo, &first.id), Some(chat("first question")));
        // Saving again makes it the most recent.
        history.save(repo, &first, &chat("first question"));
        assert_eq!(history.list(repo)[0].id, first.id);

        assert!(history.delete(repo, &first.id));
        assert_eq!(history.load(repo, &first.id), None);
        assert_eq!(history.list(repo).len(), 1);
    }

    #[test]
    fn conversations_without_messages_are_not_kept() {
        let store = Arc::new(FakeStore::default());
        let history = history(&store);
        let mut pinned_only = chat("x");
        pinned_only.transcript = ChatTranscript::default();
        history.save(Path::new("/repo"), &history.start(), &pinned_only);
        assert!(store.chats.lock().unwrap().is_empty());
    }

    #[test]
    fn store_failures_are_tolerated() {
        let store = Arc::new(FakeStore {
            broken: true,
            ..FakeStore::default()
        });
        let history = history(&store);
        let repo = Path::new("/repo");
        let session = history.start();
        assert!(history.list(repo).is_empty());
        assert_eq!(history.load(repo, &session.id), None);
        history.save(repo, &session, &chat("hi"));
        assert!(!history.delete(repo, &session.id));
    }
}
