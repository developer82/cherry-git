//! Use case: send a message to the side agent (the inspector's chat) and
//! read its answer.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use cherry_git_domain::{
    AiAgent, ChangeMaterial, ChangeTarget, ChatAnswer, ChatPromptContext, ChatRequest,
    ChatTranscript, ChatTurn, ContextItem, ContextRenderer, FileDiff, PROMPT_TRANSCRIPT_BUDGET,
    RepoAccess, ShellKind, TerminalAssistSettings, build_chat_prompt, parse_chat_answer,
    redact_secrets,
};

use crate::ports::cancellation::CancellationToken;
use crate::ports::git_repository::GitRepository;
use crate::ports::terminal_assistant::{
    AgentActivity, AgentError, AgentQuestion, AgentSandbox, TerminalAssistant, ToolAccess,
};

/// Longest time the side agent may take for one answer.
pub const SIDE_AGENT_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Most files whose diff is loaded for one context item.
const MAX_DIFF_FILES: usize = 40;

/// One message for the side agent.
#[derive(Debug, Clone)]
pub struct SideAgentRequest {
    /// The agent to ask.
    pub agent: AiAgent,
    /// The user's message, or a request to continue after command results.
    pub request: ChatRequest,
    /// Shell the proposed commands are for.
    pub shell: ShellKind,
    /// Operating system name, e.g. `macOS`.
    pub operating_system: String,
    /// The repository's root folder.
    pub repository_root: PathBuf,
    /// Short repository state (see `describe_repository`), when known.
    pub repository_state: Option<String>,
    /// Items pinned to this message.
    pub context: Vec<ContextItem>,
    /// The conversation before this message.
    pub transcript: ChatTranscript,
    /// File access and redaction settings (shared with terminal assist).
    pub settings: TerminalAssistSettings,
    /// Whether the user allowed reading files for this conversation.
    pub access_granted: bool,
    /// Whether proposed commands run automatically.
    pub auto_run: bool,
}

/// What came of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideAgentOutcome {
    /// The agent answered.
    Answered(ChatAnswer),
    /// The agent needs to read files; the user must allow it. Its reason.
    AccessNeeded(String),
    /// The agent needs to read files, which the settings forbid.
    AccessDisabled,
    /// The agent needs to read files but cannot be limited to reading.
    AccessUnsupported,
    /// The agent's reply was empty.
    NoAnswer,
}

/// Asks the side agent and interprets its reply.
///
/// Runs git and the agent's program and waits for them; run it off the UI
/// thread.
#[derive(Clone)]
pub struct AskSideAgent {
    assistant: Arc<dyn TerminalAssistant>,
    git: Arc<dyn GitRepository>,
}

impl AskSideAgent {
    /// Creates the command with an injected assistant and git access (for
    /// the details of pinned commits).
    #[must_use]
    pub fn new(assistant: Arc<dyn TerminalAssistant>, git: Arc<dyn GitRepository>) -> Self {
        Self { assistant, git }
    }

    /// How far `agent`'s tools can be restricted.
    #[must_use]
    pub fn sandbox(&self, agent: AiAgent) -> AgentSandbox {
        self.assistant.sandbox(agent)
    }

