//! The side agent's conversation: what the user asked, what the agent
//! answered, and the results of commands the user ran from the chat.

use std::fmt::Write as _;

use super::answer::ChatAnswer;

/// Most turns kept in one conversation; the oldest are dropped first.
pub const MAX_TURNS: usize = 200;

/// Default size budget (characters) of the transcript in a prompt.
pub const PROMPT_TRANSCRIPT_BUDGET: usize = 24_000;

/// Most output characters of a command result replayed to the agent.
pub const MAX_RESULT_OUTPUT_CHARS: usize = 4_000;

/// Most characters of a conversation's title (see [`ChatTranscript::title`]).
pub const MAX_TITLE_CHARS: usize = 60;

/// How a command from the chat finished.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandResult {
    /// The command as it was run.
    pub command: String,
    /// Exit code; `None` when unknown (e.g. run in a terminal without
    /// exit-code reporting, or stopped).
    pub exit_code: Option<i32>,
    /// The end of its output (already redacted).
    pub output: String,
    /// Whether the user stopped it before it finished.
    pub stopped: bool,
}

impl CommandResult {
    /// Whether the command is known to have succeeded.
    #[must_use]
    pub fn succeeded(&self) -> bool {
        !self.stopped && self.exit_code == Some(0)
    }
}

/// One entry of the conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChatTurn {
    /// A message from the user, with short labels of what was in context
    /// (e.g. `commit 5d02e7a`).
    User {
        /// What the user wrote.
        text: String,
        /// Labels of the context items sent with it.
        context: Vec<String>,
    },
    /// The agent's answer.
    Agent(ChatAnswer),
    /// Commands the user ran from an answer, reported back to the agent.
    Results(Vec<CommandResult>),
}

/// The conversation, oldest turn first.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatTranscript {
    turns: Vec<ChatTurn>,
}

impl ChatTranscript {
    /// A transcript holding `turns` (the newest [`MAX_TURNS`] are kept).
    #[must_use]
    pub fn from_turns(turns: Vec<ChatTurn>) -> Self {
        let mut transcript = Self { turns };
        transcript.enforce_limit();
        transcript
    }

    /// The turns, oldest first.
    #[must_use]
    pub fn turns(&self) -> &[ChatTurn] {
        &self.turns
    }

    /// The conversation as it was before turn `turn` (an index into
    /// [`Self::turns`]); all of it when there is no such turn.
    #[must_use]
    pub fn before(&self, turn: usize) -> Self {
        Self {
            turns: self.turns.iter().take(turn).cloned().collect(),
        }
    }

    /// Whether nothing was said yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.turns.is_empty()
    }

    /// Adds `turn` at the end.
    pub fn push(&mut self, turn: ChatTurn) {
        self.turns.push(turn);
        self.enforce_limit();
    }

    /// Forgets the conversation.
    pub fn clear(&mut self) {
        self.turns.clear();
    }

    /// A short title: the first message of the user, on one line, cut at
    /// a word boundary to [`MAX_TITLE_CHARS`] characters (with `…`).
    /// Empty when the user said nothing yet.
    #[must_use]
    pub fn title(&self) -> String {
        let Some(text) = self.turns.iter().find_map(|turn| match turn {
            ChatTurn::User { text, .. } => Some(text),
            _ => None,
        }) else {
            return String::new();
        };
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.chars().count() <= MAX_TITLE_CHARS {
            return line;
        }
        let cut: String = line.chars().take(MAX_TITLE_CHARS - 1).collect();
        let kept = match cut.rfind(' ') {
            Some(space) if space > 0 => &cut[..space],
            _ => cut.as_str(),
        };
        format!("{}…", kept.trim_end())
    }

    /// The most recent agent answer, if any.
    #[must_use]
    pub fn last_answer(&self) -> Option<&ChatAnswer> {
        self.turns.iter().rev().find_map(|turn| match turn {
            ChatTurn::Agent(answer) => Some(answer),
            _ => None,
        })
    }

    /// The conversation as plain text for a prompt, newest turns kept when
    /// it is longer than `budget` characters (an omission note is added).
    #[must_use]
    pub fn render_for_prompt(&self, budget: usize) -> String {
        let mut kept: Vec<String> = Vec::new();
        let mut used = 0;
        let mut omitted = false;
        for turn in self.turns.iter().rev() {
            let text = render_turn(turn);
            let size = text.chars().count() + 1;
            if used + size > budget {
                omitted = true;
                break;
            }
            used += size;
            kept.push(text);
        }
        kept.reverse();
        let mut rendered = String::new();
        if omitted {
            rendered.push_str("(earlier messages omitted)\n");
        }
        rendered.push_str(&kept.join("\n"));
        rendered
    }

    fn enforce_limit(&mut self) {
        if self.turns.len() > MAX_TURNS {
            let excess = self.turns.len() - MAX_TURNS;
            self.turns.drain(..excess);
        }
    }
}

fn render_turn(turn: &ChatTurn) -> String {
    match turn {
        ChatTurn::User { text, context } => {
            if context.is_empty() {
                format!("User: {text}")
            } else {
                format!("User (context: {}): {text}", context.join(", "))
            }
        }
        ChatTurn::Agent(answer) => format!("Assistant: {}", answer.summary()),
        ChatTurn::Results(results) => {
            let mut text = String::from("Command results:");
            for result in results {
                let status = if result.stopped {
                    "stopped by the user".to_owned()
                } else {
                    match result.exit_code {
                        Some(code) => format!("exit code {code}"),
                        None => "exit code unknown".to_owned(),
                    }
                };
                let _ = write!(text, "\n$ {} ({status})", result.command);
                let output = tail_chars(result.output.trim_end(), MAX_RESULT_OUTPUT_CHARS);
                if !output.is_empty() {
                    let _ = write!(text, "\n<command-output>\n{output}\n</command-output>");
                }
            }
            text
        }
    }
}

