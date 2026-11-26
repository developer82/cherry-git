//! Each repository's side-agent conversations (its chat history), saved
//! as versioned JSON files, one per conversation, in a folder named by a
//! hash of the repository's root path.
//!
//! Location: `<data dir>/cherry-git/chats/<sha256 of the path>/<id>.json`.
//! Schema (version 2):
//!
//! ```json
//! {
//!   "version": 2,
//!   "repository": "/home/me/code/orbit-api",
//!   "title": "Why did the rebase fail?",
//!   "created_at": 1764140000000,
//!   "updated_at": 1764140123000,
//!   "turn_count": 3,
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
//! Times are milliseconds since the Unix epoch. The file name is the
//! conversation's id. Version 1 kept a single conversation per repository
//! in `<sha256 of the path>.json` (no title or times); it is moved into the
//! history the first time the history is listed.
//!
//! Command output was already stripped of secrets when it was recorded.
//! A file from a newer version or a damaged file is reported as malformed
//! (and left in place). Command risk is not stored: it is worked out again
//! on load.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cherry_git_application::{
    ChatSessionId, ChatSessionSummary, ChatStore, ChatStoreError, SavedChat, SavedSession,
};
use cherry_git_domain::{
    ChatAnswer, ChatTranscript, ChatTurn, CommandResult, ContextItem, SuggestedStep, classify_risk,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::atomic_file::write_atomically;

/// Schema version written by this build.
const SCHEMA_VERSION: u32 = 2;

/// Extension of conversation files.
const EXTENSION: &str = "json";

#[derive(Debug, Serialize, Deserialize)]
struct ChatFile {
    version: u32,
    #[serde(default)]
    repository: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    created_at: u64,
    #[serde(default)]
    updated_at: u64,
    #[serde(default)]
    turn_count: usize,
    #[serde(default)]
    turns: Vec<TurnEntry>,
    #[serde(default)]
    context: Vec<ContextEntry>,
}

/// The part of a [`ChatFile`] the history list needs (the rest is
/// skipped while parsing).
#[derive(Debug, Deserialize)]
struct ChatHeader {
    version: u32,
    #[serde(default)]
    title: String,
    #[serde(default)]
    created_at: u64,
    #[serde(default)]
    updated_at: u64,
    #[serde(default)]
    turn_count: usize,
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

/// Milliseconds since the Unix epoch (0 before it).
fn to_millis(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |elapsed| {
        u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
    })
}

fn from_millis(millis: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(millis)
}

fn parse_file(bytes: &[u8]) -> Result<ChatFile, ChatStoreError> {
    let file: ChatFile = serde_json::from_slice(bytes)
        .map_err(|error| ChatStoreError::Malformed(error.to_string()))?;
    check_version(file.version)?;
    Ok(file)
}

fn check_version(version: u32) -> Result<(), ChatStoreError> {
    if version > SCHEMA_VERSION {
        return Err(ChatStoreError::Malformed(format!(
            "version {version} is newer than {SCHEMA_VERSION}"
        )));
    }
    Ok(())
}

fn chat_of(file: ChatFile) -> SavedChat {
    SavedChat {
        transcript: ChatTranscript::from_turns(
            file.turns.into_iter().map(ChatTurn::from).collect(),
        ),
        context: file.context.into_iter().map(ContextItem::from).collect(),
    }
}

fn file_of(repository: &Path, session: &SavedSession) -> ChatFile {
    let chat = &session.chat;
    ChatFile {
        version: SCHEMA_VERSION,
        repository: repository.display().to_string(),
        title: session.summary.title.clone(),
        created_at: to_millis(session.summary.created),
        updated_at: to_millis(session.summary.updated),
        turn_count: chat.transcript.turns().len(),
        turns: chat
            .transcript
            .turns()
            .iter()
            .map(TurnEntry::from)
            .collect(),
        context: chat.context.iter().map(ContextEntry::from).collect(),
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

    fn repository_key(repository: &Path) -> String {
        let digest = Sha256::digest(repository.as_os_str().as_encoded_bytes());
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// The folder of `repository`'s conversations.
    fn folder_for(&self, repository: &Path) -> PathBuf {
        self.directory.join(Self::repository_key(repository))
    }

    fn file_for(&self, repository: &Path, id: &ChatSessionId) -> PathBuf {
        self.folder_for(repository)
            .join(format!("{}.{EXTENSION}", id.as_str()))
    }

    /// Where version 1 kept the repository's only conversation.
    fn legacy_file_for(&self, repository: &Path) -> PathBuf {
        self.directory
            .join(format!("{}.{EXTENSION}", Self::repository_key(repository)))
    }

    /// Moves a version 1 conversation of `repository` into its history.
    /// A damaged one is left in place (and logged).
    fn migrate_legacy(&self, repository: &Path) -> Result<(), ChatStoreError> {
        let legacy = self.legacy_file_for(repository);
        let bytes = match fs::read(&legacy) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(ChatStoreError::Io(error)),
        };
        let file = match parse_file(&bytes) {
            Ok(file) => file,
            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "could not move an old agent conversation into the history"
                );
                return Ok(());
            }
        };
        let changed = fs::metadata(&legacy)
            .and_then(|metadata| metadata.modified())
            .unwrap_or(UNIX_EPOCH);
        let chat = chat_of(file);
        if !chat.transcript.is_empty() {
            let session = SavedSession {
                summary: ChatSessionSummary {
                    id: ChatSessionId::generated(u128::from(to_millis(changed)), 0, 0),
                    title: chat.transcript.title(),
                    created: changed,
                    updated: changed,
                    turns: chat.transcript.turns().len(),
                },
                chat,
            };
            self.save(repository, &session)?;
        }
        fs::remove_file(&legacy).map_err(ChatStoreError::Io)
    }

    /// The summary of the conversation file at `path`, if it is one this
    /// build understands.
    fn summary_of(path: &Path) -> Option<ChatSessionSummary> {
        if path.extension().and_then(|extension| extension.to_str()) != Some(EXTENSION) {
            return None;
        }
        let id = ChatSessionId::parse(path.file_stem()?.to_str()?)?;
        let parsed = fs::read(path)
            .map_err(ChatStoreError::Io)
            .and_then(|bytes| {
                serde_json::from_slice::<ChatHeader>(&bytes)
                    .map_err(|error| ChatStoreError::Malformed(error.to_string()))
            })
            .and_then(|header| check_version(header.version).map(|()| header));
        match parsed {
            Ok(header) => Some(ChatSessionSummary {
                id,
                title: header.title,
                created: from_millis(header.created_at),
                updated: from_millis(header.updated_at),
                turns: header.turn_count,
            }),
            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "skipping an unreadable agent conversation"
                );
                None
            }
        }
    }
}