    /// Sends `request` and waits for the answer, reporting what the agent
    /// does to `progress`.
    ///
    /// # Errors
    ///
    /// The assistant's [`AgentError`].
    pub fn execute(
        &self,
        request: &SideAgentRequest,
        cancel: &CancellationToken,
        progress: &dyn Fn(AgentActivity),
    ) -> Result<SideAgentOutcome, AgentError> {
        let sandbox = self.assistant.sandbox(request.agent);
        let restricted = sandbox == AgentSandbox::ReadOnly;
        let can_read_files = restricted
            && match request.settings.repo_access {
                RepoAccess::AlwaysRead => true,
                RepoAccess::Ask => request.access_granted,
                RepoAccess::Never => false,
            };
        // Agents whose tools cannot be limited get no repository content
        // (diffs, messages, command output): it could steer them.
        let redact = |text: String| {
            if request.settings.redact_secrets {
                redact_secrets(&text)
            } else {
                text
            }
        };
        let context_blocks = self
            .context_blocks(request, restricted)
            .into_iter()
            .map(redact)
            .collect();
        let transcript = if restricted {
            request.transcript.clone()
        } else {
            without_output(&request.transcript)
        };
        let prompt = build_chat_prompt(&ChatPromptContext {
            request: request.request.clone(),
            shell: request.shell,
            operating_system: request.operating_system.clone(),
            repository_root: request.repository_root.display().to_string(),
            repository_state: request.repository_state.clone(),
            context_blocks,
            transcript: redact(transcript.render_for_prompt(PROMPT_TRANSCRIPT_BUDGET)),
            can_read_files,
            auto_run: request.auto_run,
        });
        let raw = self.assistant.ask_with_progress(
            &AgentQuestion {
                agent: request.agent,
                prompt: &prompt,
                access: if can_read_files {
                    ToolAccess::ReadOnlyGit
                } else {
                    ToolAccess::None
                },
                working_directory: &request.repository_root,
                timeout: SIDE_AGENT_TIMEOUT,
            },
            cancel,
            progress,
        )?;
        let Some(mut answer) = parse_chat_answer(&raw) else {
            return Ok(SideAgentOutcome::NoAnswer);
        };
        let Some(reason) = answer.needs_access.take() else {
            return Ok(SideAgentOutcome::Answered(answer));
        };
        Ok(if !restricted {
            SideAgentOutcome::AccessUnsupported
        } else if request.settings.repo_access == RepoAccess::Never {
            SideAgentOutcome::AccessDisabled
        } else if can_read_files {
            // It could already read: show its words as the answer.
            if answer.text.is_empty() {
                answer.text = reason;
            }
            SideAgentOutcome::Answered(answer)
        } else {
            SideAgentOutcome::AccessNeeded(reason)
        })
    }

    /// The prompt text of each pinned item; `with_content` adds commit
    /// messages and diffs. Items git cannot describe get a short note.
    fn context_blocks(&self, request: &SideAgentRequest, with_content: bool) -> Vec<String> {
        let root = &request.repository_root;
        let mut renderer = ContextRenderer::default();
        request
            .context
            .iter()
            .map(|item| match item {
                ContextItem::Commit { id, .. } => self
                    .change_material(root, &ChangeTarget::Commit(id.clone()), with_content)
                    .map_or_else(
                        || format!("<commit id=\"{id}\">(details not available)</commit>\n"),
                        |material| renderer.render_change(&material),
                    ),
                ContextItem::WorkingTree => self
                    .change_material(root, &ChangeTarget::WorkingTree, with_content)
                    .map_or_else(
                        || {
                            "<uncommitted-changes>(not available)</uncommitted-changes>\n"
                                .to_owned()
                        },
                        |material| renderer.render_change(&material),
                    ),
                ContextItem::Branch(name) => format!("<branch name=\"{name}\" />\n"),
                ContextItem::File(path) => format!("<file path=\"{path}\" />\n"),
                ContextItem::Conflicts => self.conflicts_block(root),
                ContextItem::OperationError(text) if with_content => {
                    format!("<operation-error>\n{}\n</operation-error>\n", text.trim())
                }
                ContextItem::OperationError(_) => {
                    "<operation-error>(a git operation failed)</operation-error>\n".to_owned()
                }
            })
            .collect()
    }

    fn change_material(
        &self,
        root: &std::path::Path,
        target: &ChangeTarget,
        with_content: bool,
    ) -> Option<ChangeMaterial> {
        let details = self
            .git
            .change_details(root, target)
            .inspect_err(|error| tracing::warn!(%error, "could not load details for the agent"))
            .ok()?;
        if !with_content {
            return Some(ChangeMaterial {
                details,
                message: String::new(),
                diffs: Vec::new(),
            });
        }
        let message = match target {
            ChangeTarget::Commit(id) => self.git.commit_message(root, id).unwrap_or_default(),
            ChangeTarget::WorkingTree | ChangeTarget::Stash(_) | ChangeTarget::Comparison(_) => {
                String::new()
            }
        };
        let diffs = details
            .files
            .iter()
            .take(MAX_DIFF_FILES)
            .filter_map(|file| {
                self.git
                    .file_diff(
                        root,
                        target,
                        &file.path,
                        cherry_git_domain::DiffContext::Changes,
                    )
                    .ok()
                    .map(|lines| FileDiff {
                        path: file.path.clone(),
                        lines,
                    })
            })
            .collect();
        Some(ChangeMaterial {
            details,
            message,
            diffs,
        })
    }