/// The last `count` characters of `text`.
#[must_use]
pub fn tail_chars(text: &str, count: usize) -> &str {
    let total = text.chars().count();
    if total <= count {
        return text;
    }
    let skip = total - count;
    let start = text
        .char_indices()
        .nth(skip)
        .map_or(text.len(), |(index, _)| index);
    &text[start..]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn user(text: &str) -> ChatTurn {
        ChatTurn::User {
            text: text.into(),
            context: Vec::new(),
        }
    }

    fn agent(text: &str) -> ChatTurn {
        ChatTurn::Agent(ChatAnswer {
            text: text.into(),
            ..ChatAnswer::default()
        })
    }

    #[test]
    fn turns_are_kept_in_order_and_capped() {
        let mut transcript = ChatTranscript::default();
        assert!(transcript.is_empty());
        for index in 0..MAX_TURNS + 3 {
            transcript.push(user(&index.to_string()));
        }
        assert_eq!(transcript.turns().len(), MAX_TURNS);
        assert_eq!(transcript.turns()[0], user("3"));
        transcript.clear();
        assert!(transcript.is_empty());
    }

    #[test]
    fn from_turns_applies_the_cap() {
        let turns = (0..MAX_TURNS + 1).map(|_| user("x")).collect();
        assert_eq!(ChatTranscript::from_turns(turns).turns().len(), MAX_TURNS);
    }

    #[test]
    fn before_keeps_only_earlier_turns() {
        let transcript = ChatTranscript::from_turns(vec![user("a"), agent("b"), user("c")]);
        assert!(transcript.before(0).is_empty());
        assert_eq!(transcript.before(2).turns(), [user("a"), agent("b")]);
        assert_eq!(transcript.before(9), transcript);
    }

    #[test]
    fn last_answer_skips_other_turns() {
        let transcript =
            ChatTranscript::from_turns(vec![agent("first"), user("q"), agent("second"), user("x")]);
        assert_eq!(
            transcript.last_answer().map(|answer| answer.text.as_str()),
            Some("second")
        );
        assert_eq!(ChatTranscript::default().last_answer(), None);
    }

    #[test]
    fn renders_every_turn_kind() {
        let transcript = ChatTranscript::from_turns(vec![
            ChatTurn::User {
                text: "why?".into(),
                context: vec!["commit abc1234".into()],
            },
            agent("because"),
            ChatTurn::Results(vec![
                CommandResult {
                    command: "git push".into(),
                    exit_code: Some(1),
                    output: "rejected\n".into(),
                    stopped: false,
                },
                CommandResult {
                    command: "git fetch".into(),
                    exit_code: None,
                    output: String::new(),
                    stopped: true,
                },
                CommandResult {
                    command: "ls".into(),
                    exit_code: None,
                    output: String::new(),
                    stopped: false,
                },
            ]),
        ]);
        assert_eq!(
            transcript.render_for_prompt(10_000),
            "User (context: commit abc1234): why?\nAssistant: because\nCommand results:\n\
             $ git push (exit code 1)\n<command-output>\nrejected\n</command-output>\n\
             $ git fetch (stopped by the user)\n$ ls (exit code unknown)"
        );
    }

    #[test]
    fn budget_keeps_newest_turns() {
        let transcript = ChatTranscript::from_turns(vec![user("old message"), user("new")]);
        assert_eq!(
            transcript.render_for_prompt(12),
            "(earlier messages omitted)\nUser: new"
        );
    }

    #[test]
    fn success_needs_exit_zero_and_no_stop() {
        let mut result = CommandResult {
            command: "x".into(),
            exit_code: Some(0),
            output: String::new(),
            stopped: false,
        };
        assert!(result.succeeded());
        result.stopped = true;
        assert!(!result.succeeded());
        result.stopped = false;
        result.exit_code = None;
        assert!(!result.succeeded());
    }

    #[test]
    fn tail_respects_characters() {
        assert_eq!(tail_chars("héllo", 3), "llo");
        assert_eq!(tail_chars("hi", 5), "hi");
    }

    #[test]
    fn title_is_the_first_user_message_on_one_line() {
        assert_eq!(ChatTranscript::default().title(), "");
        let transcript = ChatTranscript::from_turns(vec![
            ChatTurn::Results(Vec::new()),
            user("  Why did\n the   rebase fail? "),
            user("second"),
        ]);
        assert_eq!(transcript.title(), "Why did the rebase fail?");
    }

    #[test]
    fn long_titles_are_cut_at_a_word_boundary() {
        let long = "word ".repeat(30);
        let title = ChatTranscript::from_turns(vec![user(&long)]).title();
        assert!(title.ends_with("word…"), "{title}");
        assert!(title.chars().count() <= MAX_TITLE_CHARS);

        let unbroken = "ש".repeat(100);
        let title = ChatTranscript::from_turns(vec![user(&unbroken)]).title();
        assert_eq!(title.chars().count(), MAX_TITLE_CHARS);
        assert!(title.ends_with('…'));
    }
}
