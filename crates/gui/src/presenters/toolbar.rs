//! Toolbar presenter.
//!
//! Repositories cannot be opened yet, so the branch and unpushed-commit count
//! are mocked and repository actions are only logged.

use crate::view_models::{ToolbarAction, ToolbarViewModel};

/// Placeholder branch shown until real repositories can be opened.
pub const MOCK_BRANCH_NAME: &str = "main";
/// Placeholder unpushed-commit count shown on the Push button.
pub const MOCK_UNPUSHED_COMMITS: u32 = 1;

/// Builds the initial toolbar with mocked repository data. The Terminal and
/// Agent toggles start on, as in the design.
#[must_use]
pub fn mock_toolbar() -> ToolbarViewModel {
    ToolbarViewModel {
        branch_name: MOCK_BRANCH_NAME.to_owned(),
        unpushed_commits: MOCK_UNPUSHED_COMMITS,
        terminal_open: true,
        agent_open: true,
    }
}

/// Shows or hides the Terminal panel.
pub fn toggle_terminal(view_model: &mut ToolbarViewModel) {
    view_model.terminal_open = !view_model.terminal_open;
}

/// Shows or hides the Agent panel.
pub fn toggle_agent(view_model: &mut ToolbarViewModel) {
    view_model.agent_open = !view_model.agent_open;
}

/// Badge text for the Push button: the unpushed-commit count, or `None`
/// when there is nothing to push.
#[must_use]
pub fn push_badge(unpushed_commits: u32) -> Option<String> {
    (unpushed_commits > 0).then(|| unpushed_commits.to_string())
}

/// Handles a toolbar action. Repository operations do not exist yet, so the
/// request is only logged.
pub fn handle_mock_action(action: ToolbarAction) {
    tracing::info!(?action, "toolbar action not implemented yet");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_toolbar_uses_mock_branch_and_opens_panels() {
        let view_model = mock_toolbar();
        assert_eq!(view_model.branch_name, MOCK_BRANCH_NAME);
        assert_eq!(view_model.unpushed_commits, MOCK_UNPUSHED_COMMITS);
        assert!(view_model.terminal_open);
        assert!(view_model.agent_open);
    }

    #[test]
    fn toggle_terminal_flips_only_terminal() {
        let mut view_model = mock_toolbar();
        toggle_terminal(&mut view_model);
        assert!(!view_model.terminal_open);
        assert!(view_model.agent_open);
        toggle_terminal(&mut view_model);
        assert!(view_model.terminal_open);
    }

    #[test]
    fn toggle_agent_flips_only_agent() {
        let mut view_model = mock_toolbar();
        toggle_agent(&mut view_model);
        assert!(!view_model.agent_open);
        assert!(view_model.terminal_open);
        toggle_agent(&mut view_model);
        assert!(view_model.agent_open);
    }

    #[test]
    fn push_badge_is_hidden_when_nothing_to_push() {
        assert_eq!(push_badge(0), None);
        assert_eq!(push_badge(1).as_deref(), Some("1"));
        assert_eq!(push_badge(42).as_deref(), Some("42"));
    }
}
