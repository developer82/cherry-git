//! Update status view model ⇄ Slint properties.

use crate::ui::{MainWindow, UpdateIndicator as SlintUpdateIndicator};
use crate::view_models::{UpdateIndicator, UpdateStatusViewModel};

fn indicator_to_slint(indicator: UpdateIndicator) -> SlintUpdateIndicator {
    match indicator {
        UpdateIndicator::Hidden => SlintUpdateIndicator::Hidden,
        UpdateIndicator::Checking => SlintUpdateIndicator::Checking,
        UpdateIndicator::Available => SlintUpdateIndicator::Available,
        UpdateIndicator::Downloading => SlintUpdateIndicator::Downloading,
        UpdateIndicator::Ready => SlintUpdateIndicator::Ready,
        UpdateIndicator::Installing => SlintUpdateIndicator::Installing,
    }
}

/// Shows `status` in the title bar. Must be called on the Slint event loop
/// thread.
pub(crate) fn apply_update_status(window: &MainWindow, status: &UpdateStatusViewModel) {
    window.set_update_indicator(indicator_to_slint(status.indicator));
    window.set_update_percent(i32::from(status.percent));
    window.set_update_version(status.version.as_str().into());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_indicator_maps() {
        let pairs = [
            (UpdateIndicator::Hidden, SlintUpdateIndicator::Hidden),
            (UpdateIndicator::Checking, SlintUpdateIndicator::Checking),
            (UpdateIndicator::Available, SlintUpdateIndicator::Available),
            (
                UpdateIndicator::Downloading,
                SlintUpdateIndicator::Downloading,
            ),
            (UpdateIndicator::Ready, SlintUpdateIndicator::Ready),
            (
                UpdateIndicator::Installing,
                SlintUpdateIndicator::Installing,
            ),
        ];
        for (indicator, expected) in pairs {
            assert_eq!(indicator_to_slint(indicator), expected);
        }
    }
}
