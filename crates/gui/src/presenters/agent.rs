//! Agent panel presenter.
//!
//! The agent is not functional yet; [`mock_agent`] shows a placeholder
//! conversation about the selected commit.

use crate::view_models::{AgentViewModel, ChatMessage, ChatRole};

/// Commit and branch the placeholder conversation is about.
const MOCK_CONTEXT: (&str, &str) = ("5d02e7a", "main");

/// Builds the placeholder agent conversation.
#[must_use]
pub fn mock_agent() -> AgentViewModel {
    let (sha, branch) = MOCK_CONTEXT;
    AgentViewModel {
        messages: vec![
            ChatMessage {
                role: ChatRole::User,
                text: "fix/rebase-conflict still shows up locally — is it safe to clean up?"
                    .to_owned(),
                commands: Vec::new(),
                note: String::new(),
                ran: false,
            },
            ChatMessage {
                role: ChatRole::Agent,
                text: "Yes. It was merged into main in 5d02e7a and has no commits that \
                       aren’t on main. You can delete it locally and on origin."
                    .to_owned(),
                commands: vec![
                    "git branch -d fix/rebase-conflict".to_owned(),
                    "git push origin --delete fix/rebase-conflict".to_owned(),
                ],
                note: "Dry-run: 0 commits would be lost.".to_owned(),
                ran: false,
            },
        ],
        context: context_label(sha, branch),
    }
}

/// Label of the context chip: commit id and branch, e.g. `5d02e7a · main`.
#[must_use]
pub fn context_label(sha: &str, branch: &str) -> String {
    format!("{sha} · {branch}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_names_selected_commit_and_branch() {
        assert_eq!(mock_agent().context, "5d02e7a · main");
        assert_eq!(context_label("abc", "dev"), "abc · dev");
    }

    #[test]
    fn conversation_has_question_and_proposed_commands() {
        let agent = mock_agent();
        assert_eq!(agent.messages.len(), 2);
        assert_eq!(agent.messages[0].role, ChatRole::User);
        assert!(agent.messages[0].commands.is_empty());
        let reply = &agent.messages[1];
        assert_eq!(reply.role, ChatRole::Agent);
        assert_eq!(reply.commands.len(), 2);
        assert!(!reply.note.is_empty());
        assert!(!reply.ran);
    }
}
