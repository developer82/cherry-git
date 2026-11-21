//! Terminal presenter.
//!
//! The terminal is not functional yet; [`mock_terminal`] shows placeholder
//! scrollback.

use super::mock_data::{MOCK_SHELL, MOCK_TERMINAL_LINES};
use super::title_bar::MOCK_REPO_NAME;
use super::toolbar::MOCK_BRANCH_NAME;
use crate::view_models::{TerminalLine, TerminalViewModel};

/// Builds the placeholder terminal session.
#[must_use]
pub fn mock_terminal() -> TerminalViewModel {
    TerminalViewModel {
        shell: MOCK_SHELL.to_owned(),
        repo_name: MOCK_REPO_NAME.to_owned(),
        branch: MOCK_BRANCH_NAME.to_owned(),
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
    use crate::view_models::TerminalLineKind;

    #[test]
    fn mock_terminal_shows_fetch_session() {
        let terminal = mock_terminal();
        assert_eq!(terminal.shell, "zsh");
        assert_eq!(terminal.repo_name, MOCK_REPO_NAME);
        assert_eq!(terminal.branch, MOCK_BRANCH_NAME);
        assert_eq!(terminal.lines.len(), 4);
        assert_eq!(terminal.lines[0].kind, TerminalLineKind::Command);
        assert_eq!(terminal.lines[0].text, "git fetch --all --prune");
        assert_eq!(terminal.lines[2].kind, TerminalLineKind::Success);
    }
}
