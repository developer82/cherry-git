//! Persistence adapters.

mod atomic_file;
pub mod bookmarks_file;
pub mod chat_file;
pub mod pending_update_file;
pub mod recent_repositories_file;
pub mod settings_file;
pub mod window_state_file;

pub(crate) use atomic_file::write_atomically;
pub use bookmarks_file::{InMemoryBookmarkStore, TomlBookmarkStore};
pub use chat_file::{InMemoryChatStore, JsonChatStore};
pub use pending_update_file::TomlPendingUpdateStore;
pub use recent_repositories_file::{InMemoryRecentRepositoriesStore, TomlRecentRepositoriesStore};
pub use settings_file::{InMemorySettingsStore, TomlSettingsStore};
pub use window_state_file::{InMemoryWindowStateStore, TomlWindowStateStore};
