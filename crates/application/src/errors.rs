//! Application-level errors.

use cherry_git_domain::DomainError;
use thiserror::Error;

/// Failures that can occur while running a use case or query.
#[derive(Debug, Error)]
pub enum ApplicationError {
    /// A port implementation failed (I/O, network, ...).
    #[error("greeting source is unavailable")]
    GreetingSourceUnavailable(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// Saved user settings exist but could not be read.
    #[error("saved settings could not be loaded")]
    SettingsUnavailable(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// User settings could not be saved.
    #[error("settings could not be saved")]
    SettingsNotSaved(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// Data from a port violated a domain invariant.
    #[error("invalid domain data")]
    InvalidData(#[from] DomainError),
}
