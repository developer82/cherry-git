//! Placeholder content for panels that are not functional yet (terminal
//! scrollback and the agent conversation). Mirrors the design reference
//! (`docs/Git Client Design Mock.html`).

use crate::view_models::TerminalLineKind;

/// Terminal scrollback: kind and text.
pub const MOCK_TERMINAL_LINES: [(TerminalLineKind, &str); 4] = [
    (TerminalLineKind::Command, "git fetch --all --prune"),
    (TerminalLineKind::Output, "From github.com:orbit/orbit-api"),
    (
        TerminalLineKind::Success,
        "   9f2b6d3..5d02e7a  main -> origin/main",
    ),
    (
        TerminalLineKind::Output,
        " - [deleted]         (none)     -> origin/fix/old-graph",
    ),
];

/// Shell name shown on the terminal tab.
pub const MOCK_SHELL: &str = "zsh";
