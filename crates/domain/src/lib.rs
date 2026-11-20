//! Domain layer: entities, value objects, and invariants.
//!
//! This crate must stay independent of Slint, the filesystem, OS APIs,
//! and any async runtime.

pub mod errors;
pub mod value_objects;

pub use errors::DomainError;
pub use value_objects::greeting::Greeting;
