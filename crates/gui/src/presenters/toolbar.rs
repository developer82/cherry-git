//! Toolbar presenter.
//!
//! The branch, unpushed / unpulled commit counts, and available actions come from the
//! open repository; the operation controller marks the running action.

use cherry_git_domain::{Head, RepositorySnapshot};

use crate::presenters::operations::action_states;
use crate::view_models::{ToolbarActionStates, ToolbarViewModel};

/// Length of the abbreviated commit id shown for a detached `HEAD`.
const SHORT_ID_LENGTH: usize = 7;

/// Builds the toolbar before any repository is open. The Terminal and Agent
/// toggles start off; the panels open only when the user asks.
#[must_use]
pub fn initial_toolbar() -> ToolbarViewModel {
    ToolbarViewModel {
        repository_open: false,
        branch_name: String::new(),
        unpushed_commits: 0,
        unpulled_commits: 0,
        terminal_open: false,
        agent_open: false,
        switching_branch: false,
        actions: ToolbarActionStates::default(),
        running: None,
    }
}

/// Shows `snapshot` (or no repository) in the toolbar, keeping the panel
/// toggles.
pub fn show_repository(view_model: &mut ToolbarViewModel, snapshot: Option<&RepositorySnapshot>) {
    view_model.repository_open = snapshot.is_some();
    view_model.branch_name = snapshot
        .map(|snapshot| branch_label(&snapshot.head))
        .unwrap_or_default();
    view_model.unpushed_commits = snapshot.map_or(0, commits_to_push);
    view_model.unpulled_commits = snapshot.map_or(0, commits_to_pull);
    view_model.actions = action_states(snapshot);
}

/// Commits a push would send: those ahead of the upstream or, without an
/// upstream, the commits no remote has yet (what a first push publishes).
#[must_use]
pub(super) fn commits_to_push(snapshot: &RepositorySnapshot) -> u32 {
    snapshot
        .upstream
        .map(|upstream| upstream.ahead)
        .or(snapshot.unpublished_commits)
        .unwrap_or(0)
}

/// Commits a pull would bring: those the upstream has and the branch lacks
/// (as of the last fetch); none without an upstream.
#[must_use]
pub(super) fn commits_to_pull(snapshot: &RepositorySnapshot) -> u32 {
    snapshot.upstream.map_or(0, |upstream| upstream.behind)
}

/// The actions that can be clicked now: the available ones, unless an
/// action or a branch switch is running.
#[must_use]
pub fn enabled_actions(view_model: &ToolbarViewModel) -> ToolbarActionStates {
    if view_model.running.is_some() || view_model.switching_branch {
        ToolbarActionStates::default()
    } else {
        view_model.actions
    }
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

/// Badge text for the Push and Pull buttons: the commit count, or `None`
/// when there is nothing to push or pull.
#[must_use]
pub fn count_badge(commits: u32) -> Option<String> {
    (commits > 0).then(|| commits.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenters::fixtures::fixture_snapshot;
    use crate::view_models::ToolbarAction;
    use cherry_git_domain::AheadBehind;

    #[test]
    fn initial_toolbar_has_no_repository_and_closes_panels() {
        let view_model = initial_toolbar();
        assert!(!view_model.repository_open);
        assert_eq!(view_model.branch_name, "");
        assert_eq!(view_model.unpushed_commits, 0);
        assert_eq!(view_model.unpulled_commits, 0);
        assert!(!view_model.terminal_open);
        assert!(!view_model.agent_open);
    }

    #[test]
    fn repository_sets_branch_and_unpushed_commits_and_keeps_toggles() {
        let mut view_model = initial_toolbar();
        toggle_agent(&mut view_model);
        show_repository(&mut view_model, Some(&fixture_snapshot()));
        assert!(view_model.repository_open);
        assert_eq!(view_model.branch_name, "main");
        assert_eq!(view_model.unpushed_commits, 1);
        assert_eq!(view_model.unpulled_commits, 0);
        assert!(view_model.agent_open);
        show_repository(&mut view_model, None);
        assert_eq!(
            view_model,
            ToolbarViewModel {
                agent_open: true,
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
        assert!(view_model.terminal_open);
        assert!(!view_model.agent_open);
        toggle_terminal(&mut view_model);
        assert!(!view_model.terminal_open);
    }

    #[test]
    fn toggle_agent_flips_only_agent() {
        let mut view_model = initial_toolbar();
        toggle_agent(&mut view_model);
        assert!(view_model.agent_open);
        assert!(!view_model.terminal_open);
        toggle_agent(&mut view_model);
        assert!(!view_model.agent_open);
    }

    #[test]
    fn count_badge_is_hidden_when_there_are_no_commits() {
        assert_eq!(count_badge(0), None);
        assert_eq!(count_badge(1).as_deref(), Some("1"));
        assert_eq!(count_badge(42).as_deref(), Some("42"));
    }

    #[test]
    fn repository_behind_upstream_sets_unpulled_commits() {
        let mut snapshot = fixture_snapshot();
        snapshot.upstream = Some(AheadBehind {
            ahead: 2,
            behind: 5,
        });
        let mut view_model = initial_toolbar();
        show_repository(&mut view_model, Some(&snapshot));
        assert_eq!(view_model.unpushed_commits, 2);
        assert_eq!(view_model.unpulled_commits, 5);
    }

    #[test]
    fn repository_without_upstream_has_no_counts() {
        let mut snapshot = fixture_snapshot();
        snapshot.upstream = None;
        let mut view_model = initial_toolbar();
        show_repository(&mut view_model, Some(&snapshot));
        assert_eq!(view_model.unpushed_commits, 0);
        assert_eq!(view_model.unpulled_commits, 0);
    }

    #[test]
    fn branch_without_upstream_counts_unpublished_commits_to_push() {
        let mut snapshot = fixture_snapshot();
        snapshot.upstream = None;
        snapshot.unpublished_commits = Some(4);
        let mut view_model = initial_toolbar();
        show_repository(&mut view_model, Some(&snapshot));
        assert_eq!(view_model.unpushed_commits, 4);
        assert_eq!(view_model.unpulled_commits, 0);
    }

    #[test]
    fn upstream_count_wins_over_unpublished_commits() {
        let mut snapshot = fixture_snapshot();
        snapshot.unpublished_commits = Some(9);
        let mut view_model = initial_toolbar();
        show_repository(&mut view_model, Some(&snapshot));
        assert_eq!(view_model.unpushed_commits, 1);
    }

    #[test]
    fn running_work_disables_every_action() {
        let mut view_model = initial_toolbar();
        show_repository(&mut view_model, Some(&fixture_snapshot()));
        assert!(enabled_actions(&view_model).fetch);
        view_model.running = Some(ToolbarAction::Fetch);
        assert_eq!(enabled_actions(&view_model), ToolbarActionStates::default());
        view_model.running = None;
        view_model.switching_branch = true;
        assert_eq!(enabled_actions(&view_model), ToolbarActionStates::default());
    }
}
