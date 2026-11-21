//! Domain layer: entities, value objects, and invariants.
//!
//! This crate must stay independent of Slint, the filesystem, OS APIs,
//! and any async runtime.

pub mod entities;
pub mod errors;
pub mod services;
pub mod value_objects;

pub use entities::user_settings::UserSettings;
pub use errors::DomainError;
pub use services::commit_graph::{GraphCommit, GraphEdge, GraphRow, layout_commit_graph};
pub use value_objects::language::{Language, TextDirection};
pub use value_objects::theme_preference::ThemePreference;
