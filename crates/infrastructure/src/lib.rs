//! Infrastructure layer: concrete implementations of application ports.
//!
//! Platform-specific code belongs under a `platform` module with
//! `#[cfg(target_os = ...)]` submodules (see AGENTS.md §6).

pub mod dialogs;
pub mod filesystem;
pub mod git;
pub mod persistence;
pub mod platform;

pub use dialogs::RfdFolderPicker;
pub use git::GitCli;
pub use persistence::{
    InMemoryRecentRepositoriesStore, InMemorySettingsStore, TomlRecentRepositoriesStore,
    TomlSettingsStore,
};
