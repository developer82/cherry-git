//! Infrastructure layer: concrete implementations of application ports.
//!
//! Platform-specific code belongs under a `platform` module with
//! `#[cfg(target_os = ...)]` submodules (see AGENTS.md §6).

pub mod filesystem;
pub mod greeting;
pub mod persistence;
pub mod platform;

pub use greeting::StaticGreetingSource;
pub use persistence::{InMemorySettingsStore, TomlSettingsStore};
