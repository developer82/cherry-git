//! Reading the AI agent's reply.
//!
//! The agent is asked to reply in tagged lines:
//!
//! ```text
//! COMMAND: git reset --soft HEAD~1
//! EXPLAIN: Undo the last commit, keep its changes staged
//! ```
//!
//! (one or more steps), or `INFO: <text>`, or `NEEDS_ACCESS: <reason>`.
//! Replies that ignore the format are shown as information.

use super::risk::{CommandRisk, classify_risk};

/// Most steps shown for one request; further ones are dropped.
pub const MAX_STEPS: usize = 5;

/// One command the agent suggests running.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestedStep {
    /// The command, as the user would type it.
    pub command: String,
    /// What it does (may be empty).
    pub explanation: String,
    /// Whether it may destroy data.
    pub risk: CommandRisk,
}

/// What the agent answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssistAnswer {
    /// Commands to run one after another (at least one).
    Commands(Vec<SuggestedStep>),
    /// Information that is not a command.
    Info(String),
    /// The agent needs to read repository files; the reason it gave.
    NeedsAccess(String),
}

impl AssistAnswer {
    /// A short plain-text form, remembered as context for the next request.
    #[must_use]
    pub fn summary(&self) -> String {
        match self {
            Self::Commands(steps) => steps
                .iter()
                .map(|step| step.command.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Info(text) => text.clone(),
            Self::NeedsAccess(reason) => format!("(needed to read files: {reason})"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    None,
    Command,
    Info,
    NeedsAccess,
}

/// Reads the agent's reply `raw`. `None` when it is empty.
#[must_use]
pub fn parse_answer(raw: &str) -> Option<AssistAnswer> {
    let mut steps: Vec<SuggestedStep> = Vec::new();
    let mut info: Vec<String> = Vec::new();
    let mut needs_access: Option<String> = None;
    let mut untagged: Vec<String> = Vec::new();
    let mut section = Section::None;

    for line in raw.lines() {
        let line = line.trim();
        if line.starts_with("```") {
            continue;
        }
        if let Some(command) = tagged(line, "COMMAND:") {
            let command = clean_command(command);
            if !command.is_empty() {
                steps.push(SuggestedStep {
                    risk: classify_risk(&command),
                    command,
                    explanation: String::new(),
                });
            }
            section = Section::Command;
        } else if let Some(explanation) = tagged(line, "EXPLAIN:") {
            if let Some(step) = steps.last_mut() {
                append(&mut step.explanation, explanation);
            }
            section = Section::Command;
        } else if let Some(text) = tagged(line, "INFO:") {
            info.push(text.to_owned());
            section = Section::Info;
        } else if let Some(reason) = tagged(line, "NEEDS_ACCESS:") {
            needs_access = Some(reason.to_owned());
            section = Section::NeedsAccess;
        } else {
            match section {
                Section::Info => info.push(line.to_owned()),
                Section::Command => {
                    if let Some(step) = steps.last_mut() {
                        append(&mut step.explanation, line);
                    }
                }
                Section::NeedsAccess => {
                    if let Some(reason) = needs_access.as_mut() {
                        append(reason, line);
                    }
                }
                Section::None => untagged.push(line.to_owned()),
            }
        }
    }

    if !steps.is_empty() {
        steps.truncate(MAX_STEPS);
        return Some(AssistAnswer::Commands(steps));
    }
    if let Some(reason) = needs_access {
        return Some(AssistAnswer::NeedsAccess(reason));
    }
    let text = if info.is_empty() { untagged } else { info };
    let text = text.join("\n").trim().to_owned();
    (!text.is_empty()).then_some(AssistAnswer::Info(text))
}

/// The text after `tag` (compared without case) at the start of `line`.
pub(crate) fn tagged<'a>(line: &'a str, tag: &str) -> Option<&'a str> {
    let line = line.trim_start_matches(['-', '*', ' ']);
    let head = line.get(..tag.len())?;
    head.eq_ignore_ascii_case(tag)
        .then(|| line[tag.len()..].trim())
}

/// A command without decoration the model may add: surrounding backticks
/// and a leading prompt sign.
pub(crate) fn clean_command(command: &str) -> String {
    let command = command.trim().trim_matches('`').trim();
    let command = command
        .strip_prefix("$ ")
        .or_else(|| command.strip_prefix("> "))
        .unwrap_or(command);
    command.trim().to_owned()
}

fn append(text: &mut String, more: &str) {
    if more.is_empty() {
        return;
    }
    if !text.is_empty() {
        text.push(' ');
    }
    text.push_str(more);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::terminal_assist::risk::DestructiveReason;

    #[test]
    fn single_command_with_explanation() {
        let answer = parse_answer(
            "COMMAND: git reset --soft HEAD~1\nEXPLAIN: Undo the last commit, keep changes staged\n",
        );
        assert_eq!(
            answer,
            Some(AssistAnswer::Commands(vec![SuggestedStep {
                command: "git reset --soft HEAD~1".into(),
                explanation: "Undo the last commit, keep changes staged".into(),
                risk: CommandRisk::Normal,
            }]))
        );
    }

    #[test]
    fn several_steps_keep_their_order_and_risk() {
        let Some(AssistAnswer::Commands(steps)) = parse_answer(
            "COMMAND: git fetch origin\nEXPLAIN: Get the latest\nCOMMAND: git reset --hard origin/main\nEXPLAIN: Match the remote\n",
        ) else {
            panic!("expected commands");
        };
        assert_eq!(steps.len(), 2);
        assert_eq!(steps[0].command, "git fetch origin");
        assert_eq!(steps[1].explanation, "Match the remote");
        assert_eq!(
            steps[1].risk,
            CommandRisk::Destructive(DestructiveReason::DiscardsChanges)
        );
    }

    #[test]
    fn decorations_and_fences_are_removed() {
        let Some(AssistAnswer::Commands(steps)) =
            parse_answer("```\n- command: `$ git status`\nexplain: Show\nchanges here\n```")
        else {
            panic!("expected commands");
        };
        assert_eq!(steps[0].command, "git status");
        assert_eq!(steps[0].explanation, "Show changes here");
    }

    #[test]
    fn steps_beyond_the_limit_are_dropped() {
        let raw: String = (0..8)
            .map(|index| format!("COMMAND: echo {index}\n"))
            .collect();
        let Some(AssistAnswer::Commands(steps)) = parse_answer(&raw) else {
            panic!("expected commands");
        };
        assert_eq!(steps.len(), MAX_STEPS);
    }

    #[test]
    fn info_spans_lines() {
        assert_eq!(
            parse_answer("INFO: HEAD is the commit you are on.\nIt moves when you commit."),
            Some(AssistAnswer::Info(
                "HEAD is the commit you are on.\nIt moves when you commit.".into()
            ))
        );
    }

    #[test]
    fn needs_access_carries_the_reason() {
        assert_eq!(
            parse_answer("NEEDS_ACCESS: must read the build\nscript"),
            Some(AssistAnswer::NeedsAccess(
                "must read the build script".into()
            ))
        );
    }

    #[test]
    fn commands_win_over_other_sections() {
        assert!(matches!(
            parse_answer("NEEDS_ACCESS: maybe\nCOMMAND: ls"),
            Some(AssistAnswer::Commands(_))
        ));
    }

    #[test]
    fn untagged_replies_become_information() {
        assert_eq!(
            parse_answer("You are on branch main.\n"),
            Some(AssistAnswer::Info("You are on branch main.".into()))
        );
    }

    #[test]
    fn empty_replies_are_none() {
        assert_eq!(parse_answer(""), None);
        assert_eq!(parse_answer("  \n```\n```\n"), None);
        assert_eq!(parse_answer("COMMAND:   \n"), None);
    }

    #[test]
    fn summaries_are_plain_text() {
        let commands = AssistAnswer::Commands(vec![
            SuggestedStep {
                command: "a".into(),
                explanation: String::new(),
                risk: CommandRisk::Normal,
            },
            SuggestedStep {
                command: "b".into(),
                explanation: String::new(),
                risk: CommandRisk::Normal,
            },
        ]);
        assert_eq!(commands.summary(), "a\nb");
        assert_eq!(AssistAnswer::Info("x".into()).summary(), "x");
        assert!(
            AssistAnswer::NeedsAccess("y".into())
                .summary()
                .contains('y')
        );
    }
}