impl ChatStore for JsonChatStore {
    fn list(&self, repository: &Path) -> Result<Vec<ChatSessionSummary>, ChatStoreError> {
        self.migrate_legacy(repository)?;
        let entries = match fs::read_dir(self.folder_for(repository)) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(ChatStoreError::Io(error)),
        };
        let mut sessions = Vec::new();
        for entry in entries {
            let entry = entry.map_err(ChatStoreError::Io)?;
            if let Some(summary) = Self::summary_of(&entry.path()) {
                sessions.push(summary);
            }
        }
        sort_newest_first(&mut sessions);
        Ok(sessions)
    }

    fn load(
        &self,
        repository: &Path,
        id: &ChatSessionId,
    ) -> Result<Option<SavedChat>, ChatStoreError> {
        let bytes = match fs::read(self.file_for(repository, id)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(ChatStoreError::Io(error)),
        };
        parse_file(&bytes).map(|file| Some(chat_of(file)))
    }

    fn save(&self, repository: &Path, session: &SavedSession) -> Result<(), ChatStoreError> {
        let bytes = serde_json::to_vec_pretty(&file_of(repository, session))
            .map_err(|error| ChatStoreError::Io(io::Error::other(error)))?;
        write_atomically(&self.file_for(repository, &session.summary.id), &bytes)
            .map_err(ChatStoreError::Io)
    }

    fn delete(&self, repository: &Path, id: &ChatSessionId) -> Result<(), ChatStoreError> {
        match fs::remove_file(self.file_for(repository, id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(ChatStoreError::Io(error)),
            _ => Ok(()),
        }
    }
}

