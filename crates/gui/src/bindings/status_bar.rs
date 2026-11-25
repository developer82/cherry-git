//! Status bar view model ⇄ Slint properties.

use slint::SharedString;

use super::storage::size_unit_to_slint;
use crate::ui::{MainWindow, SizeMetricData, SizeMetricState, SizeUnit as SlintSizeUnit};
use crate::view_models::{RepositorySizeViewModel, SizeMetric, StatusBarViewModel};

/// Slint property values derived from a [`StatusBarViewModel`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StatusBarProperties {
    pub repository_open: bool,
    pub branch_name: SharedString,
    pub ahead: i32,
    pub behind: i32,
    pub changed_files: i32,
    pub staged_files: i32,
    pub agent_ready: bool,
}

/// Converts a count to Slint's `int`, saturating at `i32::MAX`.
fn slint_count(count: u32) -> i32 {
    i32::try_from(count).unwrap_or(i32::MAX)
}

impl From<&StatusBarViewModel> for StatusBarProperties {
    fn from(view_model: &StatusBarViewModel) -> Self {
        Self {
            repository_open: view_model.repository_open,
            branch_name: view_model.branch_name.as_str().into(),
            ahead: slint_count(view_model.ahead),
            behind: slint_count(view_model.behind),
            changed_files: slint_count(view_model.changed_files),
            staged_files: slint_count(view_model.staged_files),
            agent_ready: view_model.agent_ready,
        }
    }
}

/// Applies a view model to the window. Must be called on the Slint event loop thread.
pub(crate) fn apply_status_bar(window: &MainWindow, view_model: &StatusBarViewModel) {
    let properties = StatusBarProperties::from(view_model);
    // Shared with the toolbar, which sets the same value.
    window.set_repository_open(properties.repository_open);
    window.set_status_branch_name(properties.branch_name);
    window.set_status_ahead(properties.ahead);
    window.set_status_behind(properties.behind);
    window.set_status_changed_files(properties.changed_files);
    window.set_status_staged_files(properties.staged_files);
    window.set_agent_ready(properties.agent_ready);
}

/// The Slint value of one status bar size.
fn size_metric_data(metric: &SizeMetric) -> SizeMetricData {
    let state = match metric {
        SizeMetric::Hidden => SizeMetricState::Hidden,
        SizeMetric::Calculating => SizeMetricState::Calculating,
        SizeMetric::Known(_) => SizeMetricState::Known,
        SizeMetric::Unavailable => SizeMetricState::Unavailable,
    };
    let (size, unit) = match metric {
        SizeMetric::Known(size) => (size.value.as_str().into(), size_unit_to_slint(size.unit)),
        _ => (SharedString::new(), SlintSizeUnit::Bytes),
    };
    SizeMetricData { state, size, unit }
}

/// Shows the repository and directory sizes. Must be called on the Slint
/// event loop thread.
pub(crate) fn apply_repository_size(window: &MainWindow, view_model: &RepositorySizeViewModel) {
    window.set_status_repository_size(size_metric_data(&view_model.repository));
    window.set_status_directory_size(size_metric_data(&view_model.directory));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view_model() -> StatusBarViewModel {
        StatusBarViewModel {
            repository_open: true,
            branch_name: "feature/login".to_owned(),
            ahead: 3,
            behind: 1,
            changed_files: 5,
            staged_files: 2,
            agent_ready: false,
        }
    }

    #[test]
    fn view_model_maps_to_properties() {
        let properties = StatusBarProperties::from(&view_model());
        assert!(properties.repository_open);
        assert_eq!(properties.branch_name, "feature/login");
        assert_eq!(properties.ahead, 3);
        assert_eq!(properties.behind, 1);
        assert_eq!(properties.changed_files, 5);
        assert_eq!(properties.staged_files, 2);
        assert!(!properties.agent_ready);
    }

    #[test]
    fn size_metrics_map_to_slint() {
        use crate::view_models::{DisplaySize, SizeUnit};

        let known = size_metric_data(&SizeMetric::Known(DisplaySize {
            value: "4.2".into(),
            unit: SizeUnit::Terabytes,
        }));
        assert_eq!(known.state, SizeMetricState::Known);
        assert_eq!(known.size, "4.2");
        assert_eq!(known.unit, SlintSizeUnit::Terabytes);
        for (metric, state) in [
            (SizeMetric::Hidden, SizeMetricState::Hidden),
            (SizeMetric::Calculating, SizeMetricState::Calculating),
            (SizeMetric::Unavailable, SizeMetricState::Unavailable),
        ] {
            let data = size_metric_data(&metric);
            assert_eq!(data.state, state);
            assert_eq!(data.size, "");
        }
    }

    #[test]
    fn counts_beyond_slint_int_range_saturate() {
        let mut view_model = view_model();
        view_model.ahead = u32::MAX;
        view_model.changed_files = i32::MAX as u32 + 1;
        let properties = StatusBarProperties::from(&view_model);
        assert_eq!(properties.ahead, i32::MAX);
        assert_eq!(properties.changed_files, i32::MAX);
    }
}
