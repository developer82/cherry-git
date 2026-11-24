//! Presentation state of terminal AI assist: the request in flight, the
//! answer card, running suggested steps one by one, and the session's
//! memory (previous exchange, "auto-allow file reading").
//!
//! [`AssistFlow`] is pure: user actions and agent results go in, and
//! [`AssistEffect`]s (what the controller must do: ask the agent, write to
//! the shell, copy) come out. It lives on the UI thread inside the
//! terminal controller.

use cherry_git_application::{AgentError, AssistOutcome};
use cherry_git_domain::{
    AssistAnswer, AssistExchange, CommandRisk, PromptPhase, PromptState, SuggestedStep,
};

/// Why the card shows an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AssistErrorKind {
    /// The agent's program is not installed (any more).
    NotInstalled,
    /// No answer within the time limit.
    TimedOut,
    /// The agent failed; its last error line.
    Failed(String),
    /// The agent replied with nothing.
    NoAnswer,
    /// The agent needs to read files, which the settings forbid.
    AccessDisabled,
    /// The agent needs to read files but cannot be limited to reading.
    AccessUnsupported,
}

/// Where a suggested step is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepStage {
    /// Waiting for the user to run (or insert) it.
    Ready,
    /// Destructive: waiting for a second confirmation.
    ConfirmDestructive,
    /// Sent to the shell; waiting for its prompt to come back. Holds the
    /// shell's counters when it was sent.
    Running {
        prompts_shown: u64,
        commands_finished: u64,
    },
    /// The previous step failed with this exit code; later steps are not
    /// offered.
    Failed(i32),
}

/// What the card shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AssistPhase {
    /// No card.
    Idle,
    /// Waiting for the agent.
    Thinking { request: String },
    /// The agent wants to read files; the user decides.
    NeedsAccess { request: String, reason: String },
    /// Suggested commands; `current` is the step offered or running.
    Steps {
        request: String,
        steps: Vec<SuggestedStep>,
        current: usize,
        stage: StepStage,
    },
    /// An informational answer.
    Info { request: String, text: String },
    /// Something went wrong.
    Error {
        request: String,
        kind: AssistErrorKind,
    },
}

/// What the controller must do after an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AssistEffect {
    /// Ask the agent (cancelling any request in flight).
    Ask {
        request: String,
        access_granted: bool,
        generation: u64,
    },
    /// Cancel the request in flight.
    Cancel,
    /// Type `command` at the prompt and press Enter.
    Run(String),
    /// Type `command` at the prompt without running it.
    Insert(String),
    /// Copy `text` to the clipboard.
    Copy(String),
    /// Send the key that was pressed to the shell as usual.
    PassKey,
}

/// A key pressed while assist may be showing a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AssistKey {
    Enter,
    Tab,
    Escape,
    /// Any other key (typing goes back to the shell).
    Other,
}

/// See the module documentation.
#[derive(Debug)]
pub(crate) struct AssistFlow {
    phase: AssistPhase,
    /// Identifies the latest request; older results are ignored.
    generation: u64,
    previous: Option<AssistExchange>,
    /// The user chose "auto-allow for this session".
    session_access: bool,
}

impl Default for AssistFlow {
    fn default() -> Self {
        Self {
            phase: AssistPhase::Idle,
            generation: 0,
            previous: None,
            session_access: false,
        }
    }
}

impl AssistFlow {
    /// What the card shows.
    pub(crate) fn phase(&self) -> &AssistPhase {
        &self.phase
    }

    /// The previous request and answer in this session.
    pub(crate) fn previous(&self) -> Option<&AssistExchange> {
        self.previous.as_ref()
    }

    /// Whether a card is shown.
    pub(crate) fn is_active(&self) -> bool {
        self.phase != AssistPhase::Idle
    }

    /// Forgets the session (a new shell started): previous exchange and
    /// auto-allow. A request in flight is cancelled.
    pub(crate) fn reset(&mut self) -> Vec<AssistEffect> {
        let effects = self.close();
        self.previous = None;
        self.session_access = false;
        effects
    }

