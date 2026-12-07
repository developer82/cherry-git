//! Use case: ask the AI agent to write a commit message for the
//! uncommitted changes (the staged ones, or every change when nothing is
//! staged).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cherry_git_domain::{
    AiAgent, ChangeSide, DraftContext, DraftFile, DraftSource, MAX_DRAFT_DIFF_FILES,
    build_draft_prompt, parse_draft, redact_secrets,
};
use thiserror::Error;

use crate::errors::ApplicationError;
use crate::ports::cancellation::CancellationToken;
use crate::ports::terminal_assistant::{AgentError, AgentQuestion, TerminalAssistant, ToolAccess};
use crate::ports::working_copy::WorkingCopy;

/// Longest time the agent may take to write a message.
pub const DRAFT_TIMEOUT: Duration = Duration::from_secs(120);

/// A request for a commit message.
#[derive(Debug, Clone)]
pub struct DraftRequest {
    /// The agent chosen in the settings.
    pub agent: AiAgent,
    /// The repository's root folder.
    pub repository_root: PathBuf,
    /// Subjects of recent commits, newest first (examples of style).
    pub recent_subjects: Vec<String>,
    /// Longest summary line wanted.
    pub summary_limit: usize,
    /// Whether secrets are hidden in the diff sent to the agent.
    pub redact_secrets: bool,
}

/// What came of a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftOutcome {
    /// The agent wrote this message, describing the `source` changes.
    Drafted {
        /// The message.
        message: String,
        /// Which changes it describes.
        source: DraftSource,
    },
    /// There are no changes to describe.
    NothingToDescribe,
    /// The agent's reply held no message.
    NoAnswer,
}

