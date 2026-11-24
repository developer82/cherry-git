//! The [`ShellKind`] value object.

/// The family of shell running in a terminal session. It decides the
/// command syntax the AI agent must use and whether shell integration (and
/// so terminal AI assist) is available.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ShellKind {
    /// Z shell.
    Zsh,
    /// GNU Bash.
    Bash,
    /// PowerShell 7 or later (`pwsh`).
    Pwsh,
    /// Windows PowerShell 5.1 (`powershell`).
    WindowsPowerShell,
    /// Windows Command Prompt (`cmd`).
    Cmd,
    /// Any other shell (fish, nu, sh, …): no shell integration.
    #[default]
    Other,
}

impl ShellKind {
    /// The kind of shell called `name` (its program name without
    /// directory or extension, compared without case).
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "zsh" => Self::Zsh,
            "bash" => Self::Bash,
            "pwsh" => Self::Pwsh,
            "powershell" => Self::WindowsPowerShell,
            "cmd" => Self::Cmd,
            _ => Self::Other,
        }
    }

    /// Whether Cherry Git can add shell integration (prompt marks) to this
    /// shell.
    #[must_use]
    pub fn supports_integration(self) -> bool {
        self != Self::Other
    }

    /// How the shell's command language is described to an AI agent.
    #[must_use]
    pub fn syntax_description(self) -> &'static str {
        match self {
            Self::Zsh => "zsh",
            Self::Bash => "bash",
            Self::Pwsh => "PowerShell 7 (pwsh)",
            Self::WindowsPowerShell => {
                "Windows PowerShell 5.1 (no && or || operators; use ; and $? checks)"
            }
            Self::Cmd => "Windows Command Prompt (cmd.exe batch syntax)",
            Self::Other => "a POSIX-compatible shell",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_map_to_kinds_ignoring_case() {
        assert_eq!(ShellKind::from_name("zsh"), ShellKind::Zsh);
        assert_eq!(ShellKind::from_name("Bash"), ShellKind::Bash);
        assert_eq!(ShellKind::from_name("pwsh"), ShellKind::Pwsh);
        assert_eq!(
            ShellKind::from_name("PowerShell"),
            ShellKind::WindowsPowerShell
        );
        assert_eq!(ShellKind::from_name("CMD"), ShellKind::Cmd);
        assert_eq!(ShellKind::from_name("fish"), ShellKind::Other);
        assert_eq!(ShellKind::from_name(""), ShellKind::Other);
    }

    #[test]
    fn only_known_shells_support_integration() {
        for kind in [
            ShellKind::Zsh,
            ShellKind::Bash,
            ShellKind::Pwsh,
            ShellKind::WindowsPowerShell,
            ShellKind::Cmd,
        ] {
            assert!(kind.supports_integration(), "{kind:?}");
        }
        assert!(!ShellKind::Other.supports_integration());
    }

    #[test]
    fn every_kind_has_a_syntax_description() {
        assert!(
            ShellKind::WindowsPowerShell
                .syntax_description()
                .contains("no &&")
        );
        assert_eq!(ShellKind::Zsh.syntax_description(), "zsh");
        assert!(ShellKind::Cmd.syntax_description().contains("cmd.exe"));
        assert!(!ShellKind::Other.syntax_description().is_empty());
        assert!(ShellKind::Pwsh.syntax_description().contains("pwsh"));
        assert_eq!(ShellKind::Bash.syntax_description(), "bash");
    }
}
