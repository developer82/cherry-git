//! Ports for finding, downloading, and installing application updates.
//!
//! Every method blocks on network or file I/O; call them off the UI
//! thread.

use std::path::{Path, PathBuf};

use cherry_git_domain::{PendingUpdate, Release, UpdateTarget};
use thiserror::Error;

use crate::ports::cancellation::CancellationToken;

/// Why an update step failed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum UpdateError {
    /// The release host could not be reached or answered with an error.
    #[error("the update server could not be reached: {0}")]
    Unreachable(String),
    /// The release host refused more requests for now.
    #[error("too many update checks; try again later")]
    RateLimited,
    /// The release host's answer could not be understood.
    #[error("the update server sent an unexpected answer: {0}")]
    InvalidResponse(String),
    /// The release does not list a checksum for the archive.
    #[error("the update has no checksum")]
    ChecksumMissing,
    /// The downloaded archive does not match its published checksum.
    #[error("the downloaded update is damaged")]
    ChecksumMismatch,
    /// The download is larger than any real update.
    #[error("the update is too large")]
    TooLarge,
    /// The user stopped the operation.
    #[error("cancelled")]
    Cancelled,
    /// This copy of the application cannot update itself (for example a
    /// development build, or an operating system without release builds).
    #[error("this copy of Cherry Git cannot update itself")]
    Unsupported,
    /// The application's folder cannot be written.
    #[error("no permission to replace the application: {0}")]
    PermissionDenied(String),
    /// A file could not be read or written.
    #[error("update files could not be written: {0}")]
    Io(String),
}

/// How much of a download has arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadProgress {
    /// Bytes received so far.
    pub downloaded: u64,
    /// The download's full size, when known.
    pub total: Option<u64>,
}

impl DownloadProgress {
    /// Progress from 0 to 100, or `None` when the size is unknown.
    #[must_use]
    pub fn percent(self) -> Option<u8> {
        let total = self.total.filter(|total| *total > 0)?;
        let percent = self.downloaded.min(total).saturating_mul(100) / total;
        u8::try_from(percent).ok()
    }
}

/// Lists the published releases of the application.
pub trait ReleaseFeed: Send + Sync {
    /// The published (non-draft) releases, in any order.
    ///
    /// # Errors
    ///
    /// [`UpdateError::Unreachable`], [`UpdateError::RateLimited`], or
    /// [`UpdateError::InvalidResponse`].
    fn releases(&self) -> Result<Vec<Release>, UpdateError>;
}

/// Downloads update files and manages the downloaded archives.
pub trait UpdateDownloader: Send + Sync {
    /// Reads a small text file, such as `SHA256SUMS`.
    ///
    /// # Errors
    ///
    /// [`UpdateError::Unreachable`] or [`UpdateError::InvalidResponse`].
    fn fetch_text(&self, url: &str) -> Result<String, UpdateError>;

    /// Downloads `url` into the update folder as `file_name`, reporting
    /// progress, and returns the stored file's path. The file is kept only
    /// when its SHA-256 checksum equals `expected_sha256`.
    ///
    /// # Errors
    ///
    /// [`UpdateError::ChecksumMismatch`], [`UpdateError::Cancelled`],
    /// [`UpdateError::TooLarge`], [`UpdateError::Unreachable`], or
    /// [`UpdateError::Io`].
    fn download(
        &self,
        url: &str,
        file_name: &str,
        expected_sha256: &[u8; 32],
        progress: &dyn Fn(DownloadProgress),
        cancel: &CancellationToken,
    ) -> Result<PathBuf, UpdateError>;

    /// Whether `path` exists and its SHA-256 checksum is `sha256`.
    fn is_intact(&self, path: &Path, sha256: &[u8; 32]) -> bool;

    /// Deletes a downloaded archive; a missing file is not an error.
    fn discard(&self, path: &Path);
}

/// Replaces the running application with a downloaded update.
pub trait UpdateInstaller: Send + Sync {
    /// The operating system and processor releases are chosen for, or
    /// `None` when no release builds exist for this computer.
    fn target(&self) -> Option<UpdateTarget>;

    /// Installs the archive in place of the running application. The
    /// running copy keeps working until it quits.
    ///
    /// # Errors
    ///
    /// [`UpdateError::Unsupported`], [`UpdateError::PermissionDenied`], or
    /// [`UpdateError::Io`].
    fn install(&self, archive: &Path) -> Result<(), UpdateError>;

    /// Starts the newly installed application.
    ///
    /// # Errors
    ///
    /// [`UpdateError::Io`] if it could not be started.
    fn relaunch(&self) -> Result<(), UpdateError>;
}

/// Remembers a downloaded update until it is installed.
pub trait PendingUpdateStore: Send + Sync {
    /// The remembered update, if any.
    ///
    /// # Errors
    ///
    /// [`UpdateError::Io`] if the record exists but cannot be read.
    fn load(&self) -> Result<Option<PendingUpdate>, UpdateError>;

    /// Remembers `update`, replacing any earlier one.
    ///
    /// # Errors
    ///
    /// [`UpdateError::Io`] if the record cannot be written.
    fn save(&self, update: &PendingUpdate) -> Result<(), UpdateError>;

    /// Forgets the remembered update.
    ///
    /// # Errors
    ///
    /// [`UpdateError::Io`] if the record cannot be removed.
    fn clear(&self) -> Result<(), UpdateError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_needs_a_known_size() {
        let unknown = DownloadProgress {
            downloaded: 5,
            total: None,
        };
        assert_eq!(unknown.percent(), None);
        let empty = DownloadProgress {
            downloaded: 0,
            total: Some(0),
        };
        assert_eq!(empty.percent(), None);
    }

    #[test]
    fn percent_rounds_down_and_stops_at_one_hundred() {
        let progress = |downloaded| DownloadProgress {
            downloaded,
            total: Some(200),
        };
        assert_eq!(progress(0).percent(), Some(0));
        assert_eq!(progress(199).percent(), Some(99));
        assert_eq!(progress(200).percent(), Some(100));
        assert_eq!(progress(500).percent(), Some(100));
    }
}
