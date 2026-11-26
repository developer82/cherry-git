//! Reading the side agent's reply.
//!
//! The agent is asked to reply in tagged sections:
//!
//! ```text
//! TEXT:
//! Light **Markdown** answer, any number of lines.
//! COMMAND: git branch -d old
//! EXPLAIN: Delete the merged branch
//! SUGGEST: Push the branch
//! SUGGEST: Show the log
//! ```
//!
//! `NEEDS_ACCESS: <reason>` asks to read repository files. A reply without
//! tags is read as text.

use crate::services::terminal_assist::answer::{MAX_STEPS, SuggestedStep, clean_command, tagged};
use crate::services::terminal_assist::risk::classify_risk;

/// Most quick-prompt suggestions kept from one reply.
pub const MAX_SUGGESTIONS: usize = 4;

/// Longest suggestion kept, in characters; longer ones are dropped.
pub const MAX_SUGGESTION_CHARS: usize = 60;

/// What the side agent answered.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatAnswer {
    /// The answer text (light Markdown); may be empty when there are steps.
    pub text: String,
    /// Commands the agent proposes, in order (at most [`MAX_STEPS`]).
    pub steps: Vec<SuggestedStep>,
    /// What the user may want to ask next (at most [`MAX_SUGGESTIONS`]).
    pub suggestions: Vec<String>,
    /// Set when the agent needs to read repository files; why.
    pub needs_access: Option<String>,
}

