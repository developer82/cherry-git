//! AI agents in terminal tabs → the tab badges, the Agent button, and the
//! notification texts.

use std::collections::BTreeSet;

use cherry_git_domain::{AgentRunState, AiAgent};

use super::terminal_assist::agent_display_name;
use crate::view_models::{
    AgentChoiceView, AgentLauncherView, AgentTabStateView, AgentUnavailableView,
};

/// The tab badge for `state`.
#[must_use]
pub fn present_agent_state(state: AgentRunState) -> AgentTabStateView {
    match state {
        AgentRunState::Starting => AgentTabStateView::Starting,
        AgentRunState::Idle => AgentTabStateView::Idle,
        AgentRunState::Working => AgentTabStateView::Working,
        AgentRunState::NeedsAttention => AgentTabStateView::Attention,
        AgentRunState::Done => AgentTabStateView::Done,
        AgentRunState::Exited(_) => AgentTabStateView::Exited,
    }
}

/// The agents the Agent button offers: `installed` (`None`: detection has
/// not finished) in display order, starting `chosen` (the settings' agent)
/// when it is installed, else the first one. Disabled without an open
/// repository or an installed agent.
#[must_use]
pub fn present_agent_launcher(
    installed: Option<&BTreeSet<AiAgent>>,
    chosen: Option<AiAgent>,
    repository_open: bool,
) -> AgentLauncherView {
    let agents: Vec<AiAgent> = AiAgent::ALL
        .into_iter()
        .filter(|agent| installed.is_some_and(|installed| installed.contains(agent)))
        .collect();
    let default = chosen
        .and_then(|chosen| agents.iter().position(|agent| *agent == chosen))
        .or_else(|| (!agents.is_empty()).then_some(0));
    let unavailable = if agents.is_empty() {
        AgentUnavailableView::NoAgents
    } else if repository_open {
        AgentUnavailableView::None
    } else {
        AgentUnavailableView::NoRepository
    };
    AgentLauncherView {
        choices: agents
            .iter()
            .enumerate()
            .map(|(index, agent)| AgentChoiceView {
                agent: *agent,
                name: agent_display_name(*agent).to_owned(),
                is_default: Some(index) == default,
                can_resume: agent.resume_arguments().is_some(),
            })
            .collect(),
        default,
        unavailable,
    }
}

/// The installed agent at `index` of the launcher built from `installed`
/// (see [`present_agent_launcher`]).
#[must_use]
pub fn launcher_agent(installed: Option<&BTreeSet<AiAgent>>, index: usize) -> Option<AiAgent> {
    AiAgent::ALL
        .into_iter()
        .filter(|agent| installed.is_some_and(|installed| installed.contains(agent)))
        .nth(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_map_one_to_one() {
        assert_eq!(
            present_agent_state(AgentRunState::Starting),
            AgentTabStateView::Starting
        );
        assert_eq!(
            present_agent_state(AgentRunState::Idle),
            AgentTabStateView::Idle
        );
        assert_eq!(
            present_agent_state(AgentRunState::Working),
            AgentTabStateView::Working
        );
        assert_eq!(
            present_agent_state(AgentRunState::NeedsAttention),
            AgentTabStateView::Attention
        );
        assert_eq!(
            present_agent_state(AgentRunState::Done),
            AgentTabStateView::Done
        );
        assert_eq!(
            present_agent_state(AgentRunState::Exited(1)),
            AgentTabStateView::Exited
        );
    }

    #[test]
    fn the_launcher_lists_installed_agents_and_starts_the_chosen_one() {
        let installed: BTreeSet<_> = [AiAgent::Gemini, AiAgent::Claude, AiAgent::Amp].into();
        let view = present_agent_launcher(Some(&installed), Some(AiAgent::Gemini), true);
        let names: Vec<_> = view
            .choices
            .iter()
            .map(|choice| choice.name.as_str())
            .collect();
        assert_eq!(names, ["Claude", "Gemini", "Amp"]);
        assert_eq!(view.choices[2].agent, AiAgent::Amp);
        assert_eq!(view.default, Some(1));
        assert!(view.choices[1].is_default);
        assert!(!view.choices[0].is_default);
        assert!(view.choices[0].can_resume);
        assert!(!view.choices[1].can_resume);
        assert_eq!(view.unavailable, AgentUnavailableView::None);
        assert_eq!(launcher_agent(Some(&installed), 1), Some(AiAgent::Gemini));
        assert_eq!(launcher_agent(Some(&installed), 3), None);
    }

    #[test]
    fn without_the_chosen_agent_the_first_installed_one_is_started() {
        let installed: BTreeSet<_> = [AiAgent::Codex].into();
        let view = present_agent_launcher(Some(&installed), Some(AiAgent::Claude), true);
        assert_eq!(view.default, Some(0));
        let view = present_agent_launcher(Some(&installed), None, true);
        assert_eq!(view.default, Some(0));
    }

    #[test]
    fn the_launcher_is_disabled_without_agents_or_a_repository() {
        let view = present_agent_launcher(None, Some(AiAgent::Claude), true);
        assert_eq!(view.unavailable, AgentUnavailableView::NoAgents);
        assert_eq!(view.default, None);
        assert!(view.choices.is_empty());
        assert_eq!(launcher_agent(None, 0), None);
        let installed: BTreeSet<_> = [AiAgent::Codex].into();
        let view = present_agent_launcher(Some(&installed), None, false);
        assert_eq!(view.unavailable, AgentUnavailableView::NoRepository);
        let view = present_agent_launcher(Some(&BTreeSet::new()), None, false);
        assert_eq!(view.unavailable, AgentUnavailableView::NoAgents);
    }
}
