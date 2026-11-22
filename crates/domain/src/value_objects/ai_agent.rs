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
}

#[cfg(test)]
mod tests {
    use super::*;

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
