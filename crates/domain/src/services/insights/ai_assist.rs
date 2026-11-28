//! Commits made with AI coding agents, recognized by their author or
//! `Co-authored-by` trailers.

use std::collections::BTreeMap;

use super::ReportWindow;
use crate::entities::insights::{Identity, InsightData};
use crate::value_objects::ai_agent::AiAgent;

/// AI-assisted commits in the report window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AiAssist {
    /// Commits in the window.
    pub commits: u32,
    /// Commits authored or co-authored by an AI agent.
    pub assisted: u32,
    /// Assisted commits per agent, most first.
    pub by_agent: Vec<(AiAgent, u32)>,
}

impl AiAssist {
    /// Share of commits that were assisted, 0 to 1.
    #[must_use]
    pub fn share(&self) -> f64 {
        if self.commits == 0 {
            0.0
        } else {
            f64::from(self.assisted) / f64::from(self.commits)
        }
    }
}

/// The AI agent `identity` names, if it is one.
#[must_use]
pub fn agent_of(identity: &Identity) -> Option<AiAgent> {
    let name = identity.name.to_lowercase();
    let email = identity.email.to_lowercase();
    let domain = email.rsplit_once('@').map_or("", |(_, domain)| domain);
    let has_word = |word: &str| {
        name.split(|c: char| !c.is_alphanumeric())
            .chain(email.split(|c: char| !c.is_alphanumeric()))
            .any(|part| part == word)
    };
    if domain == "anthropic.com" || has_word("claude") {
        Some(AiAgent::Claude)
    } else if domain == "openai.com" || has_word("codex") {
        Some(AiAgent::Codex)
    } else if has_word("gemini") {
        Some(AiAgent::Gemini)
    } else if has_word("copilot") {
        Some(AiAgent::Copilot)
    } else if has_word("opencode") {
        Some(AiAgent::OpenCode)
    } else if has_word("qwen") {
        Some(AiAgent::Qwen)
    } else if domain == "ampcode.com" {
        Some(AiAgent::Amp)
    } else if has_word("crush") || domain == "charm.sh" {
        Some(AiAgent::Crush)
    } else if domain == "nousresearch.com" {
        Some(AiAgent::Hermes)
    } else if has_word("kimi") || domain == "moonshot.ai" {
        Some(AiAgent::Kimi)
    } else if has_word("cline") {
        Some(AiAgent::Cline)
    } else {
        None
    }
}

/// Counts commits authored or co-authored by AI agents.
#[must_use]
pub fn ai_assist(data: &InsightData, window: &ReportWindow) -> AiAssist {
    let mut result = AiAssist::default();
    let mut by_agent: BTreeMap<AiAgent, u32> = BTreeMap::new();
    for commit in window.commits(data) {
        result.commits += 1;
        let agent = std::iter::once(&commit.author)
            .chain(&commit.co_authors)
            .find_map(agent_of);
        if let Some(agent) = agent {
            result.assisted += 1;
            *by_agent.entry(agent).or_default() += 1;
        }
    }
    result.by_agent = by_agent.into_iter().collect();
    result
        .by_agent
        .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::insights::test_support::{commit, days_ago, now};
    use crate::value_objects::insight_range::InsightRange;

    #[test]
    fn recognizes_agents_by_name_or_email_domain() {
        assert_eq!(
            agent_of(&Identity::new("Claude Opus", "noreply@anthropic.com")),
            Some(AiAgent::Claude)
        );
        assert_eq!(
            agent_of(&Identity::new(
                "Copilot",
                "175728472+Copilot@users.noreply.github.com"
            )),
            Some(AiAgent::Copilot)
        );
        assert_eq!(agent_of(&Identity::new("codex", "")), Some(AiAgent::Codex));
        assert_eq!(
            agent_of(&Identity::new("Amp", "amp@ampcode.com")),
            Some(AiAgent::Amp)
        );
        assert_eq!(
            agent_of(&Identity::new("gemini-cli", "x@y")),
            Some(AiAgent::Gemini)
        );
    }

    #[test]
    fn people_are_not_agents() {
        assert_eq!(
            agent_of(&Identity::new("Ada Lovelace", "ada@example.org")),
            None
        );
        // Whole words only: "Claudette" is a person.
        assert_eq!(agent_of(&Identity::new("Claudette", "c@example.org")), None);
        assert_eq!(agent_of(&Identity::new("Sam", "sam@google.com")), None);
    }

    #[test]
    fn counts_commits_with_an_agent_author_or_co_author() {
        let mut pair = commit("ada@x", days_ago(1), "feat: a", &[]);
        pair.co_authors = vec![Identity::new("Claude", "noreply@anthropic.com")];
        let mut bot = commit("copilot@x", days_ago(2), "fix: b", &[]);
        bot.author = Identity::new("Copilot", "copilot@users.noreply.github.com");
        let mut old = commit("ada@x", days_ago(400), "old", &[]);
        old.co_authors = pair.co_authors.clone();
        let data = InsightData {
            commits: vec![pair, bot, commit("ada@x", days_ago(3), "solo", &[]), old],
            ..InsightData::default()
        };
        let window = ReportWindow::new(InsightRange::Days30, now(), &data);
        let result = ai_assist(&data, &window);
        assert_eq!(result.commits, 3);
        assert_eq!(result.assisted, 2);
        assert_eq!(
            result.by_agent,
            vec![(AiAgent::Claude, 1), (AiAgent::Copilot, 1)]
        );
        assert!((result.share() - 2.0 / 3.0).abs() < 1e-9);
        assert!(AiAssist::default().share().abs() < f64::EPSILON);
    }
}