    /// The user typed `request` after the trigger.
    pub(crate) fn start(&mut self, request: &str) -> Vec<AssistEffect> {
        let mut effects = self.close();
        self.generation += 1;
        self.phase = AssistPhase::Thinking {
            request: request.to_owned(),
        };
        effects.push(AssistEffect::Ask {
            request: request.to_owned(),
            access_granted: self.session_access,
            generation: self.generation,
        });
        effects
    }

    /// The agent's result for request `generation` arrived. Returns whether
    /// it was shown (results of replaced or cancelled requests are not).
    pub(crate) fn finished(
        &mut self,
        generation: u64,
        result: Result<AssistOutcome, AgentError>,
    ) -> bool {
        let AssistPhase::Thinking { request } = &self.phase else {
            return false;
        };
        if generation != self.generation {
            return false;
        }
        let request = request.clone();
        let error = |kind| AssistPhase::Error {
            request: request.clone(),
            kind,
        };
        self.phase = match result {
            Ok(AssistOutcome::Answered(answer)) => {
                self.previous = Some(AssistExchange {
                    request: request.clone(),
                    answer: answer.summary(),
                });
                match answer {
                    AssistAnswer::Commands(steps) => AssistPhase::Steps {
                        request,
                        steps,
                        current: 0,
                        stage: StepStage::Ready,
                    },
                    AssistAnswer::Info(text) => AssistPhase::Info { request, text },
                    // The use case turns this into an outcome of its own.
                    AssistAnswer::NeedsAccess(reason) => {
                        AssistPhase::NeedsAccess { request, reason }
                    }
                }
            }
            Ok(AssistOutcome::AccessNeeded(reason)) => AssistPhase::NeedsAccess { request, reason },
            Ok(AssistOutcome::AccessDisabled) => error(AssistErrorKind::AccessDisabled),
            Ok(AssistOutcome::AccessUnsupported) => error(AssistErrorKind::AccessUnsupported),
            Ok(AssistOutcome::NoAnswer) => error(AssistErrorKind::NoAnswer),
            Err(AgentError::Cancelled) => AssistPhase::Idle,
            Err(AgentError::NotInstalled) => error(AssistErrorKind::NotInstalled),
            Err(AgentError::TimedOut) => error(AssistErrorKind::TimedOut),
            Err(AgentError::Failed(detail)) => error(AssistErrorKind::Failed(detail)),
            Err(AgentError::Io(source)) => error(AssistErrorKind::Failed(source.to_string())),
        };
        true
    }

    /// The user allowed file reading once, or for the session.
    pub(crate) fn allow(&mut self, for_session: bool) -> Vec<AssistEffect> {
        let AssistPhase::NeedsAccess { request, .. } = &self.phase else {
            return Vec::new();
        };
        let request = request.clone();
        if for_session {
            self.session_access = true;
        }
        self.generation += 1;
        self.phase = AssistPhase::Thinking {
            request: request.clone(),
        };
        vec![AssistEffect::Ask {
            request,
            access_granted: true,
            generation: self.generation,
        }]
    }

    /// Runs the current step. A destructive step first asks for a second
    /// confirmation. `prompt` is the shell's current state.
    pub(crate) fn run(&mut self, prompt: &PromptState) -> Vec<AssistEffect> {
        let AssistPhase::Steps {
            steps,
            current,
            stage,
            ..
        } = &mut self.phase
        else {
            return Vec::new();
        };
        let Some(step) = steps.get(*current) else {
            return Vec::new();
        };
        match *stage {
            StepStage::Ready if matches!(step.risk, CommandRisk::Destructive(_)) => {
                *stage = StepStage::ConfirmDestructive;
                Vec::new()
            }
            StepStage::Ready | StepStage::ConfirmDestructive => {
                *stage = StepStage::Running {
                    prompts_shown: prompt.prompts_shown,
                    commands_finished: prompt.commands_finished,
                };
                vec![AssistEffect::Run(step.command.clone())]
            }
            StepStage::Running { .. } | StepStage::Failed(_) => Vec::new(),
        }
    }

    /// Runs the current step even if it is destructive (the explicit
    /// "Run anyway" button).
    pub(crate) fn run_anyway(&mut self, prompt: &PromptState) -> Vec<AssistEffect> {
        if let AssistPhase::Steps { stage, .. } = &mut self.phase
            && *stage == StepStage::Ready
        {
            *stage = StepStage::ConfirmDestructive;
        }
        self.run(prompt)
    }

