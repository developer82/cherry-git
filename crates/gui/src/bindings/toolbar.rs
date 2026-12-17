//! Toolbar view model ⇄ Slint properties.

use slint::SharedString;

use crate::presenters::{count_badge, enabled_actions};
use crate::ui::{MainWindow, ToolbarAction as SlintToolbarAction, ToolbarActionsData};
use crate::view_models::{ToolbarAction, ToolbarActionStates, ToolbarViewModel};

/// Slint property values derived from a [`ToolbarViewModel`].
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ToolbarProperties {
    pub repository_open: bool,
    pub branch_name: SharedString,
    pub push_badge: SharedString,
    pub pull_badge: SharedString,
    pub terminal_open: bool,
    pub agent_open: bool,
    pub switching_branch: bool,
    pub actions: ToolbarActionsData,
    pub action_running: bool,
    pub running_action: SlintToolbarAction,
}

/// Slint flags for `states`.
fn actions_data(states: ToolbarActionStates) -> ToolbarActionsData {
    ToolbarActionsData {
        fetch: states.fetch,
        pull: states.pull,
        push: states.push,
        create_branch: states.create_branch,
        merge: states.merge,
        rebase: states.rebase,
        stash: states.stash,
        pop: states.pop,
    }
}

/// Converts a view-model action into the Slint type.
pub(crate) fn toolbar_action_to_slint(action: ToolbarAction) -> SlintToolbarAction {
    match action {
        ToolbarAction::SwitchBranch => SlintToolbarAction::SwitchBranch,
        ToolbarAction::Fetch => SlintToolbarAction::Fetch,
        ToolbarAction::Pull => SlintToolbarAction::Pull,
        ToolbarAction::Push => SlintToolbarAction::Push,
        ToolbarAction::PushTo => SlintToolbarAction::PushTo,
        ToolbarAction::CreateBranch => SlintToolbarAction::CreateBranch,
        ToolbarAction::Merge => SlintToolbarAction::Merge,
        ToolbarAction::Rebase => SlintToolbarAction::Rebase,
        ToolbarAction::Stash => SlintToolbarAction::Stash,
        ToolbarAction::Pop => SlintToolbarAction::Pop,
        ToolbarAction::AddRemote => SlintToolbarAction::AddRemote,
        ToolbarAction::CommitAction => SlintToolbarAction::CommitAction,
    }
}

impl From<&ToolbarViewModel> for ToolbarProperties {
    fn from(view_model: &ToolbarViewModel) -> Self {
        Self {
            repository_open: view_model.repository_open,
            branch_name: view_model.branch_name.as_str().into(),
            push_badge: count_badge(view_model.unpushed_commits)
                .unwrap_or_default()
                .into(),
            pull_badge: count_badge(view_model.unpulled_commits)
                .unwrap_or_default()
                .into(),
            terminal_open: view_model.terminal_open,
            agent_open: view_model.agent_open,
            switching_branch: view_model.switching_branch,
            actions: actions_data(enabled_actions(view_model)),
            action_running: view_model.running.is_some(),
            running_action: view_model
                .running
                .map_or(SlintToolbarAction::Fetch, toolbar_action_to_slint),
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
        SlintToolbarAction::PushTo => ToolbarAction::PushTo,
        SlintToolbarAction::CreateBranch => ToolbarAction::CreateBranch,
        SlintToolbarAction::Merge => ToolbarAction::Merge,
        SlintToolbarAction::Rebase => ToolbarAction::Rebase,
        SlintToolbarAction::Stash => ToolbarAction::Stash,
        SlintToolbarAction::Pop => ToolbarAction::Pop,
        SlintToolbarAction::AddRemote => ToolbarAction::AddRemote,
        SlintToolbarAction::CommitAction => ToolbarAction::CommitAction,
    }
}

/// Applies a view model to the window. Must be called on the Slint event loop thread.
pub(crate) fn apply_toolbar(window: &MainWindow, view_model: &ToolbarViewModel) {
    let properties = ToolbarProperties::from(view_model);
    window.set_repository_open(properties.repository_open);
    window.set_branch_name(properties.branch_name);
    window.set_push_badge(properties.push_badge);
    window.set_pull_badge(properties.pull_badge);
    window.set_terminal_open(properties.terminal_open);
    window.set_agent_open(properties.agent_open);
    window.set_switching_branch(properties.switching_branch);
    window.set_toolbar_actions(properties.actions);
    window.set_action_running(properties.action_running);
    window.set_running_action(properties.running_action);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view_model(unpushed_commits: u32, unpulled_commits: u32) -> ToolbarViewModel {
        ToolbarViewModel {
            repository_open: true,
            branch_name: "feature/login".to_owned(),
            unpushed_commits,
            unpulled_commits,
            terminal_open: true,
            agent_open: false,
            switching_branch: true,
            actions: ToolbarActionStates {
                push: true,
                ..ToolbarActionStates::default()
            },
            running: None,
        }
    }

    #[test]
    fn view_model_maps_to_properties() {
        let properties = ToolbarProperties::from(&view_model(3, 7));
        assert!(properties.repository_open);
        assert_eq!(properties.branch_name, "feature/login");
        assert_eq!(properties.push_badge, "3");
        assert_eq!(properties.pull_badge, "7");
        assert!(properties.terminal_open);
        assert!(!properties.agent_open);
        assert!(properties.switching_branch);
        // A branch switch disables every action.
        assert!(!properties.actions.push);
        assert!(!properties.action_running);
    }

    #[test]
    fn running_action_is_marked_and_actions_follow_states() {
        let mut model = view_model(0, 0);
        model.switching_branch = false;
        let properties = ToolbarProperties::from(&model);
        assert!(properties.actions.push && !properties.actions.fetch);
        model.running = Some(ToolbarAction::Push);
        let properties = ToolbarProperties::from(&model);
        assert!(properties.action_running);
        assert_eq!(properties.running_action, SlintToolbarAction::Push);
        assert!(!properties.actions.push);
    }

    #[test]
    fn nothing_to_push_or_pull_maps_to_empty_badges() {
        let properties = ToolbarProperties::from(&view_model(0, 0));
        assert_eq!(properties.push_badge, "");
        assert_eq!(properties.pull_badge, "");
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
            (SlintToolbarAction::PushTo, ToolbarAction::PushTo),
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
            assert_eq!(toolbar_action_to_slint(action), slint_action);
        }
    }
}
