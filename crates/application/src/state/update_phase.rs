//! Where the application is in finding and installing an update.
//!
//! Thread ownership: owned by the UI thread's update controller. The
//! transitions are pure so they can be tested without a window.

use cherry_git_domain::{PendingUpdate, UpdateCandidate};

/// The update workflow's state.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdatePhase {
    /// Nothing to show: not checked yet, or up to date.
    #[default]
    Idle,
    /// Asking the release host for releases.
    Checking {
        /// Whether the user asked for this check (so its outcome is shown
        /// even when there is no update).
        manual: bool,
        /// The update known before this check, restored if it fails.
        previous: Option<UpdateCandidate>,
    },
    /// A newer release can be downloaded.
    Available(UpdateCandidate),
    /// The release is downloading.
    Downloading {
        /// The release being downloaded.
        candidate: UpdateCandidate,
        /// Progress from 0 to 100.
        percent: u8,
    },
    /// The release is downloaded and verified.
    Ready(PendingUpdate),
    /// The release is being installed.
    Installing(PendingUpdate),
}

impl UpdatePhase {
    /// Starts a check. Returns `false` (and changes nothing) while a check,
    /// download, or install is under way or an update is ready.
    pub fn start_check(&mut self, manual: bool) -> bool {
        let previous = match self {
            Self::Idle => None,
            Self::Available(candidate) => Some(candidate.clone()),
            Self::Checking { .. }
            | Self::Downloading { .. }
            | Self::Ready(_)
            | Self::Installing(_) => return false,
        };
        *self = Self::Checking { manual, previous };
        true
    }

    /// Whether a check the user asked for is running.
    #[must_use]
    pub fn is_manual_check(&self) -> bool {
        matches!(self, Self::Checking { manual: true, .. })
    }

    /// Records a finished check: the update found, or `None` when up to
    /// date. Ignored unless a check is running.
    pub fn finish_check(&mut self, update: Option<UpdateCandidate>) {
        if matches!(self, Self::Checking { .. }) {
            *self = update.map_or(Self::Idle, Self::Available);
        }
    }

    /// Records a failed check, keeping any update found earlier.
    pub fn fail_check(&mut self) {
        if let Self::Checking { previous, .. } = self {
            *self = previous.take().map_or(Self::Idle, Self::Available);
        }
    }

    /// Starts downloading the available update and returns it, or `None`
    /// when no update is available.
    pub fn start_download(&mut self) -> Option<UpdateCandidate> {
        let Self::Available(candidate) = self else {
            return None;
        };
        let candidate = candidate.clone();
        *self = Self::Downloading {
            candidate: candidate.clone(),
            percent: 0,
        };
        Some(candidate)
    }

    /// Records download progress. Returns whether the shown percentage
    /// changed.
    pub fn set_progress(&mut self, new_percent: u8) -> bool {
        match self {
            Self::Downloading { percent, .. } if *percent != new_percent.min(100) => {
                *percent = new_percent.min(100);
                true
            }
            _ => false,
        }
    }

    /// Records a finished download.
    pub fn finish_download(&mut self, pending: PendingUpdate) {
        if matches!(self, Self::Downloading { .. }) {
            *self = Self::Ready(pending);
        }
    }

    /// Records a failed download; the update can be downloaded again.
    pub fn fail_download(&mut self) {
        if let Self::Downloading { candidate, .. } = self {
            *self = Self::Available(candidate.clone());
        }
    }

    /// Shows an update downloaded in an earlier session. Ignored while
    /// downloading or installing.
    pub fn restore(&mut self, pending: PendingUpdate) {
        if !matches!(self, Self::Downloading { .. } | Self::Installing(_)) {
            *self = Self::Ready(pending);
        }
    }

    /// Starts installing the downloaded update and returns it, or `None`
    /// when no update is ready.
    pub fn start_install(&mut self) -> Option<PendingUpdate> {
        let Self::Ready(pending) = self else {
            return None;
        };
        let pending = pending.clone();
        *self = Self::Installing(pending.clone());
        Some(pending)
    }

    /// Records a failed install; it can be retried.
    pub fn fail_install(&mut self) {
        if let Self::Installing(pending) = self {
            *self = Self::Ready(pending.clone());
        }
    }