    /// Puts the current step at the prompt without running it; the card
    /// closes (the user takes over).
    pub(crate) fn insert(&mut self) -> Vec<AssistEffect> {
        match self.current_command() {
            Some(command) if self.step_is_offered() => {
                self.phase = AssistPhase::Idle;
                vec![AssistEffect::Insert(command)]
            }
            _ => Vec::new(),
        }
    }

    /// Copies the current step's command, or the informational answer.
    pub(crate) fn copy(&self) -> Vec<AssistEffect> {
        match &self.phase {
            AssistPhase::Info { text, .. } => vec![AssistEffect::Copy(text.clone())],
            _ => self
                .current_command()
                .map(AssistEffect::Copy)
                .into_iter()
                .collect(),
        }
    }

    /// Closes the card, cancelling a request in flight.
    pub(crate) fn dismiss(&mut self) -> Vec<AssistEffect> {
        self.close()
    }

    /// A key was pressed in the terminal while a card may be shown.
    pub(crate) fn key(&mut self, key: AssistKey, prompt: &PromptState) -> Vec<AssistEffect> {
        let pass = || vec![AssistEffect::PassKey];
        match (&self.phase, key) {
            (AssistPhase::Idle, _) => pass(),
            (AssistPhase::Thinking { .. }, AssistKey::Escape) => self.close(),
            (AssistPhase::NeedsAccess { .. }, AssistKey::Enter) => self.allow(false),
            (AssistPhase::NeedsAccess { .. }, AssistKey::Escape) => self.close(),
            // While a step runs, keys belong to the running program.
            (
                AssistPhase::Steps {
                    stage: StepStage::Running { .. },
                    ..
                },
                _,
            ) => pass(),
            (
                AssistPhase::Steps {
                    stage: StepStage::Failed(_),
                    ..
                },
                AssistKey::Enter | AssistKey::Escape,
            ) => self.close(),
            (AssistPhase::Steps { .. }, AssistKey::Enter) => self.run(prompt),
            (AssistPhase::Steps { .. }, AssistKey::Tab) => self.insert(),
            (AssistPhase::Steps { .. }, AssistKey::Escape) => self.close(),
            (
                AssistPhase::Info { .. } | AssistPhase::Error { .. },
                AssistKey::Enter | AssistKey::Escape,
            ) => self.close(),
            // Typing anything else closes the card and goes to the shell.
            _ => {
                let mut effects = self.close();
                effects.push(AssistEffect::PassKey);
                effects
            }
        }
    }

    /// The shell's prompt state changed: a running step may have finished.
    /// Returns whether the card changed.
    pub(crate) fn prompt_changed(&mut self, prompt: &PromptState) -> bool {
        let AssistPhase::Steps {
            steps,
            current,
            stage,
            ..
        } = &mut self.phase
        else {
            return false;
        };
        let StepStage::Running {
            prompts_shown: started_prompts,
            commands_finished: started_commands,
        } = *stage
        else {
            return false;
        };
        let back_at_prompt = prompt.prompts_shown > started_prompts
            && matches!(
                prompt.phase,
                PromptPhase::Input { .. } | PromptPhase::Prompt
            );
        if !back_at_prompt {
            return false;
        }
        // Without an end mark the exit status is unknown: not a failure.
        let exit = (prompt.commands_finished > started_commands)
            .then_some(prompt.last_exit_code)
            .flatten();
        match exit {
            Some(code) if code != 0 => *stage = StepStage::Failed(code),
            _ if *current + 1 < steps.len() => {
                *current += 1;
                *stage = StepStage::Ready;
            }
            _ => self.phase = AssistPhase::Idle,
        }
        true
    }

    /// Whether the current step waits for the user (not running, not after
    /// a failure).
    fn step_is_offered(&self) -> bool {
        matches!(
            self.phase,
            AssistPhase::Steps {
                stage: StepStage::Ready | StepStage::ConfirmDestructive,
                ..
            }
        )
    }

    fn current_command(&self) -> Option<String> {
        match &self.phase {
            AssistPhase::Steps { steps, current, .. } => {
                steps.get(*current).map(|step| step.command.clone())
            }
            _ => None,
        }
    }

