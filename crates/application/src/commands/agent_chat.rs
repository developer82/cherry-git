//! Use cases around the side agent's conversation: running a command the
//! agent proposed (in the background), and keeping the conversation of
//! each repository between sessions.

use std::path::Path;
use std::sync::Arc;

use cherry_git_domain::{CommandResult, redact_secrets};

use crate::ports::cancellation::CancellationToken;
use crate::ports::chat_store::{ChatStore, SavedChat};
use crate::ports::command_runner::{CommandRunError, CommandRunner};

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

/// Loads, saves, and forgets each repository's conversation.
#[derive(Clone)]
pub struct ChatHistory {
    store: Arc<dyn ChatStore>,
}

impl ChatHistory {
    /// Creates the use case with an injected store.
    #[must_use]
    pub fn new(store: Arc<dyn ChatStore>) -> Self {
        Self { store }
    }

    /// The conversation saved for `repository`; an empty one when there is
    /// none or it cannot be read (the problem is logged).
    #[must_use]
    pub fn load(&self, repository: &Path) -> SavedChat {
        match self.store.load(repository) {
            Ok(chat) => chat.unwrap_or_default(),
            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "could not load the saved agent conversation"
                );
                SavedChat::default()
            }
        }
    }

    /// Saves `chat` for `repository` (an empty one is forgotten instead).
    /// Failures are logged: losing the history must not interrupt the
    /// user.
    pub fn save(&self, repository: &Path, chat: &SavedChat) {
        let result = if chat.transcript.is_empty() && chat.context.is_empty() {
            self.store.clear(repository)
        } else {
            self.store.save(repository, chat)
        };
        if let Err(error) = result {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "could not save the agent conversation"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Mutex;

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
        chats: Mutex<HashMap<PathBuf, SavedChat>>,
        broken: bool,
    }

    impl ChatStore for FakeStore {
        fn load(&self, repository: &Path) -> Result<Option<SavedChat>, ChatStoreError> {
            if self.broken {
                return Err(ChatStoreError::Malformed("bad".into()));
            }
            Ok(self.chats.lock().unwrap().get(repository).cloned())
        }
        fn save(&self, repository: &Path, chat: &SavedChat) -> Result<(), ChatStoreError> {
            if self.broken {
                return Err(ChatStoreError::Io(std::io::Error::other("disk full")));
            }
            self.chats
                .lock()
                .unwrap()
                .insert(repository.to_owned(), chat.clone());
            Ok(())
        }
        fn clear(&self, repository: &Path) -> Result<(), ChatStoreError> {
            self.chats.lock().unwrap().remove(repository);
            Ok(())
        }
    }

    #[test]
    fn conversations_are_saved_loaded_and_cleared() {
        let store = Arc::new(FakeStore::default());
        let history = ChatHistory::new(Arc::clone(&store) as _);
        let repo = Path::new("/repo");
        assert_eq!(history.load(repo), SavedChat::default());
        let chat = SavedChat {
            transcript: ChatTranscript::from_turns(vec![ChatTurn::User {
                text: "hi".into(),
                context: Vec::new(),
            }]),
            context: vec![ContextItem::WorkingTree],
        };
        history.save(repo, &chat);
        assert_eq!(history.load(repo), chat);
        history.save(repo, &SavedChat::default());
        assert!(store.chats.lock().unwrap().is_empty());
    }

    #[test]
    fn store_failures_are_tolerated() {
        let history = ChatHistory::new(Arc::new(FakeStore {
            broken: true,
            ..FakeStore::default()
        }));
        assert_eq!(history.load(Path::new("/repo")), SavedChat::default());
        history.save(
            Path::new("/repo"),
            &SavedChat {
                context: vec![ContextItem::Conflicts],
                ..SavedChat::default()
            },
        );
    }
}
