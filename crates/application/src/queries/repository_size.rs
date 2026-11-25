//! Query measuring the disk space used by the open repository.

use std::path::Path;
use std::sync::Arc;

use crate::errors::ApplicationError;
use crate::ports::cancellation::CancellationToken;
use crate::ports::disk_usage::RepositoryDiskUsage;

/// Which sizes to measure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SizeMetrics {
    /// The git directory (what git downloaded and stores).
    pub repository: bool,
    /// The whole working directory.
    pub directory: bool,
}

impl SizeMetrics {
    /// Whether nothing is to be measured.
    #[must_use]
    pub fn is_empty(self) -> bool {
        !self.repository && !self.directory
    }
}

/// Measured sizes in bytes; `None` for a size that was not asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RepositorySize {
    /// Bytes used by the git directory.
    pub repository: Option<u64>,
    /// Bytes used by the whole working directory.
    pub directory: Option<u64>,
}

/// Measures the requested sizes of a repository.
///
/// Blocks on file I/O, possibly for seconds; run it off the UI thread.
#[derive(Clone)]
pub struct LoadRepositorySize {
    disk_usage: Arc<dyn RepositoryDiskUsage>,
}

impl LoadRepositorySize {
    /// Creates the query with an injected disk-usage port.
    #[must_use]
    pub fn new(disk_usage: Arc<dyn RepositoryDiskUsage>) -> Self {
        Self { disk_usage }
    }

    /// Measures `metrics` of the repository at `root`, stopping early when
    /// `cancel` is set.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::DiskUsage`] if a size cannot be measured or the
    /// measurement is cancelled.
    pub fn execute(
        &self,
        root: &Path,
        metrics: SizeMetrics,
        cancel: &CancellationToken,
    ) -> Result<RepositorySize, ApplicationError> {
        let repository = if metrics.repository {
            Some(self.disk_usage.git_dir_size(root, cancel)?)
        } else {
            None
        };
        let directory = if metrics.directory {
            Some(self.disk_usage.directory_size(root, cancel)?)
        } else {
            None
        };
        Ok(RepositorySize {
            repository,
            directory,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::disk_usage::DiskUsageError;
    use crate::test_support::FakeDiskUsage;

    const BOTH: SizeMetrics = SizeMetrics {
        repository: true,
        directory: true,
    };

    #[test]
    fn measures_both_sizes() {
        let disk = Arc::new(FakeDiskUsage::with_sizes(100, 5000));
        let size = LoadRepositorySize::new(disk.clone())
            .execute(Path::new("/repo"), BOTH, &CancellationToken::new())
            .unwrap();
        assert_eq!(
            size,
            RepositorySize {
                repository: Some(100),
                directory: Some(5000)
            }
        );
        assert_eq!(disk.calls(), ["git /repo", "directory /repo"]);
    }

    #[test]
    fn measures_only_requested_sizes() {
        let disk = Arc::new(FakeDiskUsage::with_sizes(100, 5000));
        let query = LoadRepositorySize::new(disk.clone());
        let cancel = CancellationToken::new();
        let only_directory = SizeMetrics {
            repository: false,
            directory: true,
        };
        let size = query
            .execute(Path::new("/repo"), only_directory, &cancel)
            .unwrap();
        assert_eq!(size.repository, None);
        assert_eq!(size.directory, Some(5000));

        let none = query
            .execute(Path::new("/repo"), SizeMetrics::default(), &cancel)
            .unwrap();
        assert_eq!(none, RepositorySize::default());
        assert_eq!(disk.calls(), ["directory /repo"]);
    }

    #[test]
    fn failures_and_cancellation_are_errors() {
        let disk = Arc::new(FakeDiskUsage {
            fail: true,
            ..FakeDiskUsage::default()
        });
        let result = LoadRepositorySize::new(disk).execute(
            Path::new("/repo"),
            BOTH,
            &CancellationToken::new(),
        );
        assert!(matches!(
            result,
            Err(ApplicationError::DiskUsage(DiskUsageError::Io(_)))
        ));

        let cancel = CancellationToken::new();
        cancel.cancel();
        let disk = Arc::new(FakeDiskUsage::with_sizes(1, 2));
        let result = LoadRepositorySize::new(disk).execute(Path::new("/repo"), BOTH, &cancel);
        assert!(matches!(
            result,
            Err(ApplicationError::DiskUsage(DiskUsageError::Cancelled))
        ));
    }

    #[test]
    fn empty_metrics_measure_nothing() {
        assert!(SizeMetrics::default().is_empty());
        assert!(!BOTH.is_empty());
    }
}
