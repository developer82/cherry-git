//! Toolbar view model ⇄ Slint properties.

use slint::SharedString;

use crate::presenters::push_badge;
use crate::ui::{MainWindow, ToolbarAction as SlintToolbarAction};
use crate::view_models::{ToolbarAction, ToolbarViewModel};

/// Slint property values derived from a [`ToolbarViewModel`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ToolbarProperties {
    pub repository_open: bool,
    pub branch_name: SharedString,
    pub push_badge: SharedString,
    pub terminal_open: bool,
    pub agent_open: bool,
    pub switching_branch: bool,
}

impl From<&ToolbarViewModel> for ToolbarProperties {
    fn from(view_model: &ToolbarViewModel) -> Self {
        Self {
            repository_open: view_model.repository_open,
            branch_name: view_model.branch_name.as_str().into(),
            push_badge: push_badge(view_model.unpushed_commits)
                .unwrap_or_default()
                .into(),
            terminal_open: view_model.terminal_open,
            agent_open: view_model.agent_open,
            switching_branch: view_model.switching_branch,
        }
    }
}

/// Converts an action requested in the UI into the view-model type.
pub(crate) fn toolbar_action_from_slint(action: SlintToolbarAction) -> ToolbarAction {
    match action {
        SlintToolbarAction::SwitchBranch => ToolbarAction::SwitchBranch,
        SlintToolbarAction::Fetch => ToolbarAction::Fetch,
        SlintToolbarAction::Pull => ToolbarAction::Pull,
        SlintToolbarAction::Push => ToolbarAction::Push,
        SlintToolbarAction::CreateBranch => ToolbarAction::CreateBranch,
        SlintToolbarAction::Merge => ToolbarAction::Merge,
        SlintToolbarAction::Rebase => ToolbarAction::Rebase,
        SlintToolbarAction::Stash => ToolbarAction::Stash,
        SlintToolbarAction::Pop => ToolbarAction::Pop,
    }
}

/// Applies a view model to the window. Must be called on the Slint event loop thread.
pub(crate) fn apply_toolbar(window: &MainWindow, view_model: &ToolbarViewModel) {
    let properties = ToolbarProperties::from(view_model);
    window.set_repository_open(properties.repository_open);
    window.set_branch_name(properties.branch_name);
    window.set_push_badge(properties.push_badge);
    window.set_terminal_open(properties.terminal_open);
    window.set_agent_open(properties.agent_open);
    window.set_switching_branch(properties.switching_branch);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view_model(unpushed_commits: u32) -> ToolbarViewModel {
        ToolbarViewModel {
            repository_open: true,
            branch_name: "feature/login".to_owned(),
            unpushed_commits,
            terminal_open: true,
            agent_open: false,
            switching_branch: true,
        }
    }

    #[test]
    fn view_model_maps_to_properties() {
        let properties = ToolbarProperties::from(&view_model(3));
        assert!(properties.repository_open);
        assert_eq!(properties.branch_name, "feature/login");
        assert_eq!(properties.push_badge, "3");
        assert!(properties.terminal_open);
        assert!(!properties.agent_open);
        assert!(properties.switching_branch);
    }

    #[test]
    fn nothing_to_push_maps_to_empty_badge() {
        assert_eq!(ToolbarProperties::from(&view_model(0)).push_badge, "");
    }

    #[test]
    fn every_slint_action_maps_to_its_view_model_action() {
        let pairs = [
            (
                SlintToolbarAction::SwitchBranch,
                ToolbarAction::SwitchBranch,
            ),
            (SlintToolbarAction::Fetch, ToolbarAction::Fetch),
            (SlintToolbarAction::Pull, ToolbarAction::Pull),
            (SlintToolbarAction::Push, ToolbarAction::Push),
            (
                SlintToolbarAction::CreateBranch,
                ToolbarAction::CreateBranch,
            ),
            (SlintToolbarAction::Merge, ToolbarAction::Merge),
            (SlintToolbarAction::Rebase, ToolbarAction::Rebase),
            (SlintToolbarAction::Stash, ToolbarAction::Stash),
            (SlintToolbarAction::Pop, ToolbarAction::Pop),
        ];
        for (slint_action, action) in pairs {
            assert_eq!(toolbar_action_from_slint(slint_action), action);
        }
    }
}
