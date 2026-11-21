//! Persistence adapters.

pub mod settings_file;

pub use settings_file::{InMemorySettingsStore, TomlSettingsStore};
