//! Asks the AI agent about a request typed at the terminal prompt.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cherry_git_domain::{
    AiAgent, AssistAnswer, AssistContext, AssistExchange, RepoAccess, ShellKind,
    TerminalAssistSettings, build_prompt, parse_answer, redact_secrets,
};

use crate::ports::cancellation::CancellationToken;
use crate::ports::terminal_assistant::{
    AgentError, AgentQuestion, AgentSandbox, TerminalAssistant, ToolAccess,
};

/// Longest time an agent may take to answer.
pub const ASSIST_TIMEOUT: Duration = Duration::from_secs(60);

/// Most lines of recent terminal output sent with a request.
pub const MAX_OUTPUT_LINES: usize = 50;

/// A request typed at the terminal prompt, with what is known around it.
#[derive(Debug, Clone)]
pub struct AssistRequest {
    /// The agent chosen in the settings.
    pub agent: AiAgent,
    /// Text after the trigger.
    pub request: String,
    /// The terminal's shell.
    pub shell: ShellKind,
    /// Operating system name, e.g. `macOS`.
    pub operating_system: String,
    /// The shell's working directory (the repository).
    pub working_directory: PathBuf,
    /// Short repository state, when a repository is open.
    pub repository_state: Option<String>,
    /// The terminal's visible text, oldest line first.
    pub terminal_output: String,
    /// The user's assist preferences.
    pub settings: TerminalAssistSettings,
    /// The user allowed file reading for this request or this session.
    pub access_granted: bool,
    /// The previous request in this session and its answer.
    pub previous: Option<AssistExchange>,
}

/// What came of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssistOutcome {
    /// The agent answered (commands or information).
    Answered(AssistAnswer),
    /// The agent needs to read files and the user should be asked; holds
    /// the agent's reason.
    AccessNeeded(String),
    /// The agent needs to read files, but that is turned off in the
    /// settings.
    AccessDisabled,
    /// The agent needs to read files, but cannot be limited to reading.
    AccessUnsupported,
    /// The agent's reply was empty.
    NoAnswer,
}

/// Asks the AI agent and interprets its reply.
///
/// Runs the agent's program and waits for it; run it off the UI thread.
#[derive(Clone)]
pub struct AskTerminalAssist {
    assistant: Arc<dyn TerminalAssistant>,
}

impl AskTerminalAssist {
    /// Creates the command with an injected assistant.
    #[must_use]
    pub fn new(assistant: Arc<dyn TerminalAssistant>) -> Self {
        Self { assistant }
    }

    /// How far `agent`'s tools can be restricted.
    #[must_use]
    pub fn sandbox(&self, agent: AiAgent) -> AgentSandbox {
        self.assistant.sandbox(agent)
    }

    /// Asks the agent about `request`.
    ///
    /// # Errors
    ///
    /// The assistant's [`AgentError`].
    pub fn execute(
        &self,
        request: &AssistRequest,
        cancel: &CancellationToken,
    ) -> Result<AssistOutcome, AgentError> {
        let sandbox = self.assistant.sandbox(request.agent);
        let can_read_files = sandbox == AgentSandbox::ReadOnly
            && match request.settings.repo_access {
                RepoAccess::AlwaysRead => true,
                RepoAccess::Ask => request.access_granted,
                RepoAccess::Never => false,
            };
        let terminal_output = (sandbox == AgentSandbox::ReadOnly)
            .then(|| recent_lines(&request.terminal_output, MAX_OUTPUT_LINES))
            .map(|output| {
                if request.settings.redact_secrets {
                    redact_secrets(&output)
                } else {
                    output
                }
            });
        let prompt = build_prompt(&AssistContext {
            request: request.request.clone(),
            shell: request.shell,
            operating_system: request.operating_system.clone(),
            working_directory: request.working_directory.display().to_string(),
            repository_state: request.repository_state.clone(),
            terminal_output,
            can_read_files,
            previous: request.previous.clone(),
        });
        let raw = self.assistant.ask(
            &AgentQuestion {
                agent: request.agent,
                prompt: &prompt,
                access: if can_read_files {
                    ToolAccess::ReadOnly
                } else {
                    ToolAccess::None
                },
                working_directory: &request.working_directory,
                timeout: ASSIST_TIMEOUT,
            },
            cancel,
        )?;
        Ok(match parse_answer(&raw) {
            None => AssistOutcome::NoAnswer,
            Some(AssistAnswer::NeedsAccess(reason)) => {
                if sandbox == AgentSandbox::Unrestricted {
                    AssistOutcome::AccessUnsupported
                } else if request.settings.repo_access == RepoAccess::Never {
                    AssistOutcome::AccessDisabled
                } else if can_read_files {
                    // It could already read: show its words as information.
                    AssistOutcome::Answered(AssistAnswer::Info(reason))
                } else {
                    AssistOutcome::AccessNeeded(reason)
                }
            }
            Some(answer) => AssistOutcome::Answered(answer),
        })
    }
}

