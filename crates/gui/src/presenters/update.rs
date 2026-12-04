//! Update presenter: the title bar status and the toasts of the update
//! workflow.

use cherry_git_application::{UpdateError, UpdatePhase};

use crate::view_models::{
    ToastIcon, ToastMessage, ToastViewModel, UpdateIndicator, UpdateStatusViewModel,
};

/// The title bar status for `phase`. An automatic check shows nothing:
/// only a check the user asked for shows its spinner.
#[must_use]
pub fn present_update_status(phase: &UpdatePhase) -> UpdateStatusViewModel {
    let status = |indicator, percent, version: String| UpdateStatusViewModel {
        indicator,
        percent,
        version,
    };
    match phase {
        UpdatePhase::Idle => UpdateStatusViewModel::default(),
        UpdatePhase::Checking { manual: true, .. } => {
            status(UpdateIndicator::Checking, 0, String::new())
        }
        UpdatePhase::Checking {
            manual: false,
            previous,
        } => match previous {
            Some(candidate) => status(UpdateIndicator::Available, 0, candidate.version.to_string()),
            None => UpdateStatusViewModel::default(),
        },
        UpdatePhase::Available(candidate) => {
            status(UpdateIndicator::Available, 0, candidate.version.to_string())
        }
        UpdatePhase::Downloading { candidate, percent } => status(
            UpdateIndicator::Downloading,
            *percent,
            candidate.version.to_string(),
        ),
        UpdatePhase::Ready(pending) => {
            status(UpdateIndicator::Ready, 100, pending.version.to_string())
        }
        UpdatePhase::Installing(pending) => status(
            UpdateIndicator::Installing,
            100,
            pending.version.to_string(),
        ),
    }
}

/// The toast after a check the user asked for found nothing newer than
/// `current_version`.
#[must_use]
pub fn up_to_date_toast(current_version: &str) -> ToastViewModel {
    ToastViewModel::new(
        ToastMessage::AppUpToDate,
        current_version,
        ToastIcon::Success,
    )
    .dismissable()
}

/// The toast after a check the user asked for failed.
#[must_use]
pub fn check_failed_toast(error: &UpdateError) -> ToastViewModel {
    match error {
        UpdateError::Unsupported => {
            ToastViewModel::new(ToastMessage::UpdateUnsupported, "", ToastIcon::Info).dismissable()
        }
        _ => {
            ToastViewModel::new(ToastMessage::UpdateCheckFailed, "", ToastIcon::Error).dismissable()
        }
    }
}

/// The toast after a download failed (nothing for a cancelled one).
#[must_use]
pub fn download_failed_toast(error: &UpdateError) -> Option<ToastViewModel> {
    (*error != UpdateError::Cancelled).then(|| {
        ToastViewModel::new(ToastMessage::UpdateDownloadFailed, "", ToastIcon::Error).dismissable()
    })
}

/// The toast after an install failed; names the folder that cannot be
/// written when that is the reason.
#[must_use]
pub fn install_failed_toast(error: &UpdateError) -> ToastViewModel {
    let folder = match error {
        UpdateError::PermissionDenied(folder) => folder.clone(),
        _ => String::new(),
    };
    ToastViewModel::new(ToastMessage::UpdateInstallFailed, folder, ToastIcon::Error)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use cherry_git_domain::{AppVersion, PendingUpdate, ReleaseAsset, UpdateCandidate};

    use super::*;

    fn candidate() -> UpdateCandidate {
        let asset = ReleaseAsset {
            name: "a".into(),
            download_url: "https://example.com/a".into(),
            size: 1,
        };
        UpdateCandidate {
            version: AppVersion::parse("1.2.0").unwrap(),
            archive: asset.clone(),
            checksums: asset,
        }
    }

    fn pending() -> PendingUpdate {
        PendingUpdate {
            version: AppVersion::parse("1.2.0").unwrap(),
            archive_path: PathBuf::from("a"),
            sha256: [0; 32],
        }
    }

    fn indicator(phase: &UpdatePhase) -> (UpdateIndicator, u8, String) {
        let status = present_update_status(phase);
        (status.indicator, status.percent, status.version)
    }

    #[test]
    fn each_phase_has_its_indicator() {
        assert_eq!(
            indicator(&UpdatePhase::Idle),
            (UpdateIndicator::Hidden, 0, String::new())
        );
        let manual = UpdatePhase::Checking {
            manual: true,
            previous: Some(candidate()),
        };
        assert_eq!(
            indicator(&manual),
            (UpdateIndicator::Checking, 0, String::new())
        );
        assert_eq!(
            indicator(&UpdatePhase::Available(candidate())),
            (UpdateIndicator::Available, 0, "1.2.0".into())
        );
        let downloading = UpdatePhase::Downloading {
            candidate: candidate(),
            percent: 42,
        };
        assert_eq!(
            indicator(&downloading),
            (UpdateIndicator::Downloading, 42, "1.2.0".into())
        );
        assert_eq!(
            indicator(&UpdatePhase::Ready(pending())),
            (UpdateIndicator::Ready, 100, "1.2.0".into())
        );
        assert_eq!(
            indicator(&UpdatePhase::Installing(pending())),
            (UpdateIndicator::Installing, 100, "1.2.0".into())
        );
    }

    #[test]
    fn automatic_checks_are_quiet() {
        let first = UpdatePhase::Checking {
            manual: false,
            previous: None,
        };
        assert_eq!(indicator(&first).0, UpdateIndicator::Hidden);
        let again = UpdatePhase::Checking {
            manual: false,
            previous: Some(candidate()),
        };
        assert_eq!(
            indicator(&again),
            (UpdateIndicator::Available, 0, "1.2.0".into()),
            "the known update stays offered"
        );
    }

    #[test]
    fn toasts_name_the_problem() {
        let up_to_date = up_to_date_toast("1.0.0");
        assert_eq!(up_to_date.message, ToastMessage::AppUpToDate);
        assert_eq!(up_to_date.arg, "1.0.0");
        assert!(up_to_date.auto_dismiss);

        assert_eq!(
            check_failed_toast(&UpdateError::Unsupported).message,
            ToastMessage::UpdateUnsupported
        );
        assert_eq!(
            check_failed_toast(&UpdateError::RateLimited).message,
            ToastMessage::UpdateCheckFailed
        );

        assert_eq!(download_failed_toast(&UpdateError::Cancelled), None);
        assert_eq!(
            download_failed_toast(&UpdateError::ChecksumMismatch).map(|t| t.message),
            Some(ToastMessage::UpdateDownloadFailed)
        );

        let denied = install_failed_toast(&UpdateError::PermissionDenied("/Applications".into()));
        assert_eq!(denied.message, ToastMessage::UpdateInstallFailed);
        assert_eq!(denied.arg, "/Applications");
        assert!(!denied.auto_dismiss, "stays until read");
        assert_eq!(install_failed_toast(&UpdateError::Io("x".into())).arg, "");
    }
}
