//! Domain layer: entities, value objects, and invariants.
//!
//! This crate must stay independent of Slint, the filesystem, OS APIs,
//! and any async runtime.

pub mod entities;
pub mod errors;
pub mod value_objects;

pub use entities::user_settings::UserSettings;
pub use errors::DomainError;
pub use value_objects::greeting::Greeting;
pub use value_objects::theme_preference::ThemePreference;
