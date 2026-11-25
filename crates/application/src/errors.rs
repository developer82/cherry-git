//! Application-level errors.

use cherry_git_domain::DomainError;
use thiserror::Error;

use crate::ports::disk_usage::DiskUsageError;
use crate::ports::git_repository::GitError;

/// Failures that can occur while running a use case or query.
#[derive(Debug, Error)]
pub enum ApplicationError {
    /// Saved user settings exist but could not be read.
    #[error("saved settings could not be loaded")]
    SettingsUnavailable(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// User settings could not be saved.
    #[error("settings could not be saved")]
    SettingsNotSaved(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// The saved list of recent repositories could not be read.
    #[error("recent repositories could not be loaded")]
    RecentRepositoriesUnavailable(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// The application cache could not be read.
    #[error("cache could not be read")]
    CacheUnavailable(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// The application cache could not be cleared.
    #[error("cache could not be cleared")]
    CacheNotCleared(#[source] Box<dyn std::error::Error + Send + Sync>),

    /// The repository's disk usage could not be measured (or the
    /// measurement was cancelled).
    #[error(transparent)]
    DiskUsage(#[from] DiskUsageError),

    /// A repository could not be read.
    #[error("repository could not be read")]
    Repository(#[from] GitError),

    /// No remote fits to push to (none configured, or several and none
    /// chosen by configuration or named `origin`).
    #[error("no remote to push to")]
    NoPushRemote,

    /// Data from a port violated a domain invariant.
    #[error("invalid domain data")]
    InvalidData(#[from] DomainError),
}

impl ApplicationError {
    /// Whether this is a cancelled disk-usage measurement (not a failure).
    #[must_use]
    pub fn is_cancelled_measurement(&self) -> bool {
        matches!(self, Self::DiskUsage(DiskUsageError::Cancelled))
    }

    /// The git failure behind this error, if it is one.
    #[must_use]
    pub fn git_error(&self) -> Option<&GitError> {
        match self {
            Self::Repository(error) => Some(error),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_error_is_exposed_only_for_repository_failures() {
        let error = ApplicationError::from(GitError::GitNotFound);
        assert!(matches!(error.git_error(), Some(GitError::GitNotFound)));
        assert_eq!(error.to_string(), "repository could not be read");
        let other = ApplicationError::SettingsNotSaved("x".into());
        assert!(other.git_error().is_none());
    }

    #[test]
    fn only_cancelled_measurements_count_as_cancelled() {
        assert!(ApplicationError::from(DiskUsageError::Cancelled).is_cancelled_measurement());
        assert!(!ApplicationError::from(DiskUsageError::Io("x".into())).is_cancelled_measurement());
        assert!(!ApplicationError::NoPushRemote.is_cancelled_measurement());
    }
}