    /// Forgets the downloaded update (for example when it turned out to be
    /// damaged), so it can be found and downloaded again.
    pub fn discard_install(&mut self) {
        if matches!(self, Self::Installing(_) | Self::Ready(_)) {
            *self = Self::Idle;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use cherry_git_domain::{AppVersion, ReleaseAsset};

    use super::*;

    fn candidate(tag: &str) -> UpdateCandidate {
        let asset = ReleaseAsset {
            name: "a".into(),
            download_url: "https://example.com/a".into(),
            size: 1,
        };
        UpdateCandidate {
            version: AppVersion::parse(tag).unwrap(),
            archive: asset.clone(),
            checksums: asset,
        }
    }

    fn pending() -> PendingUpdate {
        PendingUpdate {
            version: AppVersion::parse("1.1.0").unwrap(),
            archive_path: PathBuf::from("a"),
            sha256: [0; 32],
        }
    }

    #[test]
    fn a_check_finds_an_update_or_returns_to_idle() {
        let mut phase = UpdatePhase::default();
        assert!(phase.start_check(true));
        assert!(phase.is_manual_check());
        assert!(!phase.start_check(false), "one check at a time");
        phase.finish_check(Some(candidate("1.1.0")));
        assert_eq!(phase, UpdatePhase::Available(candidate("1.1.0")));

        assert!(phase.start_check(false));
        assert!(!phase.is_manual_check());
        phase.finish_check(None);
        assert_eq!(phase, UpdatePhase::Idle);
    }

    #[test]
    fn a_failed_check_keeps_the_known_update() {
        let mut phase = UpdatePhase::Available(candidate("1.1.0"));
        assert!(phase.start_check(false));
        phase.fail_check();
        assert_eq!(phase, UpdatePhase::Available(candidate("1.1.0")));

        let mut idle = UpdatePhase::Idle;
        idle.start_check(true);
        idle.fail_check();
        assert_eq!(idle, UpdatePhase::Idle);
    }

    #[test]
    fn check_results_are_ignored_outside_a_check() {
        let mut phase = UpdatePhase::Ready(pending());
        assert!(!phase.start_check(true));
        phase.finish_check(None);
        phase.fail_check();
        assert_eq!(phase, UpdatePhase::Ready(pending()));
    }

    #[test]
    fn a_download_reports_progress_then_becomes_ready() {
        let mut phase = UpdatePhase::Available(candidate("1.1.0"));
        assert_eq!(phase.start_download(), Some(candidate("1.1.0")));
        assert!(!phase.start_check(true));
        assert!(phase.set_progress(10));
        assert!(!phase.set_progress(10), "unchanged percentage");
        assert!(phase.set_progress(250));
        assert!(matches!(
            phase,
            UpdatePhase::Downloading { percent: 100, .. }
        ));
        phase.finish_download(pending());
        assert_eq!(phase, UpdatePhase::Ready(pending()));
        assert!(!phase.set_progress(5));
    }

    #[test]
    fn a_failed_download_can_be_retried() {
        let mut phase = UpdatePhase::Available(candidate("1.1.0"));
        phase.start_download();
        phase.fail_download();
        assert_eq!(phase, UpdatePhase::Available(candidate("1.1.0")));
    }

    #[test]
    fn nothing_downloads_without_an_update() {
        let mut phase = UpdatePhase::Idle;
        assert_eq!(phase.start_download(), None);
        phase.finish_download(pending());
        phase.fail_download();
        assert_eq!(phase, UpdatePhase::Idle);
    }

    #[test]
    fn an_install_can_fail_and_be_retried() {
        let mut phase = UpdatePhase::Ready(pending());
        assert_eq!(phase.start_install(), Some(pending()));
        assert_eq!(phase.start_install(), None, "already installing");
        phase.fail_install();
        assert_eq!(phase, UpdatePhase::Ready(pending()));
        phase.discard_install();
        assert_eq!(phase, UpdatePhase::Idle);
    }

    #[test]
    fn a_saved_download_is_restored_unless_busy() {
        let mut phase = UpdatePhase::Idle;
        phase.restore(pending());
        assert_eq!(phase, UpdatePhase::Ready(pending()));

        let mut downloading = UpdatePhase::Available(candidate("1.2.0"));
        downloading.start_download();
        downloading.restore(pending());
        assert!(matches!(downloading, UpdatePhase::Downloading { .. }));
    }
}
