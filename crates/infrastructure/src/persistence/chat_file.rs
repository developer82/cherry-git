//! Each repository's side-agent conversation, saved as a versioned JSON
//! file named by a hash of the repository's root path.
//!
//! Location: `<data dir>/cherry-git/chats/<sha256 of the path>.json`.
//! Schema (version 1):
//!
//! ```json
//! {
//!   "version": 1,
//!   "repository": "/home/me/code/orbit-api",
//!   "turns": [
//!     { "kind": "user", "text": "…", "context": ["commit 5d02e7a"] },
//!     { "kind": "agent", "text": "…", "steps": [{ "command": "…", "explanation": "…" }],
//!       "suggestions": ["…"] },
//!     { "kind": "results", "results": [{ "command": "…", "exit_code": 0, "output": "…",
//!       "stopped": false }] }
//!   ],
//!   "context": [{ "kind": "commit", "id": "…", "short_id": "…", "subject": "…" }]
//! }
//! ```
//!
//! Command output was already stripped of secrets when it was recorded.
//! A file from a newer version or a damaged file is reported as malformed
//! (and left in place). Command risk is not stored: it is worked out again
//! on load.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use cherry_git_application::{ChatStore, ChatStoreError, SavedChat};
use cherry_git_domain::{
    ChatAnswer, ChatTranscript, ChatTurn, CommandResult, ContextItem, SuggestedStep, classify_risk,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::atomic_file::write_atomically;

/// Schema version written by this build.
const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Serialize, Deserialize)]
struct ChatFile {
    version: u32,
    #[serde(default)]
    repository: String,
    #[serde(default)]
    turns: Vec<TurnEntry>,
    #[serde(default)]
    context: Vec<ContextEntry>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum TurnEntry {
    User {
        text: String,
        #[serde(default)]
        context: Vec<String>,
    },
    Agent {
        #[serde(default)]
        text: String,
        #[serde(default)]
        steps: Vec<StepEntry>,
        #[serde(default)]
        suggestions: Vec<String>,
    },
    Results {
        #[serde(default)]
        results: Vec<ResultEntry>,
    },
}

#[derive(Debug, Serialize, Deserialize)]
struct StepEntry {
    command: String,
    #[serde(default)]
    explanation: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct ResultEntry {
    command: String,
    #[serde(default)]
    exit_code: Option<i32>,
    #[serde(default)]
    output: String,
    #[serde(default)]
    stopped: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum ContextEntry {
    Commit {
        id: String,
        #[serde(default)]
        short_id: String,
        #[serde(default)]
        subject: String,
    },
    WorkingTree,
    Branch {
        name: String,
    },
    File {
        path: String,
    },
    Conflicts,
    OperationError {
        text: String,
    },
}

impl From<&ChatTurn> for TurnEntry {
    fn from(turn: &ChatTurn) -> Self {
        match turn {
            ChatTurn::User { text, context } => Self::User {
                text: text.clone(),
                context: context.clone(),
            },
            ChatTurn::Agent(answer) => Self::Agent {
                text: answer.text.clone(),
                steps: answer
                    .steps
                    .iter()
                    .map(|step| StepEntry {
                        command: step.command.clone(),
                        explanation: step.explanation.clone(),
                    })
                    .collect(),
                suggestions: answer.suggestions.clone(),
            },
            ChatTurn::Results(results) => Self::Results {
                results: results
                    .iter()
                    .map(|result| ResultEntry {
                        command: result.command.clone(),
                        exit_code: result.exit_code,
                        output: result.output.clone(),
                        stopped: result.stopped,
                    })
                    .collect(),
            },
        }
    }
}

impl From<TurnEntry> for ChatTurn {
    fn from(entry: TurnEntry) -> Self {
        match entry {
            TurnEntry::User { text, context } => Self::User { text, context },
            TurnEntry::Agent {
                text,
                steps,
                suggestions,
            } => Self::Agent(ChatAnswer {
                text,
                steps: steps
                    .into_iter()
                    .map(|step| SuggestedStep {
                        risk: classify_risk(&step.command),
                        command: step.command,
                        explanation: step.explanation,
                    })
                    .collect(),
                suggestions,
                needs_access: None,
            }),
            TurnEntry::Results { results } => Self::Results(
                results
                    .into_iter()
                    .map(|result| CommandResult {
                        command: result.command,
                        exit_code: result.exit_code,
                        output: result.output,
                        stopped: result.stopped,
                    })
                    .collect(),
            ),
        }
    }
}

impl From<&ContextItem> for ContextEntry {
    fn from(item: &ContextItem) -> Self {
        match item {
            ContextItem::Commit {
                id,
                short_id,
                subject,
            } => Self::Commit {
                id: id.clone(),
                short_id: short_id.clone(),
                subject: subject.clone(),
            },
            ContextItem::WorkingTree => Self::WorkingTree,
            ContextItem::Branch(name) => Self::Branch { name: name.clone() },
            ContextItem::File(path) => Self::File { path: path.clone() },
            ContextItem::Conflicts => Self::Conflicts,
            ContextItem::OperationError(text) => Self::OperationError { text: text.clone() },
        }
    }
}

impl From<ContextEntry> for ContextItem {
    fn from(entry: ContextEntry) -> Self {
        match entry {
            ContextEntry::Commit {
                id,
                short_id,
                subject,
            } => Self::Commit {
                id,
                short_id,
                subject,
            },
            ContextEntry::WorkingTree => Self::WorkingTree,
            ContextEntry::Branch { name } => Self::Branch(name),
            ContextEntry::File { path } => Self::File(path),
            ContextEntry::Conflicts => Self::Conflicts,
            ContextEntry::OperationError { text } => Self::OperationError(text),
        }
    }
}

/// Stores conversations as JSON files in a folder.
#[derive(Debug, Clone)]
pub struct JsonChatStore {
    directory: PathBuf,
}

impl JsonChatStore {
    /// Stores conversations in `directory` (created when first saving).
    #[must_use]
    pub fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    fn file_for(&self, repository: &Path) -> PathBuf {
        let digest = Sha256::digest(repository.as_os_str().as_encoded_bytes());
        let name: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        self.directory.join(format!("{name}.json"))
    }
}

impl ChatStore for JsonChatStore {
    fn load(&self, repository: &Path) -> Result<Option<SavedChat>, ChatStoreError> {
        let bytes = match fs::read(self.file_for(repository)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(ChatStoreError::Io(error)),
        };
        let file: ChatFile = serde_json::from_slice(&bytes)
            .map_err(|error| ChatStoreError::Malformed(error.to_string()))?;
        if file.version > SCHEMA_VERSION {
            return Err(ChatStoreError::Malformed(format!(
                "version {} is newer than {SCHEMA_VERSION}",
                file.version
            )));
        }
        Ok(Some(SavedChat {
            transcript: ChatTranscript::from_turns(
                file.turns.into_iter().map(ChatTurn::from).collect(),
            ),
            context: file.context.into_iter().map(ContextItem::from).collect(),
        }))
    }

    fn save(&self, repository: &Path, chat: &SavedChat) -> Result<(), ChatStoreError> {
        let file = ChatFile {
            version: SCHEMA_VERSION,
            repository: repository.display().to_string(),
            turns: chat
                .transcript
                .turns()
                .iter()
                .map(TurnEntry::from)
                .collect(),
            context: chat.context.iter().map(ContextEntry::from).collect(),
        };
        let bytes = serde_json::to_vec_pretty(&file)
            .map_err(|error| ChatStoreError::Io(io::Error::other(error)))?;
        fs::create_dir_all(&self.directory).map_err(ChatStoreError::Io)?;
        write_atomically(&self.file_for(repository), &bytes).map_err(ChatStoreError::Io)
    }

    fn clear(&self, repository: &Path) -> Result<(), ChatStoreError> {
        match fs::remove_file(self.file_for(repository)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(ChatStoreError::Io(error)),
            _ => Ok(()),
        }
    }
}

/// Keeps conversations in memory only (no data directory available).
#[derive(Debug, Default)]
pub struct InMemoryChatStore {
    chats: std::sync::Mutex<std::collections::HashMap<PathBuf, SavedChat>>,
}

impl ChatStore for InMemoryChatStore {
    fn load(&self, repository: &Path) -> Result<Option<SavedChat>, ChatStoreError> {
        Ok(self
            .chats
            .lock()
            .map_err(|_| ChatStoreError::Malformed("lock poisoned".into()))?
            .get(repository)
            .cloned())
    }

    fn save(&self, repository: &Path, chat: &SavedChat) -> Result<(), ChatStoreError> {
        self.chats
            .lock()
            .map_err(|_| ChatStoreError::Malformed("lock poisoned".into()))?
            .insert(repository.to_owned(), chat.clone());
        Ok(())
    }

    fn clear(&self, repository: &Path) -> Result<(), ChatStoreError> {
        self.chats
            .lock()
            .map_err(|_| ChatStoreError::Malformed("lock poisoned".into()))?
            .remove(repository);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::{CommandRisk, DestructiveReason};

    use super::*;

    fn chat() -> SavedChat {
        SavedChat {
            transcript: ChatTranscript::from_turns(vec![
                ChatTurn::User {
                    text: "Clean up?".into(),
                    context: vec!["branch old".into()],
                },
                ChatTurn::Agent(ChatAnswer {
                    text: "Yes".into(),
                    steps: vec![SuggestedStep {
                        command: "git push origin --delete old".into(),
                        explanation: "Delete remote".into(),
                        risk: classify_risk("git push origin --delete old"),
                    }],
                    suggestions: vec!["Next".into()],
                    needs_access: None,
                }),
                ChatTurn::Results(vec![CommandResult {
                    command: "git push origin --delete old".into(),
                    exit_code: Some(0),
                    output: "done".into(),
                    stopped: false,
                }]),
            ]),
            context: vec![
                ContextItem::Commit {
                    id: "abcdef".into(),
                    short_id: "abc".into(),
                    subject: "s".into(),
                },
                ContextItem::WorkingTree,
                ContextItem::Branch("main".into()),
                ContextItem::File("a.rs".into()),
                ContextItem::Conflicts,
                ContextItem::OperationError("fatal".into()),
            ],
        }
    }

    #[test]
    fn conversations_round_trip_per_repository() {
        let directory = tempfile::tempdir().unwrap();
        let store = JsonChatStore::new(directory.path().join("chats"));
        let repo = Path::new("/work/repo");
        assert!(store.load(repo).unwrap().is_none());
        store.save(repo, &chat()).unwrap();
        let loaded = store.load(repo).unwrap().unwrap();
        assert_eq!(loaded, chat());
        let ChatTurn::Agent(answer) = &loaded.transcript.turns()[1] else {
            panic!("expected an answer");
        };
        assert_eq!(
            answer.steps[0].risk,
            CommandRisk::Destructive(DestructiveReason::ForcePush)
        );
        assert!(store.load(Path::new("/work/other")).unwrap().is_none());
        store.clear(repo).unwrap();
        store.clear(repo).unwrap();
        assert!(store.load(repo).unwrap().is_none());
    }

    #[test]
    fn damaged_and_newer_files_are_malformed() {
        let directory = tempfile::tempdir().unwrap();
        let store = JsonChatStore::new(directory.path().to_owned());
        let repo = Path::new("/repo");
        fs::write(store.file_for(repo), b"{not json").unwrap();
        assert!(matches!(
            store.load(repo),
            Err(ChatStoreError::Malformed(_))
        ));
        fs::write(store.file_for(repo), br#"{"version": 99}"#).unwrap();
        assert!(matches!(
            store.load(repo),
            Err(ChatStoreError::Malformed(_))
        ));
        fs::write(store.file_for(repo), br#"{"version": 1}"#).unwrap();
        assert_eq!(store.load(repo).unwrap(), Some(SavedChat::default()));
    }

    #[test]
    fn unreadable_locations_fail_with_io_errors() {
        let directory = tempfile::tempdir().unwrap();
        let blocker = directory.path().join("file");
        fs::write(&blocker, b"x").unwrap();
        let store = JsonChatStore::new(blocker.join("chats"));
        assert!(matches!(
            store.save(Path::new("/repo"), &chat()),
            Err(ChatStoreError::Io(_))
        ));
        let as_directory = JsonChatStore::new(directory.path().to_owned());
        fs::create_dir(as_directory.file_for(Path::new("/dir"))).unwrap();
        assert!(matches!(
            as_directory.load(Path::new("/dir")),
            Err(ChatStoreError::Io(_))
        ));
        assert!(matches!(
            as_directory.clear(Path::new("/dir")),
            Err(ChatStoreError::Io(_))
        ));
    }

    #[test]
    fn memory_store_keeps_chats_for_the_session() {
        let store = InMemoryChatStore::default();
        let repo = Path::new("/repo");
        store.save(repo, &chat()).unwrap();
        assert_eq!(store.load(repo).unwrap(), Some(chat()));
        store.clear(repo).unwrap();
        assert_eq!(store.load(repo).unwrap(), None);
    }
}
