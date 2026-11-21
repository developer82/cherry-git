//! Status bar presenter.
//!
//! Repositories cannot be opened yet, so the repository state is mocked. The
//! branch and ahead count match the mocked toolbar.

use crate::presenters::toolbar::{MOCK_BRANCH_NAME, MOCK_UNPUSHED_COMMITS};
use crate::view_models::StatusBarViewModel;

/// Placeholder number of files with uncommitted changes.
pub const MOCK_CHANGED_FILES: u32 = 3;
/// Placeholder number of staged files.
pub const MOCK_STAGED_FILES: u32 = 2;

/// Builds the initial status bar with mocked repository data.
#[must_use]
pub fn mock_status_bar() -> StatusBarViewModel {
    StatusBarViewModel {
        branch_name: MOCK_BRANCH_NAME.to_owned(),
        ahead: MOCK_UNPUSHED_COMMITS,
        behind: 0,
        changed_files: MOCK_CHANGED_FILES,
        staged_files: MOCK_STAGED_FILES,
        agent_ready: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenters::mock_toolbar;

    #[test]
    fn mock_status_bar_uses_mock_repository_state() {
        let view_model = mock_status_bar();
        assert_eq!(view_model.ahead, MOCK_UNPUSHED_COMMITS);
        assert_eq!(view_model.behind, 0);
        assert_eq!(view_model.changed_files, MOCK_CHANGED_FILES);
        assert_eq!(view_model.staged_files, MOCK_STAGED_FILES);
        assert!(view_model.agent_ready);
    }

    #[test]
    fn mock_status_bar_agrees_with_mock_toolbar() {
        let status_bar = mock_status_bar();
        let toolbar = mock_toolbar();
        assert_eq!(status_bar.branch_name, toolbar.branch_name);
        assert_eq!(status_bar.ahead, toolbar.unpushed_commits);
    }

    #[test]
    fn mock_staged_files_do_not_exceed_changed_files() {
        let view_model = mock_status_bar();
        assert!(view_model.staged_files <= view_model.changed_files);
    }
}