/// The last `count` non-blank-trailing lines of `text`.
fn recent_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let start = lines.len().saturating_sub(count);
    lines[start..].join("\n")
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Records each question and answers with a fixed reply.
    struct FakeAssistant {
        sandbox: AgentSandbox,
        reply: Result<String, fn() -> AgentError>,
        asked: Mutex<Vec<(String, ToolAccess)>>,
    }

    impl FakeAssistant {
        fn new(sandbox: AgentSandbox, reply: &str) -> Arc<Self> {
            Arc::new(Self {
                sandbox,
                reply: Ok(reply.to_owned()),
                asked: Mutex::new(Vec::new()),
            })
        }

        fn last(&self) -> (String, ToolAccess) {
            self.asked.lock().unwrap().last().cloned().unwrap()
        }
    }

    impl TerminalAssistant for FakeAssistant {
        fn sandbox(&self, _agent: AiAgent) -> AgentSandbox {
            self.sandbox
        }

        fn ask(
            &self,
            question: &AgentQuestion<'_>,
            _cancel: &CancellationToken,
        ) -> Result<String, AgentError> {
            assert_eq!(question.timeout, ASSIST_TIMEOUT);
            self.asked
                .lock()
                .unwrap()
                .push((question.prompt.to_owned(), question.access));
            self.reply.clone().map_err(|error| error())
        }
    }

    fn request() -> AssistRequest {
        AssistRequest {
            agent: AiAgent::Claude,
            request: "undo the last commit".into(),
            shell: ShellKind::Bash,
            operating_system: "Linux".into(),
            working_directory: "/repo".into(),
            repository_state: Some("Branch: main".into()),
            terminal_output: "export TOKEN=hunter2\n$ ".into(),
            settings: TerminalAssistSettings::default(),
            access_granted: false,
            previous: None,
        }
    }

    fn ask(assistant: &Arc<FakeAssistant>, request: &AssistRequest) -> AssistOutcome {
        AskTerminalAssist::new(Arc::clone(assistant) as _)
            .execute(request, &CancellationToken::new())
            .unwrap()
    }

    #[test]
    fn commands_are_answered_without_file_access_by_default() {
        let assistant = FakeAssistant::new(
            AgentSandbox::ReadOnly,
            "COMMAND: git reset --soft HEAD~1\nEXPLAIN: Undo",
        );
        let outcome = ask(&assistant, &request());
        assert!(matches!(
            outcome,
            AssistOutcome::Answered(AssistAnswer::Commands(_))
        ));
        let (prompt, access) = assistant.last();
        assert_eq!(access, ToolAccess::None);
        assert!(prompt.contains("Shell: bash"));
        assert!(prompt.contains("Branch: main"));
        assert!(prompt.contains("TOKEN=[REDACTED]"));
        assert!(!prompt.contains("hunter2"));
    }

    #[test]
    fn output_is_sent_unredacted_when_the_user_turned_redaction_off() {
        let assistant = FakeAssistant::new(AgentSandbox::ReadOnly, "INFO: ok");
        let mut request = request();
        request.settings.redact_secrets = false;
        ask(&assistant, &request);
        assert!(assistant.last().0.contains("TOKEN=hunter2"));
    }

    #[test]
    fn only_recent_output_lines_are_sent() {
        let assistant = FakeAssistant::new(AgentSandbox::ReadOnly, "INFO: ok");
        let mut request = request();
        request.terminal_output = (0..80).map(|line| format!("line-{line}\n")).collect();
        ask(&assistant, &request);
        let prompt = assistant.last().0;
        assert!(prompt.contains("line-79"));
        assert!(prompt.contains("line-30"));
        assert!(!prompt.contains("line-29\n"));
    }

    #[test]
    fn needed_access_asks_the_user_then_reads_once_granted() {
        let assistant =
            FakeAssistant::new(AgentSandbox::ReadOnly, "NEEDS_ACCESS: read the Makefile");
        assert_eq!(
            ask(&assistant, &request()),
            AssistOutcome::AccessNeeded("read the Makefile".into())
        );
        let mut granted = request();
        granted.access_granted = true;
        let outcome = ask(&assistant, &granted);
        assert_eq!(assistant.last().1, ToolAccess::ReadOnly);
        assert!(assistant.last().0.contains("You may read"));
        // Asking again while it could read is shown as information.
        assert_eq!(
            outcome,
            AssistOutcome::Answered(AssistAnswer::Info("read the Makefile".into()))
        );
    }

    #[test]
    fn always_read_grants_access_without_asking() {
        let assistant = FakeAssistant::new(AgentSandbox::ReadOnly, "INFO: ok");
        let mut request = request();
        request.settings.repo_access = RepoAccess::AlwaysRead;
        ask(&assistant, &request);
        assert_eq!(assistant.last().1, ToolAccess::ReadOnly);
    }

    #[test]
    fn never_read_reports_access_disabled() {
        let assistant = FakeAssistant::new(AgentSandbox::ReadOnly, "NEEDS_ACCESS: why");
        let mut request = request();
        request.settings.repo_access = RepoAccess::Never;
        request.access_granted = true;
        assert_eq!(ask(&assistant, &request), AssistOutcome::AccessDisabled);
        assert_eq!(assistant.last().1, ToolAccess::None);
    }

    #[test]
    fn unrestricted_agents_never_read_files_or_see_output() {
        let assistant = FakeAssistant::new(AgentSandbox::Unrestricted, "NEEDS_ACCESS: why");
        let mut request = request();
        request.settings.repo_access = RepoAccess::AlwaysRead;
        assert_eq!(ask(&assistant, &request), AssistOutcome::AccessUnsupported);
        let (prompt, access) = assistant.last();
        assert_eq!(access, ToolAccess::None);
        assert!(!prompt.contains("TOKEN"));
    }

    #[test]
    fn empty_replies_are_no_answer() {
        let assistant = FakeAssistant::new(AgentSandbox::ReadOnly, "  ");
        assert_eq!(ask(&assistant, &request()), AssistOutcome::NoAnswer);
    }

    #[test]
    fn agent_errors_are_returned() {
        let assistant = Arc::new(FakeAssistant {
            sandbox: AgentSandbox::ReadOnly,
            reply: Err(|| AgentError::TimedOut),
            asked: Mutex::new(Vec::new()),
        });
        let result = AskTerminalAssist::new(Arc::clone(&assistant) as _)
            .execute(&request(), &CancellationToken::new());
        assert!(matches!(result, Err(AgentError::TimedOut)));
    }

    #[test]
    fn sandbox_is_reported() {
        let assistant = FakeAssistant::new(AgentSandbox::Unrestricted, "");
        assert_eq!(
            AskTerminalAssist::new(assistant).sandbox(AiAgent::Amp),
            AgentSandbox::Unrestricted
        );
    }

    #[test]
    fn previous_exchange_is_included() {
        let assistant = FakeAssistant::new(AgentSandbox::ReadOnly, "INFO: ok");
        let mut request = request();
        request.previous = Some(AssistExchange {
            request: "list branches".into(),
            answer: "git branch".into(),
        });
        ask(&assistant, &request);
        assert!(
            assistant
                .last()
                .0
                .contains("Previous request: list branches")
        );
    }
}
