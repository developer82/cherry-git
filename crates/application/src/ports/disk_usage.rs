//! Port for measuring how much disk space a repository uses.

use std::path::Path;

use thiserror::Error;

use crate::ports::cancellation::CancellationToken;

/// Why a disk-usage measurement did not finish.
#[derive(Debug, Error)]
pub enum DiskUsageError {
    /// The measurement was cancelled through its [`CancellationToken`].
    #[error("disk usage measurement cancelled")]
    Cancelled,

    /// The files could not be read.
    #[error("disk usage could not be measured")]
    Io(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// Measures the files of a repository on disk.
///
/// Implementations walk the file tree, which can take seconds for large
/// working directories; never call them on the UI thread. They check
/// `cancel` while walking and return [`DiskUsageError::Cancelled`] soon
/// after it is set.
pub trait RepositoryDiskUsage: Send + Sync {
    /// Bytes used by the git directory (history, objects, refs) of the
    /// repository whose working directory is `root`.
    ///
    /// # Errors
    ///
    /// Returns an error if the git directory cannot be read or the
    /// measurement is cancelled.
    fn git_dir_size(&self, root: &Path, cancel: &CancellationToken) -> Result<u64, DiskUsageError>;

    /// Bytes used by everything under `root`, including the git directory,
    /// untracked files, and build output.
    ///
    /// # Errors
    ///
    /// Returns an error if the directory cannot be read or the measurement
    /// is cancelled.
    fn directory_size(
        &self,
        root: &Path,
        cancel: &CancellationToken,
    ) -> Result<u64, DiskUsageError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_describe_the_failure() {
        assert_eq!(
            DiskUsageError::Cancelled.to_string(),
            "disk usage measurement cancelled"
        );
        assert_eq!(
            DiskUsageError::Io("denied".into()).to_string(),
            "disk usage could not be measured"
        );
    }
}
