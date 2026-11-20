//! Domain-level errors.

use thiserror::Error;

/// Violations of domain invariants.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DomainError {
    /// A greeting must contain visible text.
    #[error("greeting text must not be empty")]
    EmptyGreeting,
}
