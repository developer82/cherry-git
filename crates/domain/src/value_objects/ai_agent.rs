//! The [`AiAgent`] value object.

/// An AI coding agent (a command-line tool installed on the user's
/// computer) that Cherry Git can use for background work on a repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AiAgent {
    /// Anthropic's Claude Code.
    Claude,
    /// OpenAI's Codex CLI.
    Codex,
    /// Google's Gemini CLI.
    Gemini,
    /// GitHub Copilot CLI.
    Copilot,
    /// OpenCode.
    OpenCode,
    /// Qwen Code.
    Qwen,
    /// Sourcegraph's Amp.
    Amp,
    /// Charm's Crush.
    Crush,
    /// Nous Research's Hermes Agent.
    Hermes,
    /// Moonshot AI's Kimi CLI.
    Kimi,
    /// Cline CLI.
    Cline,
}

impl AiAgent {
    /// Every supported agent, in the order they are offered to the user.
    pub const ALL: [Self; 11] = [
        Self::Claude,
        Self::Codex,
        Self::Gemini,
        Self::Copilot,
        Self::OpenCode,
        Self::Qwen,
        Self::Amp,
        Self::Crush,
        Self::Hermes,
        Self::Kimi,
        Self::Cline,
    ];

    /// Short lowercase name for folders and branches made for the agent
    /// (e.g. `claude`).
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Gemini => "gemini",
            Self::Copilot => "copilot",
            Self::OpenCode => "opencode",
            Self::Qwen => "qwen",
            Self::Amp => "amp",
            Self::Crush => "crush",
            Self::Hermes => "hermes",
            Self::Kimi => "kimi",
            Self::Cline => "cline",
        }
    }

    /// How the agent can report its progress when it runs interactively in
    /// a terminal tab.
    #[must_use]
    pub const fn hook_support(self) -> AgentHookSupport {
        match self {
            Self::Claude => AgentHookSupport::Full,
            Self::Codex => AgentHookSupport::TurnEnd,
            _ => AgentHookSupport::None,
        }
    }

    /// Arguments that start the agent in its most recent conversation in
    /// the folder, or `None` when it has no such option.
    #[must_use]
    pub const fn resume_arguments(self) -> Option<&'static [&'static str]> {
        match self {
            Self::Claude | Self::Copilot | Self::OpenCode => Some(&["--continue"]),
            Self::Codex => Some(&["resume", "--last"]),
            _ => None,
        }
    }
}

/// What an agent reports about its own progress (through hooks Cherry Git
/// adds when it starts the agent). Without reports its state is guessed
/// from its terminal output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentHookSupport {
    /// Nothing: the state is guessed.
    None,
    /// Only that a turn ended (a quiet agent that has not reported it is
    /// waiting for the user).
    TurnEnd,
    /// When it starts, works, waits for the user, and ends a turn.
    Full,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_distinct_lowercase_words() {
        let slugs: std::collections::BTreeSet<_> =
            AiAgent::ALL.into_iter().map(AiAgent::slug).collect();
        assert_eq!(slugs.len(), AiAgent::ALL.len());
        assert!(
            slugs
                .iter()
                .all(|slug| slug.chars().all(|c| c.is_ascii_lowercase()))
        );
    }

    #[test]
    fn hooks_are_known_for_claude_and_codex_only() {
        assert_eq!(AiAgent::Claude.hook_support(), AgentHookSupport::Full);
        assert_eq!(AiAgent::Codex.hook_support(), AgentHookSupport::TurnEnd);
        assert_eq!(AiAgent::Gemini.hook_support(), AgentHookSupport::None);
        assert_eq!(AiAgent::Cline.hook_support(), AgentHookSupport::None);
    }

    #[test]
    fn resume_arguments_match_each_command_line() {
        assert_eq!(
            AiAgent::Claude.resume_arguments(),
            Some(&["--continue"][..])
        );
        assert_eq!(
            AiAgent::Codex.resume_arguments(),
            Some(&["resume", "--last"][..])
        );
        assert_eq!(
            AiAgent::Copilot.resume_arguments(),
            Some(&["--continue"][..])
        );
        assert_eq!(
            AiAgent::OpenCode.resume_arguments(),
            Some(&["--continue"][..])
        );
        assert_eq!(AiAgent::Gemini.resume_arguments(), None);
        assert_eq!(AiAgent::Amp.resume_arguments(), None);
    }

    #[test]
    fn all_lists_every_agent_once_in_display_order() {
        assert_eq!(
            AiAgent::ALL,
            [
                AiAgent::Claude,
                AiAgent::Codex,
                AiAgent::Gemini,
                AiAgent::Copilot,
                AiAgent::OpenCode,
                AiAgent::Qwen,
                AiAgent::Amp,
                AiAgent::Crush,
                AiAgent::Hermes,
                AiAgent::Kimi,
                AiAgent::Cline,
            ]
        );
        let unique: std::collections::BTreeSet<_> = AiAgent::ALL.into_iter().collect();
        assert_eq!(unique.len(), AiAgent::ALL.len());
    }
}
