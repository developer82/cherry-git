//! Toolbar presenter.
//!
//! The branch and unpushed-commit count come from the open repository.
//! Repository actions (fetch, pull, …) are not implemented yet and are only
//! logged.

use cherry_git_domain::{Head, RepositorySnapshot};

use crate::view_models::{ToolbarAction, ToolbarViewModel};

/// Length of the abbreviated commit id shown for a detached `HEAD`.
const SHORT_ID_LENGTH: usize = 7;

/// Builds the toolbar before any repository is open. The Terminal and Agent
/// toggles start on, as in the design.
#[must_use]
pub fn initial_toolbar() -> ToolbarViewModel {
    ToolbarViewModel {
        repository_open: false,
        branch_name: String::new(),
        unpushed_commits: 0,
        terminal_open: true,
        agent_open: true,
        switching_branch: false,
    }
}

/// Shows `snapshot` (or no repository) in the toolbar, keeping the panel
/// toggles.
pub fn show_repository(view_model: &mut ToolbarViewModel, snapshot: Option<&RepositorySnapshot>) {
    view_model.repository_open = snapshot.is_some();
    view_model.branch_name = snapshot
        .map(|snapshot| branch_label(&snapshot.head))
        .unwrap_or_default();
    view_model.unpushed_commits = snapshot
        .and_then(|snapshot| snapshot.upstream)
        .map_or(0, |upstream| upstream.ahead);
}

/// What to show as the checked-out branch: its name, or the abbreviated
/// commit id when `HEAD` is detached.
#[must_use]
pub fn branch_label(head: &Head) -> String {
    match head {
        Head::Branch(name) | Head::Unborn(name) => name.clone(),
        Head::Detached(id) => id.chars().take(SHORT_ID_LENGTH).collect(),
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
pub fn handle_action(action: ToolbarAction) {
    tracing::info!(?action, "toolbar action not implemented yet");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenters::fixtures::fixture_snapshot;

    #[test]
    fn initial_toolbar_has_no_repository_and_opens_panels() {
        let view_model = initial_toolbar();
        assert!(!view_model.repository_open);
        assert_eq!(view_model.branch_name, "");
        assert_eq!(view_model.unpushed_commits, 0);
        assert!(view_model.terminal_open);
        assert!(view_model.agent_open);
    }

    #[test]
    fn repository_sets_branch_and_unpushed_commits_and_keeps_toggles() {
        let mut view_model = initial_toolbar();
        toggle_agent(&mut view_model);
        show_repository(&mut view_model, Some(&fixture_snapshot()));
        assert!(view_model.repository_open);
        assert_eq!(view_model.branch_name, "main");
        assert_eq!(view_model.unpushed_commits, 1);
        assert!(!view_model.agent_open);
        show_repository(&mut view_model, None);
        assert_eq!(
            view_model,
            ToolbarViewModel {
                agent_open: false,
                ..initial_toolbar()
            }
        );
    }

    #[test]
    fn detached_head_shows_short_commit_id() {
        assert_eq!(
            branch_label(&Head::Detached("0123456789".into())),
            "0123456"
        );
        assert_eq!(branch_label(&Head::Unborn("trunk".into())), "trunk");
    }

    #[test]
    fn toggle_terminal_flips_only_terminal() {
        let mut view_model = initial_toolbar();
        toggle_terminal(&mut view_model);
        assert!(!view_model.terminal_open);
        assert!(view_model.agent_open);
        toggle_terminal(&mut view_model);
        assert!(view_model.terminal_open);
    }

    #[test]
    fn toggle_agent_flips_only_agent() {
        let mut view_model = initial_toolbar();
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

    #[test]
    fn actions_are_only_logged() {
        handle_action(ToolbarAction::Push);
    }
}
