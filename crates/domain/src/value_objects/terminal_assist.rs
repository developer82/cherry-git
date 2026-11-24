//! Settings of terminal AI assist: the [`AssistTrigger`], [`RepoAccess`],
//! and [`TerminalAssistSettings`] value objects.

use thiserror::Error;

/// The character that, typed first on an empty shell prompt, turns the line
/// into a request for the AI agent (`#` by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AssistTrigger(char);

/// Why a character cannot be the assist trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum AssistTriggerError {
    /// Letters and digits start ordinary commands.
    #[error("the trigger cannot be a letter or digit")]
    Alphanumeric,
    /// Spaces and control characters cannot be seen or typed reliably.
    #[error("the trigger must be a visible character")]
    NotVisible,
}

impl AssistTrigger {
    /// The default trigger, `#`.
    pub const DEFAULT: Self = Self('#');

    /// A trigger of `character`.
    ///
    /// # Errors
    ///
    /// [`AssistTriggerError`] when `character` is a letter, digit, space,
    /// or control character.
    pub fn new(character: char) -> Result<Self, AssistTriggerError> {
        if character.is_alphanumeric() {
            return Err(AssistTriggerError::Alphanumeric);
        }
        if character.is_whitespace() || character.is_control() {
            return Err(AssistTriggerError::NotVisible);
        }
        Ok(Self(character))
    }

    /// The trigger of the first character of `text`, when `text` is exactly
    /// one valid character.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut chars = text.chars();
        let character = chars.next()?;
        if chars.next().is_some() {
            return None;
        }
        Self::new(character).ok()
    }

    /// The trigger character.
    #[must_use]
    pub fn character(self) -> char {
        self.0
    }
}

impl Default for AssistTrigger {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Whether the AI agent may read the repository's files while answering.
/// It never edits files or runs commands itself either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RepoAccess {
    /// Ask the user the first time the agent needs to read files.
    #[default]
    Ask,
    /// Let the agent read files without asking.
    AlwaysRead,
    /// Never let the agent read files.
    Never,
}

/// Preferences for terminal AI assist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalAssistSettings {
    /// Whether the trigger is recognized at all.
    pub enabled: bool,
    /// The character that starts a request.
    pub trigger: AssistTrigger,
    /// Whether the agent may read repository files.
    pub repo_access: RepoAccess,
    /// Whether likely secrets are masked in terminal output sent to the
    /// agent.
    pub redact_secrets: bool,
}

impl Default for TerminalAssistSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            trigger: AssistTrigger::DEFAULT,
            repo_access: RepoAccess::Ask,
            redact_secrets: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_enabled_hash_ask_and_redacted() {
        let settings = TerminalAssistSettings::default();
        assert!(settings.enabled);
        assert_eq!(settings.trigger.character(), '#');
        assert_eq!(settings.repo_access, RepoAccess::Ask);
        assert!(settings.redact_secrets);
        assert_eq!(AssistTrigger::default(), AssistTrigger::DEFAULT);
    }

    #[test]
    fn symbols_are_valid_triggers() {
        for character in ['#', '?', '@', '!', '¿', '§'] {
            assert_eq!(
                AssistTrigger::new(character).map(AssistTrigger::character),
                Ok(character)
            );
        }
    }

    #[test]
    fn letters_digits_spaces_and_controls_are_rejected() {
        assert_eq!(
            AssistTrigger::new('a'),
            Err(AssistTriggerError::Alphanumeric)
        );
        assert_eq!(
            AssistTrigger::new('7'),
            Err(AssistTriggerError::Alphanumeric)
        );
        assert_eq!(
            AssistTrigger::new('א'),
            Err(AssistTriggerError::Alphanumeric)
        );
        assert_eq!(AssistTrigger::new(' '), Err(AssistTriggerError::NotVisible));
        assert_eq!(
            AssistTrigger::new('\u{7}'),
            Err(AssistTriggerError::NotVisible)
        );
    }

    #[test]
    fn parse_accepts_exactly_one_valid_character() {
        assert_eq!(
            AssistTrigger::parse("?").map(AssistTrigger::character),
            Some('?')
        );
        assert_eq!(AssistTrigger::parse(""), None);
        assert_eq!(AssistTrigger::parse("##"), None);
        assert_eq!(AssistTrigger::parse("x"), None);
    }
}
