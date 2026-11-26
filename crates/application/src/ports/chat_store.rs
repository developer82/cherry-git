//! Port for keeping each repository's side-agent conversation between
//! sessions.

use std::path::Path;

use cherry_git_domain::{ChatTranscript, ContextItem};
use thiserror::Error;

/// A repository's saved conversation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SavedChat {
    /// The conversation.
    pub transcript: ChatTranscript,
    /// Items pinned to the next message.
    pub context: Vec<ContextItem>,
}

/// Why a conversation could not be loaded or saved.
#[derive(Debug, Error)]
pub enum ChatStoreError {
    /// Reading or writing the file failed.
    #[error("could not access the saved conversation")]
    Io(#[source] std::io::Error),
    /// The saved file is not understood (damaged or from a newer version).
    #[error("the saved conversation is not readable: {0}")]
    Malformed(String),
}

/// Stores one conversation per repository (by its root folder).
pub trait ChatStore: Send + Sync {
    /// The conversation saved for `repository`, if any.
    ///
    /// # Errors
    ///
    /// [`ChatStoreError`] when it exists but cannot be read.
    fn load(&self, repository: &Path) -> Result<Option<SavedChat>, ChatStoreError>;

    /// Saves `chat` for `repository`, replacing what was saved.
    ///
    /// # Errors
    ///
    /// [`ChatStoreError::Io`] when it cannot be written.
    fn save(&self, repository: &Path, chat: &SavedChat) -> Result<(), ChatStoreError>;

    /// Forgets the conversation of `repository`.
    ///
    /// # Errors
    ///
    /// [`ChatStoreError::Io`] when it cannot be removed.
    fn clear(&self, repository: &Path) -> Result<(), ChatStoreError>;
}
