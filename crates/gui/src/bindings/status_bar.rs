//! Status bar view model ⇄ Slint properties.

use slint::SharedString;

use crate::ui::MainWindow;
use crate::view_models::StatusBarViewModel;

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
    fn counts_beyond_slint_int_range_saturate() {
        let mut view_model = view_model();
        view_model.ahead = u32::MAX;
        view_model.changed_files = i32::MAX as u32 + 1;
        let properties = StatusBarProperties::from(&view_model);
        assert_eq!(properties.ahead, i32::MAX);
        assert_eq!(properties.changed_files, i32::MAX);
    }
}