/// Most recently changed first (newest id first on a tie).
fn sort_newest_first(sessions: &mut [ChatSessionSummary]) {
    sessions.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.id.cmp(&a.id)));
}

type MemoryChats = HashMap<PathBuf, HashMap<ChatSessionId, SavedSession>>;

/// Keeps conversations in memory only (no data directory available).
#[derive(Debug, Default)]
pub struct InMemoryChatStore {
    chats: Mutex<MemoryChats>,
}

impl InMemoryChatStore {
    fn chats(&self) -> Result<MutexGuard<'_, MemoryChats>, ChatStoreError> {
        self.chats
            .lock()
            .map_err(|_| ChatStoreError::Malformed("lock poisoned".into()))
    }
}

impl ChatStore for InMemoryChatStore {
    fn list(&self, repository: &Path) -> Result<Vec<ChatSessionSummary>, ChatStoreError> {
        let mut sessions: Vec<ChatSessionSummary> = self
            .chats()?
            .get(repository)
            .map(|sessions| {
                sessions
                    .values()
                    .map(|session| session.summary.clone())
                    .collect()
            })
            .unwrap_or_default();
        sort_newest_first(&mut sessions);
        Ok(sessions)
    }

    fn load(
        &self,
        repository: &Path,
        id: &ChatSessionId,
    ) -> Result<Option<SavedChat>, ChatStoreError> {
        Ok(self
            .chats()?
            .get(repository)
            .and_then(|sessions| sessions.get(id))
            .map(|session| session.chat.clone()))
    }

    fn save(&self, repository: &Path, session: &SavedSession) -> Result<(), ChatStoreError> {
        self.chats()?
            .entry(repository.to_owned())
            .or_default()
            .insert(session.summary.id.clone(), session.clone());
        Ok(())
    }

    fn delete(&self, repository: &Path, id: &ChatSessionId) -> Result<(), ChatStoreError> {
        if let Some(sessions) = self.chats()?.get_mut(repository) {
            sessions.remove(id);
        }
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

    fn session(id: &str, updated: u64, chat: SavedChat) -> SavedSession {
        SavedSession {
            summary: ChatSessionSummary {
                id: ChatSessionId::parse(id).unwrap(),
                title: chat.transcript.title(),
                created: from_millis(1_000),
                updated: from_millis(updated),
                turns: chat.transcript.turns().len(),
            },
            chat,
        }
    }

    fn id(text: &str) -> ChatSessionId {
        ChatSessionId::parse(text).unwrap()
    }

    #[test]
    fn conversations_round_trip_per_repository() {
        let directory = tempfile::tempdir().unwrap();
        let store = JsonChatStore::new(directory.path().join("chats"));
        let repo = Path::new("/work/repo");
        assert!(store.list(repo).unwrap().is_empty());
        assert!(store.load(repo, &id("a")).unwrap().is_none());

        store.save(repo, &session("a", 2_000, chat())).unwrap();
        store
            .save(repo, &session("b", 3_000, SavedChat::default()))
            .unwrap();
        let loaded = store.load(repo, &id("a")).unwrap().unwrap();
        assert_eq!(loaded, chat());
        let ChatTurn::Agent(answer) = &loaded.transcript.turns()[1] else {
            panic!("expected an answer");
        };
        assert_eq!(
            answer.steps[0].risk,
            CommandRisk::Destructive(DestructiveReason::ForcePush)
        );

        let list = store.list(repo).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, id("b"), "most recent first");
        assert_eq!(list[1], session("a", 2_000, chat()).summary);
        assert_eq!(list[1].title, "Clean up?");
        assert_eq!(list[1].turns, 3);

        assert!(store.list(Path::new("/work/other")).unwrap().is_empty());
        store.delete(repo, &id("a")).unwrap();
        store.delete(repo, &id("a")).unwrap();
        assert!(store.load(repo, &id("a")).unwrap().is_none());
        assert_eq!(store.list(repo).unwrap().len(), 1);
    }