    fn conflicts_block(&self, root: &std::path::Path) -> String {
        let files = self
            .git
            .change_details(root, &ChangeTarget::WorkingTree)
            .map(|details| details.files)
            .unwrap_or_default();
        let mut block = String::from("<conflicts>\nChanged files during the operation:\n");
        for file in files {
            block.push_str(&file.path);
            block.push('\n');
        }
        block.push_str("</conflicts>\n");
        block
    }
}

/// `transcript` with the output of command results left out.
fn without_output(transcript: &ChatTranscript) -> ChatTranscript {
    ChatTranscript::from_turns(
        transcript
            .turns()
            .iter()
            .map(|turn| match turn {
                ChatTurn::Results(results) => ChatTurn::Results(
                    results
                        .iter()
                        .map(|result| cherry_git_domain::CommandResult {
                            output: String::new(),
                            ..result.clone()
                        })
                        .collect(),
                ),
                other => other.clone(),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Mutex;

    use cherry_git_domain::{ChangeDetails, ChangeKind, CommandResult, DiffLine, FileChange};

    use super::*;
    use crate::ports::git_repository::GitError;
    use crate::test_support::FakeGit;

    struct FakeAssistant {
        sandbox: AgentSandbox,
        reply: String,
        asked: Mutex<Vec<(String, ToolAccess)>>,
    }

    impl FakeAssistant {
        fn new(sandbox: AgentSandbox, reply: &str) -> Arc<Self> {
            Arc::new(Self {
                sandbox,
                reply: reply.to_owned(),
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
            _question: &AgentQuestion<'_>,
            _cancel: &CancellationToken,
        ) -> Result<String, AgentError> {
            unreachable!("the side agent asks with progress")
        }

        fn ask_with_progress(
            &self,
            question: &AgentQuestion<'_>,
            _cancel: &CancellationToken,
            progress: &dyn Fn(AgentActivity),
        ) -> Result<String, AgentError> {
            assert_eq!(question.timeout, SIDE_AGENT_TIMEOUT);
            progress(AgentActivity::Thinking);
            self.asked
                .lock()
                .unwrap()
                .push((question.prompt.to_owned(), question.access));
            if self.reply == "fail" {
                return Err(AgentError::TimedOut);
            }
            Ok(self.reply.clone())
        }
    }

    /// Git with one commit `abc` touching `src/lib.rs`.
    struct OneCommitGit;

    impl GitRepository for OneCommitGit {
        fn resolve_root(&self, path: &Path) -> Result<PathBuf, GitError> {
            Ok(path.to_owned())
        }
        fn snapshot(
            &self,
            root: &Path,
            _max: usize,
        ) -> Result<cherry_git_domain::RepositorySnapshot, GitError> {
            Ok(crate::test_support::snapshot(root))
        }
        fn current_branch(&self, _root: &Path) -> Result<Option<String>, GitError> {
            Ok(None)
        }
        fn last_commit_time(
            &self,
            _root: &Path,
        ) -> Result<Option<std::time::SystemTime>, GitError> {
            Ok(None)
        }
        fn change_details(
            &self,
            _root: &Path,
            target: &ChangeTarget,
        ) -> Result<ChangeDetails, GitError> {
            if target == &ChangeTarget::Commit("missing".into()) {
                return Err(GitError::GitNotFound);
            }
            Ok(ChangeDetails {
                target: target.clone(),
                short_id: "abc".into(),
                subject: "Add API".into(),
                body: String::new(),
                author: "Ann".into(),
                author_email: "ann@example.com".into(),
                date: "2026-01-01".into(),
                parent_count: 1,
                files: vec![FileChange {
                    path: "src/lib.rs".into(),
                    old_path: None,
                    kind: ChangeKind::Modified,
                    additions: 1,
                    deletions: 0,
                }],
            })
        }
        fn commit_message(&self, _root: &Path, _id: &str) -> Result<String, GitError> {
            Ok("Add API\n\nWith token=hunter2 inside".into())
        }
        fn file_diff(
            &self,
            _root: &Path,
            _target: &ChangeTarget,
            _path: &str,
            _context: cherry_git_domain::DiffContext,
        ) -> Result<Vec<DiffLine>, GitError> {
            Ok(vec![DiffLine {
                kind: cherry_git_domain::DiffLineKind::Added,
                old_line: None,
                new_line: Some(1),
                text: "pub fn api() {}".into(),
                crlf: false,
                missing_newline: false,
            }])
        }
        fn file_at_head(&self, _root: &Path, _path: &str) -> Result<Option<Vec<u8>>, GitError> {
            Ok(None)
        }
    }

    fn request() -> SideAgentRequest {
        SideAgentRequest {
            agent: AiAgent::Claude,
            request: ChatRequest::Message("Explain this".into()),
            shell: ShellKind::Zsh,
            operating_system: "macOS".into(),
            repository_root: "/repo".into(),
            repository_state: Some("Branch: main".into()),
            context: vec![ContextItem::Commit {
                id: "abcdef".into(),
                short_id: "abc".into(),
                subject: "Add API".into(),
            }],
            transcript: ChatTranscript::from_turns(vec![ChatTurn::Results(vec![CommandResult {
                command: "git push".into(),
                exit_code: Some(1),
                output: "secret output".into(),
                stopped: false,
            }])]),
            settings: TerminalAssistSettings::default(),
            access_granted: false,
            auto_run: false,
        }
    }

    fn ask(assistant: &Arc<FakeAssistant>, request: &SideAgentRequest) -> SideAgentOutcome {
        let activities = Mutex::new(Vec::new());
        let outcome = AskSideAgent::new(Arc::clone(assistant) as _, Arc::new(OneCommitGit))
            .execute(request, &CancellationToken::new(), &|activity| {
                activities.lock().unwrap().push(activity);
            })
            .unwrap();
        assert_eq!(activities.into_inner().unwrap(), [AgentActivity::Thinking]);
        outcome
    }

    #[test]
    fn answer_is_parsed_and_commit_content_is_sent_redacted() {
        let assistant = FakeAssistant::new(
            AgentSandbox::ReadOnly,
            "TEXT: It adds an API.\nSUGGEST: Review it",
        );
        let outcome = ask(&assistant, &request());
        let SideAgentOutcome::Answered(answer) = outcome else {
            panic!("expected an answer");
        };
        assert_eq!(answer.text, "It adds an API.");
        assert_eq!(answer.suggestions, ["Review it"]);
        let (prompt, access) = assistant.last();
        assert_eq!(access, ToolAccess::None);
        assert!(prompt.contains("<commit id=\"abcdef\">"));
        assert!(prompt.contains("+pub fn api() {}"));
        assert!(prompt.contains("token=[REDACTED]"));
        assert!(!prompt.contains("hunter2"));
        assert!(prompt.contains("secret output"));
        assert!(prompt.contains("User's message: Explain this"));
        assert_eq!(
            AskSideAgent::new(assistant, Arc::new(OneCommitGit)).sandbox(AiAgent::Claude),
            AgentSandbox::ReadOnly
        );
    }

    #[test]
    fn unrestricted_agents_get_no_content() {
        let assistant = FakeAssistant::new(AgentSandbox::Unrestricted, "TEXT: ok");
        let mut request = request();
        request.access_granted = true;
        request.settings.repo_access = RepoAccess::AlwaysRead;
        request
            .context
            .push(ContextItem::OperationError("fatal: x".into()));
        ask(&assistant, &request);
        let (prompt, access) = assistant.last();
        assert_eq!(access, ToolAccess::None);
        assert!(prompt.contains("src/lib.rs"));
        assert!(!prompt.contains("pub fn api"));
        assert!(!prompt.contains("With token"));
        assert!(!prompt.contains("secret output"));
        assert!(!prompt.contains("fatal: x"));
        assert!(prompt.contains("(a git operation failed)"));
    }

    #[test]
    fn granted_access_reads_with_git() {
        let assistant = FakeAssistant::new(AgentSandbox::ReadOnly, "TEXT: ok");
        let mut request = request();
        request.access_granted = true;
        ask(&assistant, &request);
        assert_eq!(assistant.last().1, ToolAccess::ReadOnlyGit);
    }

    #[test]
    fn access_requests_follow_the_settings() {
        let reply = "NEEDS_ACCESS: read the code";
        let restricted = FakeAssistant::new(AgentSandbox::ReadOnly, reply);
        assert_eq!(
            ask(&restricted, &request()),
            SideAgentOutcome::AccessNeeded("read the code".into())
        );
        let mut never = request();
        never.settings.repo_access = RepoAccess::Never;
        assert_eq!(ask(&restricted, &never), SideAgentOutcome::AccessDisabled);
        let mut always = request();
        always.settings.repo_access = RepoAccess::AlwaysRead;
        assert_eq!(
            ask(&restricted, &always),
            SideAgentOutcome::Answered(ChatAnswer {
                text: "read the code".into(),
                ..ChatAnswer::default()
            })
        );
        let unrestricted = FakeAssistant::new(AgentSandbox::Unrestricted, reply);
        assert_eq!(
            ask(&unrestricted, &request()),
            SideAgentOutcome::AccessUnsupported
        );
    }

    #[test]
    fn empty_reply_is_no_answer_and_errors_pass_through() {
        let empty = FakeAssistant::new(AgentSandbox::ReadOnly, "  ");
        assert_eq!(ask(&empty, &request()), SideAgentOutcome::NoAnswer);
        let failing = FakeAssistant::new(AgentSandbox::ReadOnly, "fail");
        let result = AskSideAgent::new(failing as _, Arc::new(OneCommitGit)).execute(
            &request(),
            &CancellationToken::new(),
            &|_| {},
        );
        assert!(matches!(result, Err(AgentError::TimedOut)));
    }

    #[test]
    fn every_context_kind_is_described() {
        let assistant = FakeAssistant::new(AgentSandbox::ReadOnly, "TEXT: ok");
        let mut request = request();
        request.settings.redact_secrets = false;
        request.context = vec![
            ContextItem::Commit {
                id: "missing".into(),
                short_id: "mis".into(),
                subject: String::new(),
            },
            ContextItem::WorkingTree,
            ContextItem::Branch("main".into()),
            ContextItem::File("README.md".into()),
            ContextItem::Conflicts,
            ContextItem::OperationError("fatal: rejected".into()),
        ];
        ask(&assistant, &request);
        let prompt = assistant.last().0;
        assert!(prompt.contains("<commit id=\"missing\">(details not available)</commit>"));
        assert!(prompt.contains("<uncommitted-changes>"));
        assert!(prompt.contains("<branch name=\"main\" />"));
        assert!(prompt.contains("<file path=\"README.md\" />"));
        assert!(prompt.contains("<conflicts>\nChanged files during the operation:\nsrc/lib.rs\n"));
        assert!(prompt.contains("<operation-error>\nfatal: rejected\n</operation-error>"));
    }

    #[test]
    fn working_tree_without_git_is_noted() {
        let assistant = FakeAssistant::new(AgentSandbox::ReadOnly, "TEXT: ok");
        let git = FakeGit {
            missing: true,
            ..FakeGit::default()
        };
        let mut request = request();
        request.context = vec![ContextItem::WorkingTree, ContextItem::Conflicts];
        AskSideAgent::new(Arc::clone(&assistant) as _, Arc::new(git))
            .execute(&request, &CancellationToken::new(), &|_| {})
            .unwrap();
        let prompt = assistant.last().0;
        assert!(prompt.contains("<uncommitted-changes>(not available)</uncommitted-changes>"));
        assert!(prompt.contains("<conflicts>\nChanged files during the operation:\n</conflicts>"));
    }
}
