//! Status bar presenter.

use cherry_git_domain::RepositorySnapshot;

use super::toolbar::branch_label;
use crate::view_models::StatusBarViewModel;

/// Builds the status bar for the open repository, or an empty one when no
/// repository is open. The agent is a placeholder and always ready.
#[must_use]
pub fn present_status_bar(snapshot: Option<&RepositorySnapshot>) -> StatusBarViewModel {
    let Some(snapshot) = snapshot else {
        return StatusBarViewModel {
            agent_ready: true,
            ..StatusBarViewModel::default()
        };
    };
    let upstream = snapshot.upstream.unwrap_or_default();
    StatusBarViewModel {
        repository_open: true,
        branch_name: branch_label(&snapshot.head),
        ahead: upstream.ahead,
        behind: upstream.behind,
        changed_files: snapshot.working_tree.changed,
        staged_files: snapshot.working_tree.staged,
        agent_ready: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenters::fixtures::{
        FIXTURE_BRANCH, FIXTURE_CHANGED_FILES, FIXTURE_STAGED_FILES, fixture_snapshot,
    };

    #[test]
    fn status_bar_shows_repository_state() {
        let view_model = present_status_bar(Some(&fixture_snapshot()));
        assert!(view_model.repository_open);
        assert_eq!(view_model.branch_name, FIXTURE_BRANCH);
        assert_eq!(view_model.ahead, 1);
        assert_eq!(view_model.behind, 0);
        assert_eq!(view_model.changed_files, FIXTURE_CHANGED_FILES);
        assert_eq!(view_model.staged_files, FIXTURE_STAGED_FILES);
        assert!(view_model.agent_ready);
    }

    #[test]
    fn without_upstream_counts_are_zero() {
        let mut snapshot = fixture_snapshot();
        snapshot.upstream = None;
        let view_model = present_status_bar(Some(&snapshot));
        assert_eq!((view_model.ahead, view_model.behind), (0, 0));
    }

    #[test]
    fn without_repository_nothing_is_shown() {
        let view_model = present_status_bar(None);
        assert!(!view_model.repository_open);
        assert_eq!(view_model.branch_name, "");
        assert!(view_model.agent_ready);
    }
}