    /// Closes the card; cancels the request in flight, if any.
    fn close(&mut self) -> Vec<AssistEffect> {
        let thinking = matches!(self.phase, AssistPhase::Thinking { .. });
        self.phase = AssistPhase::Idle;
        if thinking {
            self.generation += 1;
            vec![AssistEffect::Cancel]
        } else {
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::{CursorPosition, DestructiveReason};

    use super::*;

    fn step(command: &str) -> SuggestedStep {
        SuggestedStep {
            command: command.into(),
            explanation: String::new(),
            risk: cherry_git_domain::classify_risk(command),
        }
    }

    fn at_prompt(prompts_shown: u64, commands_finished: u64, exit: Option<i32>) -> PromptState {
        PromptState {
            phase: PromptPhase::Input {
                start: Some(CursorPosition { row: 0, column: 2 }),
            },
            prompts_shown,
            commands_finished,
            last_exit_code: exit,
        }
    }

    /// A flow showing `steps` for "do it".
    fn with_steps(commands: &[&str]) -> AssistFlow {
        let mut flow = AssistFlow::default();
        flow.start("do it");
        let steps = commands.iter().map(|command| step(command)).collect();
        assert!(flow.finished(
            1,
            Ok(AssistOutcome::Answered(AssistAnswer::Commands(steps)))
        ));
        flow
    }

    fn stage(flow: &AssistFlow) -> (usize, StepStage) {
        match flow.phase() {
            AssistPhase::Steps { current, stage, .. } => (*current, *stage),
            other => panic!("not showing steps: {other:?}"),
        }
    }

    #[test]
    fn starting_asks_the_agent_with_the_session_access() {
        let mut flow = AssistFlow::default();
        assert!(!flow.is_active());
        assert_eq!(
            flow.start("list branches"),
            vec![AssistEffect::Ask {
                request: "list branches".into(),
                access_granted: false,
                generation: 1,
            }]
        );
        assert_eq!(
            flow.phase(),
            &AssistPhase::Thinking {
                request: "list branches".into()
            }
        );
        assert!(flow.is_active());
    }

    #[test]
    fn a_new_request_replaces_one_in_flight() {
        let mut flow = AssistFlow::default();
        flow.start("first");
        let effects = flow.start("second");
        assert_eq!(effects[0], AssistEffect::Cancel);
        assert!(matches!(
            effects[1],
            AssistEffect::Ask { generation: 3, .. }
        ));
        // The first request's answer is ignored.
        assert!(!flow.finished(1, Ok(AssistOutcome::NoAnswer)));
        assert!(flow.finished(3, Ok(AssistOutcome::NoAnswer)));
    }

    #[test]
    fn answers_are_shown_and_remembered() {
        let mut flow = AssistFlow::default();
        flow.start("what is HEAD");
        flow.finished(
            1,
            Ok(AssistOutcome::Answered(AssistAnswer::Info(
                "The current commit.".into(),
            ))),
        );
        assert_eq!(
            flow.phase(),
            &AssistPhase::Info {
                request: "what is HEAD".into(),
                text: "The current commit.".into()
            }
        );
        assert_eq!(
            flow.previous(),
            Some(&AssistExchange {
                request: "what is HEAD".into(),
                answer: "The current commit.".into()
            })
        );
        assert_eq!(
            flow.copy(),
            vec![AssistEffect::Copy("The current commit.".into())]
        );
        // Results after the card closed are ignored.
        flow.dismiss();
        assert!(!flow.finished(1, Ok(AssistOutcome::NoAnswer)));
    }

    #[test]
    fn errors_are_shown_by_kind() {
        let cases: Vec<(Result<AssistOutcome, AgentError>, AssistErrorKind)> = vec![
            (Err(AgentError::NotInstalled), AssistErrorKind::NotInstalled),
            (Err(AgentError::TimedOut), AssistErrorKind::TimedOut),
            (
                Err(AgentError::Failed("auth".into())),
                AssistErrorKind::Failed("auth".into()),
            ),
            (
                Err(AgentError::Io(std::io::Error::other("pipe"))),
                AssistErrorKind::Failed("pipe".into()),
            ),
            (Ok(AssistOutcome::NoAnswer), AssistErrorKind::NoAnswer),
            (
                Ok(AssistOutcome::AccessDisabled),
                AssistErrorKind::AccessDisabled,
            ),
            (
                Ok(AssistOutcome::AccessUnsupported),
                AssistErrorKind::AccessUnsupported,
            ),
        ];
        for (result, kind) in cases {
            let mut flow = AssistFlow::default();
            flow.start("x");
            flow.finished(1, result);
            assert_eq!(
                flow.phase(),
                &AssistPhase::Error {
                    request: "x".into(),
                    kind
                }
            );
            assert_eq!(flow.key(AssistKey::Enter, &PromptState::default()), vec![]);
            assert!(!flow.is_active());
        }
    }

    #[test]
    fn cancelled_requests_close_the_card() {
        let mut flow = AssistFlow::default();
        flow.start("x");
        flow.finished(1, Err(AgentError::Cancelled));
        assert!(!flow.is_active());
    }

    #[test]
    fn escape_cancels_while_thinking_and_typing_goes_to_the_shell() {
        let mut flow = AssistFlow::default();
        flow.start("x");
        assert_eq!(
            flow.key(AssistKey::Escape, &PromptState::default()),
            vec![AssistEffect::Cancel]
        );
        flow.start("y");
        assert_eq!(
            flow.key(AssistKey::Other, &PromptState::default()),
            vec![AssistEffect::Cancel, AssistEffect::PassKey]
        );
        assert!(!flow.is_active());
        assert_eq!(
            flow.key(AssistKey::Enter, &PromptState::default()),
            vec![AssistEffect::PassKey]
        );
    }

    #[test]
    fn access_can_be_allowed_once_or_for_the_session() {
        let mut flow = AssistFlow::default();
        flow.start("read the makefile");
        flow.finished(1, Ok(AssistOutcome::AccessNeeded("needs Makefile".into())));
        assert_eq!(
            flow.phase(),
            &AssistPhase::NeedsAccess {
                request: "read the makefile".into(),
                reason: "needs Makefile".into()
            }
        );
        // Enter allows once.
        let effects = flow.key(AssistKey::Enter, &PromptState::default());
        assert_eq!(
            effects,
            vec![AssistEffect::Ask {
                request: "read the makefile".into(),
                access_granted: true,
                generation: 2,
            }]
        );
        // Once only: the next request asks without access.
        assert!(matches!(
            flow.start("again")[1],
            AssistEffect::Ask {
                access_granted: false,
                ..
            }
        ));

        flow.finished(4, Ok(AssistOutcome::AccessNeeded("why".into())));
        flow.allow(true);
        assert!(matches!(
            flow.start("later")[1],
            AssistEffect::Ask {
                access_granted: true,
                ..
            }
        ));
        // A new shell forgets it.
        flow.reset();
        assert!(matches!(
            flow.start("new shell")[0],
            AssistEffect::Ask {
                access_granted: false,
                ..
            }
        ));
        assert_eq!(flow.previous(), None);
    }

    #[test]
    fn access_requests_can_be_denied() {
        let mut flow = AssistFlow::default();
        flow.start("x");
        flow.finished(1, Ok(AssistOutcome::AccessNeeded("why".into())));
        assert_eq!(flow.key(AssistKey::Escape, &PromptState::default()), vec![]);
        assert!(!flow.is_active());
        assert_eq!(flow.allow(true), vec![]);
    }

    #[test]
    fn enter_runs_tab_inserts_and_copy_copies_the_current_step() {
        let mut flow = with_steps(&["git status"]);
        assert_eq!(flow.copy(), vec![AssistEffect::Copy("git status".into())]);
        assert_eq!(
            flow.key(AssistKey::Enter, &at_prompt(1, 0, None)),
            vec![AssistEffect::Run("git status".into())]
        );
        assert_eq!(
            stage(&flow),
            (
                0,
                StepStage::Running {
                    prompts_shown: 1,
                    commands_finished: 0
                }
            )
        );
        let mut flow = with_steps(&["git status"]);
        assert_eq!(
            flow.key(AssistKey::Tab, &PromptState::default()),
            vec![AssistEffect::Insert("git status".into())]
        );
        assert!(!flow.is_active());
    }

    #[test]
    fn destructive_steps_need_a_second_confirmation() {
        let mut flow = with_steps(&["git reset --hard"]);
        let AssistPhase::Steps { steps, .. } = flow.phase() else {
            panic!()
        };
        assert_eq!(
            steps[0].risk,
            CommandRisk::Destructive(DestructiveReason::DiscardsChanges)
        );
        assert_eq!(flow.key(AssistKey::Enter, &at_prompt(1, 0, None)), vec![]);
        assert_eq!(stage(&flow), (0, StepStage::ConfirmDestructive));
        assert_eq!(
            flow.key(AssistKey::Enter, &at_prompt(1, 0, None)),
            vec![AssistEffect::Run("git reset --hard".into())]
        );

        let mut flow = with_steps(&["git push --force"]);
        assert_eq!(
            flow.run_anyway(&at_prompt(1, 0, None)),
            vec![AssistEffect::Run("git push --force".into())]
        );
    }

    #[test]
    fn steps_run_one_at_a_time() {
        let mut flow = with_steps(&["git fetch", "git status"]);
        flow.run(&at_prompt(1, 0, None));
        // Output, but no new prompt yet.
        assert!(!flow.prompt_changed(&PromptState {
            phase: PromptPhase::Running,
            ..at_prompt(1, 0, None)
        }));
        // Keys go to the running program.
        assert_eq!(
            flow.key(AssistKey::Escape, &PromptState::default()),
            vec![AssistEffect::PassKey]
        );
        assert!(flow.prompt_changed(&at_prompt(2, 1, Some(0))));
        assert_eq!(stage(&flow), (1, StepStage::Ready));
        flow.run(&at_prompt(2, 1, Some(0)));
        assert!(flow.prompt_changed(&at_prompt(3, 2, Some(0))));
        // The last step closes the card.
        assert!(!flow.is_active());
    }

    #[test]
    fn a_failed_step_stops_the_sequence() {
        let mut flow = with_steps(&["git pull", "git push"]);
        flow.run(&at_prompt(1, 0, None));
        assert!(flow.prompt_changed(&at_prompt(2, 1, Some(128))));
        assert_eq!(stage(&flow), (0, StepStage::Failed(128)));
        assert_eq!(flow.run(&at_prompt(2, 1, None)), vec![]);
        assert_eq!(flow.insert(), vec![]);
        assert_eq!(flow.key(AssistKey::Enter, &PromptState::default()), vec![]);
        assert!(!flow.is_active());
    }

    #[test]
    fn unknown_exit_status_counts_as_finished() {
        // cmd reports no exit code.
        let mut flow = with_steps(&["dir", "cd .."]);
        flow.run(&at_prompt(1, 1, None));
        assert!(flow.prompt_changed(&at_prompt(2, 2, None)));
        assert_eq!(stage(&flow), (1, StepStage::Ready));
        // An old exit code (no new end mark) is not this step's.
        flow.run(&at_prompt(2, 2, Some(1)));
        assert!(flow.prompt_changed(&at_prompt(3, 2, Some(1))));
        assert!(!flow.is_active());
    }

    #[test]
    fn prompt_changes_without_a_running_step_do_nothing() {
        let mut flow = with_steps(&["ls"]);
        assert!(!flow.prompt_changed(&at_prompt(5, 5, Some(1))));
        assert_eq!(stage(&flow), (0, StepStage::Ready));
    }

    #[test]
    fn other_keys_close_the_card_and_reach_the_shell() {
        let mut flow = with_steps(&["ls"]);
        assert_eq!(
            flow.key(AssistKey::Other, &PromptState::default()),
            vec![AssistEffect::PassKey]
        );
        assert!(!flow.is_active());
        let mut flow = with_steps(&["ls"]);
        assert_eq!(flow.key(AssistKey::Escape, &PromptState::default()), vec![]);
        assert!(!flow.is_active());
    }

    #[test]
    fn actions_without_a_matching_card_do_nothing() {
        let mut flow = AssistFlow::default();
        assert_eq!(flow.run(&PromptState::default()), vec![]);
        assert_eq!(flow.run_anyway(&PromptState::default()), vec![]);
        assert_eq!(flow.insert(), vec![]);
        assert_eq!(flow.copy(), vec![]);
        assert_eq!(flow.dismiss(), vec![]);
        assert_eq!(flow.allow(false), vec![]);
        assert!(!flow.finished(0, Ok(AssistOutcome::NoAnswer)));
    }
}