impl ChatAnswer {
    /// A plain-text form, replayed as this turn in later prompts.
    #[must_use]
    pub fn summary(&self) -> String {
        let mut summary = self.text.trim().to_owned();
        for step in &self.steps {
            if !summary.is_empty() {
                summary.push('\n');
            }
            summary.push_str("Proposed command: ");
            summary.push_str(&step.command);
        }
        if let Some(reason) = &self.needs_access {
            if !summary.is_empty() {
                summary.push('\n');
            }
            summary.push_str("(asked to read files: ");
            summary.push_str(reason);
            summary.push(')');
        }
        summary
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Text,
    Command,
    NeedsAccess,
    Other,
}

/// Reads the agent's reply `raw`. `None` when it says nothing.
#[must_use]
pub fn parse_chat_answer(raw: &str) -> Option<ChatAnswer> {
    let mut answer = ChatAnswer::default();
    let mut text: Vec<&str> = Vec::new();
    let mut section = Section::Text;

    for line in unwrap_fence(raw).lines() {
        let trimmed = line.trim();
        if let Some(first) = tagged(trimmed, "TEXT:") {
            if !first.is_empty() {
                text.push(first);
            }
            section = Section::Text;
        } else if let Some(command) = tagged(trimmed, "COMMAND:") {
            let command = clean_command(command);
            if !command.is_empty() {
                answer.steps.push(SuggestedStep {
                    risk: classify_risk(&command),
                    command,
                    explanation: String::new(),
                });
            }
            section = Section::Command;
        } else if let Some(explanation) = tagged(trimmed, "EXPLAIN:") {
            if let Some(step) = answer.steps.last_mut() {
                append(&mut step.explanation, explanation);
            }
            section = Section::Command;
        } else if let Some(suggestion) = tagged(trimmed, "SUGGEST:") {
            add_suggestion(&mut answer.suggestions, suggestion);
            section = Section::Other;
        } else if let Some(reason) = tagged(trimmed, "NEEDS_ACCESS:") {
            answer.needs_access = Some(reason.to_owned());
            section = Section::NeedsAccess;
        } else {
            match section {
                Section::Text => text.push(line.trim_end()),
                Section::Command if !trimmed.is_empty() => {
                    if let Some(step) = answer.steps.last_mut() {
                        append(&mut step.explanation, trimmed);
                    }
                }
                Section::NeedsAccess if !trimmed.is_empty() => {
                    if let Some(reason) = answer.needs_access.as_mut() {
                        append(reason, trimmed);
                    }
                }
                _ => {}
            }
        }
    }

    answer.text = text.join("\n").trim().to_owned();
    answer.steps.truncate(MAX_STEPS);
    let empty = answer.text.is_empty() && answer.steps.is_empty() && answer.needs_access.is_none();
    (!empty).then_some(answer)
}

/// `raw` without a code fence wrapping the whole reply (models add one).
fn unwrap_fence(raw: &str) -> &str {
    let trimmed = raw.trim();
    let Some(inner) = trimmed.strip_prefix("```") else {
        return trimmed;
    };
    let Some(inner) = inner.strip_suffix("```") else {
        return trimmed;
    };
    // Drop an info string after the opening fence (e.g. "```text").
    match inner.split_once('\n') {
        Some((info, rest)) if !info.contains(' ') => rest,
        _ => inner,
    }
}

fn add_suggestion(suggestions: &mut Vec<String>, suggestion: &str) {
    let suggestion = suggestion.trim().trim_matches(['"', '`']).trim();
    if suggestion.is_empty()
        || suggestion.chars().count() > MAX_SUGGESTION_CHARS
        || suggestions.len() >= MAX_SUGGESTIONS
        || suggestions
            .iter()
            .any(|known| known.eq_ignore_ascii_case(suggestion))
    {
        return;
    }
    suggestions.push(suggestion.to_owned());
}

fn append(text: &mut String, more: &str) {
    if !text.is_empty() {
        text.push(' ');
    }
    text.push_str(more);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::terminal_assist::risk::{CommandRisk, DestructiveReason};

    #[test]
    fn full_reply_is_read() {
        let answer = parse_chat_answer(
            "TEXT:\nIt was merged in **5d02e7a**.\n\n- safe to delete\nCOMMAND: `git branch -d old`\nEXPLAIN: Delete it\nlocally\nSUGGEST: Push now\nSUGGEST: Show log\n",
        )
        .expect("answer");
        assert_eq!(
            answer.text,
            "It was merged in **5d02e7a**.\n\n- safe to delete"
        );
        assert_eq!(answer.steps.len(), 1);
        assert_eq!(answer.steps[0].command, "git branch -d old");
        assert_eq!(answer.steps[0].explanation, "Delete it locally");
        assert_eq!(answer.suggestions, ["Push now", "Show log"]);
        assert_eq!(answer.needs_access, None);
    }

    #[test]
    fn text_on_the_tag_line_is_kept() {
        let answer = parse_chat_answer("TEXT: Hello\nworld").expect("answer");
        assert_eq!(answer.text, "Hello\nworld");
    }

    #[test]
    fn untagged_reply_is_text_and_keeps_code_fences() {
        let answer = parse_chat_answer("Run this:\n```\ngit status\n```").expect("answer");
        assert_eq!(answer.text, "Run this:\n```\ngit status\n```");
        assert!(answer.steps.is_empty());
    }

    #[test]
    fn fence_around_whole_reply_is_removed() {
        let answer = parse_chat_answer("```text\nTEXT: Hi\nSUGGEST: Next\n```").expect("answer");
        assert_eq!(answer.text, "Hi");
        assert_eq!(answer.suggestions, ["Next"]);
    }

    #[test]
    fn destructive_steps_are_flagged_and_limited() {
        let raw: String = (0..7)
            .map(|index| format!("COMMAND: git reset --hard HEAD~{index}\n"))
            .collect();
        let answer = parse_chat_answer(&raw).expect("answer");
        assert_eq!(answer.steps.len(), MAX_STEPS);
        assert_eq!(
            answer.steps[0].risk,
            CommandRisk::Destructive(DestructiveReason::DiscardsChanges)
        );
    }

    #[test]
    fn suggestions_are_deduplicated_limited_and_short() {
        let long = "x".repeat(MAX_SUGGESTION_CHARS + 1);
        let answer = parse_chat_answer(&format!(
            "TEXT: ok\nSUGGEST: \"One\"\nSUGGEST: one\nSUGGEST: {long}\nSUGGEST:\nSUGGEST: Two\nSUGGEST: Three\nSUGGEST: Four\nSUGGEST: Five"
        ))
        .expect("answer");
        assert_eq!(answer.suggestions, ["One", "Two", "Three", "Four"]);
    }

    #[test]
    fn needs_access_spans_lines() {
        let answer = parse_chat_answer("NEEDS_ACCESS: read the\nbuild script").expect("answer");
        assert_eq!(
            answer.needs_access.as_deref(),
            Some("read the build script")
        );
        assert_eq!(answer.text, "");
    }

    #[test]
    fn explanation_without_step_and_empty_command_are_ignored() {
        let answer = parse_chat_answer("EXPLAIN: nothing\nCOMMAND:   \nTEXT: hi").expect("answer");
        assert!(answer.steps.is_empty());
        assert_eq!(answer.text, "hi");
    }

    #[test]
    fn empty_reply_is_none() {
        assert_eq!(parse_chat_answer(""), None);
        assert_eq!(parse_chat_answer("```\n```"), None);
        assert_eq!(parse_chat_answer("SUGGEST: only this"), None);
    }

    #[test]
    fn summary_lists_text_commands_and_access() {
        let answer = parse_chat_answer("TEXT: Done\nCOMMAND: git push\nNEEDS_ACCESS: files")
            .expect("answer");
        assert_eq!(
            answer.summary(),
            "Done\nProposed command: git push\n(asked to read files: files)"
        );
        let bare = ChatAnswer {
            needs_access: Some("why".into()),
            ..ChatAnswer::default()
        };
        assert_eq!(bare.summary(), "(asked to read files: why)");
    }
}
