//! Domain-level errors.

use thiserror::Error;

/// Violations of domain invariants.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DomainError {
    /// A commit appeared more than once in a history passed to the commit
    /// graph layout.
    #[error("commit {0} appears more than once in the history")]
    DuplicateCommit(String),
    /// Avatar pixel data does not match its dimensions (or a dimension is
    /// zero).
    #[error("invalid {width}x{height} avatar photo")]
    InvalidAvatarPhoto {
        /// Claimed width in pixels.
        width: u32,
        /// Claimed height in pixels.
        height: u32,
    },
    /// A repository is not in the recent repositories list (or there is no
    /// pinned repository at a position).
    #[error("the repository is not in the recent repositories list")]
    RecentRepositoryNotFound,
}