    #[test]
    fn damaged_and_newer_files_are_malformed_and_left_out_of_the_list() {
        let directory = tempfile::tempdir().unwrap();
        let store = JsonChatStore::new(directory.path().to_owned());
        let repo = Path::new("/repo");
        store.save(repo, &session("good", 5, chat())).unwrap();
        let folder = store.folder_for(repo);
        fs::write(store.file_for(repo, &id("bad")), b"{not json").unwrap();
        fs::write(store.file_for(repo, &id("new")), br#"{"version": 99}"#).unwrap();
        fs::write(folder.join("notes.txt"), b"x").unwrap();
        fs::write(folder.join("Bad Name.json"), br#"{"version": 2}"#).unwrap();
        assert!(matches!(
            store.load(repo, &id("bad")),
            Err(ChatStoreError::Malformed(_))
        ));
        assert!(matches!(
            store.load(repo, &id("new")),
            Err(ChatStoreError::Malformed(_))
        ));
        let list = store.list(repo).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, id("good"));
        assert!(store.file_for(repo, &id("bad")).exists(), "left in place");

        fs::write(store.file_for(repo, &id("empty")), br#"{"version": 1}"#).unwrap();
        assert_eq!(
            store.load(repo, &id("empty")).unwrap(),
            Some(SavedChat::default())
        );
    }

    #[test]
    fn the_old_single_conversation_moves_into_the_history() {
        let directory = tempfile::tempdir().unwrap();
        let store = JsonChatStore::new(directory.path().to_owned());
        let repo = Path::new("/repo");
        let mut legacy = file_of(repo, &session("x", 0, chat()));
        legacy.version = 1;
        let legacy_path = store.legacy_file_for(repo);
        fs::write(&legacy_path, serde_json::to_vec(&legacy).unwrap()).unwrap();

        let list = store.list(repo).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].title, "Clean up?");
        assert_eq!(list[0].turns, 3);
        assert!(list[0].updated > UNIX_EPOCH);
        assert!(!legacy_path.exists());
        assert_eq!(store.load(repo, &list[0].id).unwrap(), Some(chat()));
        assert_eq!(store.list(repo).unwrap().len(), 1, "moved only once");

        // Empty old conversations are dropped; damaged ones stay.
        fs::write(&legacy_path, br#"{"version": 1}"#).unwrap();
        assert_eq!(store.list(repo).unwrap().len(), 1);
        assert!(!legacy_path.exists());
        fs::write(&legacy_path, b"{damaged").unwrap();
        assert_eq!(store.list(repo).unwrap().len(), 1);
        assert!(legacy_path.exists());
    }

    #[test]
    fn unreadable_locations_fail_with_io_errors() {
        let directory = tempfile::tempdir().unwrap();
        let blocker = directory.path().join("file");
        fs::write(&blocker, b"x").unwrap();
        let store = JsonChatStore::new(blocker.join("chats"));
        let repo = Path::new("/repo");
        assert!(matches!(
            store.save(repo, &session("a", 1, chat())),
            Err(ChatStoreError::Io(_))
        ));
        assert!(matches!(store.list(repo), Err(ChatStoreError::Io(_))));

        let as_directory = JsonChatStore::new(directory.path().to_owned());
        fs::create_dir_all(as_directory.file_for(repo, &id("a"))).unwrap();
        assert!(matches!(
            as_directory.load(repo, &id("a")),
            Err(ChatStoreError::Io(_))
        ));
        assert!(matches!(
            as_directory.delete(repo, &id("a")),
            Err(ChatStoreError::Io(_))
        ));
        assert!(as_directory.list(repo).unwrap().is_empty());
    }

    #[test]
    fn memory_store_keeps_chats_for_the_session() {
        let store = InMemoryChatStore::default();
        let repo = Path::new("/repo");
        store.save(repo, &session("a", 1, chat())).unwrap();
        store
            .save(repo, &session("b", 2, SavedChat::default()))
            .unwrap();
        assert_eq!(store.load(repo, &id("a")).unwrap(), Some(chat()));
        let ids: Vec<_> = store
            .list(repo)
            .unwrap()
            .into_iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(ids, [id("b"), id("a")]);
        store.delete(repo, &id("a")).unwrap();
        store.delete(Path::new("/none"), &id("a")).unwrap();
        assert_eq!(store.load(repo, &id("a")).unwrap(), None);
        assert!(store.list(Path::new("/none")).unwrap().is_empty());
    }
}