/// Why no message was written.
#[derive(Debug, Error)]
pub enum DraftError {
    /// The changes could not be read.
    #[error(transparent)]
    Repository(#[from] ApplicationError),
    /// The agent failed, timed out, or was cancelled.
    #[error(transparent)]
    Agent(#[from] AgentError),
}

/// Reads the changes, asks the agent, and reads its message.
///
/// Runs git and the agent's program and waits for them; run it off the UI
/// thread.
#[derive(Clone)]
pub struct DraftCommitMessage {
    assistant: Arc<dyn TerminalAssistant>,
    working_copy: Arc<dyn WorkingCopy>,
}

impl DraftCommitMessage {
    /// Creates the command with an injected assistant and working copy.
    #[must_use]
    pub fn new(assistant: Arc<dyn TerminalAssistant>, working_copy: Arc<dyn WorkingCopy>) -> Self {
        Self {
            assistant,
            working_copy,
        }
    }

    /// Writes a message for the changes of `request`'s repository.
    ///
    /// The agent is given the diff in its prompt and no access to the
    /// repository ([`ToolAccess::None`]), so agents whose tools cannot be
    /// restricted run in an empty folder.
    ///
    /// # Errors
    ///
    /// [`DraftError`] when the changes cannot be read or the agent fails;
    /// [`AgentError::Cancelled`] once `cancel` is triggered.
    pub fn execute(
        &self,
        request: &DraftRequest,
        cancel: &CancellationToken,
    ) -> Result<DraftOutcome, DraftError> {
        let root = &request.repository_root;
        let changes = self
            .working_copy
            .changes(root)
            .map_err(ApplicationError::from)?;
        let (source, side) = if changes.side(ChangeSide::Staged).next().is_some() {
            (DraftSource::Staged, ChangeSide::Staged)
        } else {
            (DraftSource::Unstaged, ChangeSide::Unstaged)
        };
        let entries: Vec<_> = changes.side(side).collect();
        if entries.is_empty() {
            return Ok(DraftOutcome::NothingToDescribe);
        }
        let files = entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let lines =
                    if index < MAX_DRAFT_DIFF_FILES && !cancel.is_cancelled() {
                        self.working_copy
                        .diff(root, side, &entry.path, cherry_git_domain::DiffContext::Changes)
                        .map(|diff| diff.lines)
                        .inspect_err(|error| {
                            tracing::warn!(%error, "could not read a diff for the commit message");
                        })
                        .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                DraftFile::new(entry, source, lines)
            })
            .collect();
        if cancel.is_cancelled() {
            return Err(AgentError::Cancelled.into());
        }
        let redact = |text: &str| {
            if request.redact_secrets {
                redact_secrets(text)
            } else {
                text.to_owned()
            }
        };
        let prompt = build_draft_prompt(
            &DraftContext {
                source,
                files,
                recent_subjects: request.recent_subjects.clone(),
                summary_limit: request.summary_limit,
            },
            &redact,
        );
        let reply = self.assistant.ask(
            &AgentQuestion {
                agent: request.agent,
                prompt: &prompt,
                access: ToolAccess::None,
                working_directory: root,
                timeout: DRAFT_TIMEOUT,
            },
            cancel,
        )?;
        Ok(
            parse_draft(&reply).map_or(DraftOutcome::NoAnswer, |message| DraftOutcome::Drafted {
                message,
                source,
            }),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use cherry_git_domain::{EntryState, WorkingTreeEntry};

    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::ports::terminal_assistant::AgentSandbox;
    use crate::test_support::FakeWorkingCopy;

    /// Records each prompt and answers with a fixed reply.
    struct FakeAssistant {
        reply: Result<String, fn() -> AgentError>,
        prompts: Mutex<Vec<(String, ToolAccess)>>,
    }

    impl FakeAssistant {
        fn replying(reply: &str) -> Arc<Self> {
            Arc::new(Self {
                reply: Ok(reply.to_owned()),
                prompts: Mutex::new(Vec::new()),
            })
        }

        fn failing(error: fn() -> AgentError) -> Arc<Self> {
            Arc::new(Self {
                reply: Err(error),
                prompts: Mutex::new(Vec::new()),
            })
        }

        fn prompts(&self) -> Vec<(String, ToolAccess)> {
            self.prompts.lock().unwrap().clone()
        }
    }

    impl TerminalAssistant for FakeAssistant {
        fn sandbox(&self, _agent: AiAgent) -> AgentSandbox {
            AgentSandbox::Unrestricted
        }

        fn ask(
            &self,
            question: &AgentQuestion<'_>,
            _cancel: &CancellationToken,
        ) -> Result<String, AgentError> {
            assert_eq!(question.timeout, DRAFT_TIMEOUT);
            self.prompts
                .lock()
                .unwrap()
                .push((question.prompt.to_owned(), question.access));
            self.reply.clone().map_err(|error| error())
        }
    }

    fn request() -> DraftRequest {
        DraftRequest {
            agent: AiAgent::Claude,
            repository_root: "/repo".into(),
            recent_subjects: vec!["fix: typo".into()],
            summary_limit: 72,
            redact_secrets: true,
        }
    }

    fn draft(
        assistant: &Arc<FakeAssistant>,
        working_copy: FakeWorkingCopy,
        cancel: &CancellationToken,
    ) -> Result<DraftOutcome, DraftError> {
        DraftCommitMessage::new(Arc::clone(assistant) as _, Arc::new(working_copy))
            .execute(&request(), cancel)
    }

    fn mixed() -> FakeWorkingCopy {
        FakeWorkingCopy::with_changes(vec![
            WorkingTreeEntry::tracked("staged.rs", EntryState::Modified, EntryState::Unchanged),
            WorkingTreeEntry::untracked("new.rs"),
        ])
    }

    #[test]
    fn staged_changes_are_described_when_there_are_any() {
        let assistant = FakeAssistant::replying("```\nFix the parser\n```");
        let outcome = draft(&assistant, mixed(), &CancellationToken::new()).unwrap();
        assert_eq!(
            outcome,
            DraftOutcome::Drafted {
                message: "Fix the parser".into(),
                source: DraftSource::Staged,
            }
        );
        let (prompt, access) = assistant.prompts().remove(0);
        assert_eq!(access, ToolAccess::None);
        assert!(prompt.contains("staged.rs"));
        assert!(!prompt.contains("new.rs"));
        assert!(prompt.contains("fix: typo"));
    }

    #[test]
    fn unstaged_changes_are_described_when_nothing_is_staged() {
        let assistant = FakeAssistant::replying("Add new module");
        let working_copy =
            FakeWorkingCopy::with_changes(vec![WorkingTreeEntry::untracked("new.rs")]);
        let outcome = draft(&assistant, working_copy, &CancellationToken::new()).unwrap();
        assert!(matches!(
            outcome,
            DraftOutcome::Drafted {
                source: DraftSource::Unstaged,
                ..
            }
        ));
        assert!(assistant.prompts()[0].0.contains("=== new.rs (added)"));
    }

    #[test]
    fn no_changes_means_nothing_to_describe_without_asking() {
        let assistant = FakeAssistant::replying("unused");
        let working_copy =
            FakeWorkingCopy::with_changes(vec![WorkingTreeEntry::conflict("both.rs")]);
        let outcome = draft(&assistant, working_copy, &CancellationToken::new()).unwrap();
        assert_eq!(outcome, DraftOutcome::NothingToDescribe);
        assert!(assistant.prompts().is_empty());
    }

    #[test]
    fn an_empty_reply_is_no_answer() {
        let assistant = FakeAssistant::replying("  \n");
        let outcome = draft(&assistant, mixed(), &CancellationToken::new()).unwrap();
        assert_eq!(outcome, DraftOutcome::NoAnswer);
    }

    #[test]
    fn agent_failures_are_reported() {
        let assistant = FakeAssistant::failing(|| AgentError::TimedOut);
        let error = draft(&assistant, mixed(), &CancellationToken::new()).unwrap_err();
        assert!(matches!(error, DraftError::Agent(AgentError::TimedOut)));
    }

    #[test]
    fn a_diff_that_cannot_be_read_is_sent_without_lines() {
        let assistant = FakeAssistant::replying("Change");
        let working_copy = mixed();
        working_copy.fail_next(GitError::GitNotFound);
        draft(&assistant, working_copy, &CancellationToken::new()).unwrap();
        assert!(
            assistant.prompts()[0]
                .0
                .contains("=== staged.rs (modified)\n(no text diff)")
        );
    }

    #[test]
    fn a_cancelled_request_does_not_ask_the_agent() {
        let assistant = FakeAssistant::replying("unused");
        let cancel = CancellationToken::new();
        cancel.cancel();
        let error = draft(&assistant, mixed(), &cancel).unwrap_err();
        assert!(matches!(error, DraftError::Agent(AgentError::Cancelled)));
        assert!(assistant.prompts().is_empty());
    }
}
