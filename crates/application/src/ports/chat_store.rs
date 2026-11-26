//! Port for keeping each repository's side-agent conversations (its chat
//! history) between sessions.

use std::path::Path;
use std::time::SystemTime;

use cherry_git_domain::{ChatTranscript, ContextItem};
use thiserror::Error;

/// Identifies one saved conversation of a repository.
///
/// Always made of ASCII lowercase letters, digits, and `-`, so it is safe
/// as a file name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChatSessionId(String);

impl ChatSessionId {
    /// `text` as an id; `None` when it is empty, longer than 64
    /// characters, or holds anything but `[0-9a-z-]`.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let valid = !text.is_empty()
            && text.len() <= 64
            && text
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        valid.then(|| Self(text.to_owned()))
    }

    /// An id made of hex numbers: `millis` (zero-padded, so ids sort by
    /// time), `process`, and `counter`.
    #[must_use]
    pub fn generated(millis: u128, process: u32, counter: u32) -> Self {
        Self(format!("{millis:011x}-{process:x}-{counter:x}"))
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A conversation's contents.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SavedChat {
    /// The conversation.
    pub transcript: ChatTranscript,
    /// Items pinned to the next message.
    pub context: Vec<ContextItem>,
}

/// What the chat history shows about a saved conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSessionSummary {
    /// The conversation.
    pub id: ChatSessionId,
    /// Its first message, shortened (empty when unknown).
    pub title: String,
    /// When it was started.
    pub created: SystemTime,
    /// When it last changed.
    pub updated: SystemTime,
    /// How many turns it has.
    pub turns: usize,
}

/// A conversation with what the history shows about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedSession {
    /// Id, title, and times.
    pub summary: ChatSessionSummary,
    /// Contents.
    pub chat: SavedChat,
}

/// Why a conversation could not be listed, loaded, or saved.
#[derive(Debug, Error)]
pub enum ChatStoreError {
    /// Reading or writing the file failed.
    #[error("could not access the saved conversation")]
    Io(#[source] std::io::Error),
    /// The saved file is not understood (damaged or from a newer version).
    #[error("the saved conversation is not readable: {0}")]
    Malformed(String),
}

/// Stores the conversations of each repository (by its root folder).
pub trait ChatStore: Send + Sync {
    /// The conversations saved for `repository`, most recently changed
    /// first. Unreadable ones are left out.
    ///
    /// # Errors
    ///
    /// [`ChatStoreError::Io`] when the history cannot be read.
    fn list(&self, repository: &Path) -> Result<Vec<ChatSessionSummary>, ChatStoreError>;

    /// Conversation `id` of `repository`, if it exists.
    ///
    /// # Errors
    ///
    /// [`ChatStoreError`] when it exists but cannot be read.
    fn load(
        &self,
        repository: &Path,
        id: &ChatSessionId,
    ) -> Result<Option<SavedChat>, ChatStoreError>;

    /// Saves `session` for `repository`, replacing the one with its id.
    ///
    /// # Errors
    ///
    /// [`ChatStoreError::Io`] when it cannot be written.
    fn save(&self, repository: &Path, session: &SavedSession) -> Result<(), ChatStoreError>;

    /// Forgets conversation `id` of `repository` (nothing when it does not
    /// exist).
    ///
    /// # Errors
    ///
    /// [`ChatStoreError::Io`] when it cannot be removed.
    fn delete(&self, repository: &Path, id: &ChatSessionId) -> Result<(), ChatStoreError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_file_name_safe() {
        assert_eq!(
            ChatSessionId::parse("19a3f-0001").map(|id| id.as_str().to_owned()),
            Some("19a3f-0001".to_owned())
        );
        let generated = ChatSessionId::generated(255, 16, 1);
        assert_eq!(generated.as_str(), "000000000ff-10-1");
        assert_eq!(ChatSessionId::parse(generated.as_str()), Some(generated));
        for bad in ["", "../x", "A", "a/b", "a.json", &"a".repeat(65)] {
            assert!(ChatSessionId::parse(bad).is_none(), "{bad}");
        }
    }
}
