//! Terminal presenter.
//!
//! The terminal is not functional yet: the session tab and prompt show the
//! open repository, but the scrollback is a placeholder.

use cherry_git_domain::{RepositorySnapshot, repository_display_name};

use super::mock_data::{MOCK_SHELL, MOCK_TERMINAL_LINES};
use super::toolbar::branch_label;
use crate::view_models::{TerminalLine, TerminalViewModel};

/// Builds the terminal session for the open repository (empty names when
/// none is open) with placeholder scrollback.
#[must_use]
pub fn present_terminal(snapshot: Option<&RepositorySnapshot>) -> TerminalViewModel {
    TerminalViewModel {
        shell: MOCK_SHELL.to_owned(),
        repo_name: snapshot
            .map(|snapshot| repository_display_name(&snapshot.root))
            .unwrap_or_default(),
        branch: snapshot
            .map(|snapshot| branch_label(&snapshot.head))
            .unwrap_or_default(),
        lines: MOCK_TERMINAL_LINES
            .iter()
            .map(|&(kind, text)| TerminalLine {
                kind,
                text: text.to_owned(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenters::fixtures::fixture_snapshot;
    use crate::view_models::TerminalLineKind;

    #[test]
    fn terminal_without_repository_has_empty_names() {
        let terminal = present_terminal(None);
        assert_eq!(terminal.repo_name, "");
        assert_eq!(terminal.branch, "");
    }

    #[test]
    fn terminal_shows_repository_and_placeholder_session() {
        let terminal = present_terminal(Some(&fixture_snapshot()));
        assert_eq!(terminal.shell, "zsh");
        assert_eq!(terminal.repo_name, "orbit-api");
        assert_eq!(terminal.branch, "main");
        assert_eq!(terminal.lines.len(), 4);
        assert_eq!(terminal.lines[0].kind, TerminalLineKind::Command);
        assert_eq!(terminal.lines[0].text, "git fetch --all --prune");
        assert_eq!(terminal.lines[2].kind, TerminalLineKind::Success);
    }
}
