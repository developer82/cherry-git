//! Presentation state of the side agent (the inspector's chat): the
//! conversation, what is pinned to the next message, the request in
//! flight, and the proposed commands the user runs.
//!
//! [`ChatFlow`] is pure: user actions and results go in, and
//! [`ChatEffect`]s (what the controller must do: ask the agent, run a
//! command, save) come out. It lives on the UI thread inside the side
//! agent controller.
//!
//! Commands run one batch at a time: a single step, or "Run all" (the
//! steps of one answer in order, stopping at a failure and pausing at a
//! destructive step until the user confirms it). When a batch ends, its
//! results are added to the conversation and the agent is asked to
//! continue (unless the user stopped the batch).
//!
//! With auto-run on, every answer's steps start as "Run all" by
//! themselves, so the agent works on its own: it proposes, the commands
//! run, it sees the results and goes on, until it answers without commands.
//! Destructive steps still wait for "Run anyway", and after
//! [`MAX_AUTO_ROUNDS`] rounds without a message from the user the loop
//! pauses until the user continues it. Answers whose commands only read
//! (`git log`, `git diff`, …) run by themselves even with auto-run off.

use std::collections::{BTreeMap, BTreeSet};

use cherry_git_application::{AgentError, SideAgentOutcome};
use cherry_git_domain::{
    ChatAnswer, ChatRequest, ChatTranscript, ChatTurn, CommandResult, CommandRisk, ContextItem,
    is_read_only, needs_terminal,
};

/// Most automatic rounds (answers whose commands ran by themselves) after
/// one message from the user, before auto-run pauses.
pub(crate) const MAX_AUTO_ROUNDS: u32 = 20;

/// A proposed step: the index of the answer's turn and of the step in it.
pub(crate) type StepKey = (usize, usize);

/// How far a proposed step got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StepStatus {
    /// Not run.
    Idle,
    /// Destructive: waits for "Run anyway".
    Confirm,
    /// Waits for earlier steps of "Run all".
    Queued,
    /// Running in the background.
    Running,
    /// Sent to the terminal; waits for the shell's next prompt.
    InTerminal,
    /// Finished (successfully or not, or stopped).
    Done(CommandResult),
}

/// How the user wants a step run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunMode {
    /// In the background, output in the chat (default).
    Background,
    /// Typed into the terminal and run there.
    Terminal,
    /// Typed into the terminal, not run.
    Insert,
    /// Copied to the clipboard.
    Copy,
}

/// Why the last request gave no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChatFailure {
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
    /// The user stopped the request.
    Stopped,
}

/// What the conversation is doing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum ChatStatus {
    /// Waiting for the user.
    #[default]
    Idle,
    /// Waiting for the agent.
    Working,
    /// The last request gave no answer.
    Failed(ChatFailure),
    /// The agent asks to read repository files; its reason.
    AccessNeeded(String),
    /// Auto-run stopped after [`MAX_AUTO_ROUNDS`] rounds; the last
    /// answer's steps wait for the user.
    AutoPaused,
}

/// What the controller must do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ChatEffect {
    /// Ask the agent (on a worker); report with [`ChatFlow::finished`].
    Ask {
        /// What to ask.
        request: ChatRequest,
        /// The conversation before this request.
        transcript: ChatTranscript,
        /// Items pinned to the request.
        context: Vec<ContextItem>,
        /// Whether reading files is allowed.
        access_granted: bool,
        /// Whether proposed commands run by themselves.
        auto_run: bool,
        /// Identifies the request.
        generation: u64,
    },
    /// Stop the request in flight.
    CancelAsk,
    /// Run `command` in the background; report with
    /// [`ChatFlow::step_finished`].
    RunBackground {
        /// The step.
        key: StepKey,
        /// The command line.
        command: String,
    },
    /// Stop the background command.
    StopRun,
    /// Run `command` in the terminal; report with
    /// [`ChatFlow::step_finished`] when the shell's next prompt appears.
    RunInTerminal {
        /// The step.
        key: StepKey,
        /// The command line.
        command: String,
    },
    /// Type `command` into the terminal without running it.
    InsertInTerminal(String),
    /// Copy text to the clipboard.
    Copy(String),
    /// Save the conversation.
    Save,
    /// Reload the repository (commands may have changed it).
    Reload,
}

/// A batch of steps being run.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Batch {
    /// Steps still to run, in order (the running one is not included).
    queue: Vec<StepKey>,
    /// Results so far.
    results: Vec<CommandResult>,
    /// The step running now (or waiting for confirmation).
    current: Option<StepKey>,
    /// The user asked to run in the terminal.
    terminal: bool,
}

/// The side agent's state; see the module documentation.
#[derive(Debug, Default)]
pub(crate) struct ChatFlow {
    transcript: ChatTranscript,
    context: Vec<ContextItem>,
    status: ChatStatus,
    generation: u64,
    /// The user allowed reading files for this conversation.
    access_granted: bool,
    /// The last request (for retrying and after allowing access).
    last_request: Option<(ChatRequest, ChatTranscript)>,
    steps: BTreeMap<StepKey, StepStatus>,
    expanded: BTreeSet<StepKey>,
    batch: Option<Batch>,
    /// Proposed commands run by themselves.
    auto_run: bool,
    /// Automatic rounds since the user's last message.
    auto_rounds: u32,
}

impl ChatFlow {
    /// A flow showing a saved conversation.
    pub(crate) fn restore(transcript: ChatTranscript, context: Vec<ContextItem>) -> Self {
        let mut flow = Self {
            transcript,
            context,
            ..Self::default()
        };
        flow.restore_steps();
        flow
    }

    /// The conversation.
    pub(crate) fn transcript(&self) -> &ChatTranscript {
        &self.transcript
    }

    /// Items pinned to the next message.
    pub(crate) fn context(&self) -> &[ContextItem] {
        &self.context
    }

    /// What the conversation is doing.
    pub(crate) fn status(&self) -> &ChatStatus {
        &self.status
    }

    /// The status of step `key`.
    pub(crate) fn step_status(&self, key: StepKey) -> StepStatus {
        self.steps.get(&key).cloned().unwrap_or(StepStatus::Idle)
    }

    /// Whether the output of step `key` is shown.
    pub(crate) fn is_expanded(&self, key: StepKey) -> bool {
        self.expanded.contains(&key)
    }

    /// Whether the agent is answering.
    pub(crate) fn is_asking(&self) -> bool {
        self.status == ChatStatus::Working
    }

    /// Whether commands are running (or a "Run all" waits for a
    /// confirmation).
    pub(crate) fn is_running(&self) -> bool {
        self.batch.is_some()
    }

    /// Whether new messages and runs must wait.
    pub(crate) fn is_busy(&self) -> bool {
        self.is_asking() || self.is_running()
    }

    /// The step running in the background, if any.
    pub(crate) fn running_step(&self) -> Option<StepKey> {
        self.steps
            .iter()
            .find(|(_, status)| **status == StepStatus::Running)
            .map(|(key, _)| *key)
    }

    /// The user sends `text` (with the pinned items).
    pub(crate) fn send(&mut self, text: &str) -> Vec<ChatEffect> {
        let text = text.trim();
        if text.is_empty() || self.is_busy() {
            return Vec::new();
        }
        self.auto_rounds = 0;
        if self.status == ChatStatus::AutoPaused {
            self.status = ChatStatus::Idle;
        }
        let before = self.transcript.clone();
        self.transcript.push(ChatTurn::User {
            text: text.to_owned(),
            context: self.context.iter().map(ContextItem::prompt_label).collect(),
        });
        let mut effects = self.ask(ChatRequest::Message(text.to_owned()), before);
        effects.push(ChatEffect::Save);
        effects
    }

    fn ask(&mut self, request: ChatRequest, transcript: ChatTranscript) -> Vec<ChatEffect> {
        self.generation += 1;
        self.status = ChatStatus::Working;
        self.last_request = Some((request.clone(), transcript.clone()));
        vec![ChatEffect::Ask {
            request,
            transcript,
            context: self.context.clone(),
            access_granted: self.access_granted,
            auto_run: self.auto_run,
            generation: self.generation,
        }]
    }

    /// This flow with auto-run set, without starting anything (a restored
    /// conversation's old steps do not run by themselves).
    pub(crate) fn with_auto_run(mut self, enabled: bool) -> Self {
        self.auto_run = enabled;
        self
    }

    /// Whether proposed commands run by themselves.
    pub(crate) fn auto_run(&self) -> bool {
        self.auto_run
    }

    /// Turns auto-run on or off. Turned on while the last answer's steps
    /// wait, they start; turned off, a running batch finishes its current
    /// step and the next answers wait for the user.
    pub(crate) fn set_auto_run(&mut self, enabled: bool) -> Vec<ChatEffect> {
        self.auto_run = enabled;
        if !enabled {
            if let Some(batch) = &mut self.batch {
                for key in batch.queue.drain(..) {
                    self.steps.insert(key, StepStatus::Idle);
                }
            }
            if self.status == ChatStatus::AutoPaused {
                self.status = ChatStatus::Idle;
            }
            return Vec::new();
        }
        self.resume_auto()
    }

    /// Continues auto-run on the last answer's steps (after a pause, or when
    /// auto-run is turned on).
    pub(crate) fn resume_auto(&mut self) -> Vec<ChatEffect> {
        if !self.auto_run || self.is_busy() {
            return Vec::new();
        }
        if self.status == ChatStatus::AutoPaused {
            self.status = ChatStatus::Idle;
        }
        self.auto_rounds = 0;
        match self.transcript.turns().len().checked_sub(1) {
            Some(last) if matches!(self.transcript.turns()[last], ChatTurn::Agent(_)) => {
                self.run_all(last)
            }
            _ => Vec::new(),
        }
    }

    /// The request `generation` finished with `result`.
    pub(crate) fn finished(
        &mut self,
        generation: u64,
        result: Result<SideAgentOutcome, AgentError>,
    ) -> Vec<ChatEffect> {
        if generation != self.generation || self.status != ChatStatus::Working {
            return Vec::new();
        }
        self.status = match result {
            Ok(SideAgentOutcome::Answered(answer)) => {
                let turn = self.transcript.turns().len();
                let has_steps = !answer.steps.is_empty();
                // Commands that only read run by themselves even without
                // auto-run: looking is always safe.
                let read_only =
                    has_steps && answer.steps.iter().all(|step| is_read_only(&step.command));
                self.add_answer(answer);
                let mut effects = vec![ChatEffect::Save];
                if (self.auto_run || read_only) && has_steps {
                    if self.auto_rounds >= MAX_AUTO_ROUNDS {
                        self.status = ChatStatus::AutoPaused;
                    } else {
                        self.auto_rounds += 1;
                        effects.extend(self.run_all(turn));
                    }
                }
                return effects;
            }
            Ok(SideAgentOutcome::AccessNeeded(reason)) => ChatStatus::AccessNeeded(reason),
            Ok(SideAgentOutcome::AccessDisabled) => ChatStatus::Failed(ChatFailure::AccessDisabled),
            Ok(SideAgentOutcome::AccessUnsupported) => {
                ChatStatus::Failed(ChatFailure::AccessUnsupported)
            }
            Ok(SideAgentOutcome::NoAnswer) => ChatStatus::Failed(ChatFailure::NoAnswer),
            Err(AgentError::NotInstalled) => ChatStatus::Failed(ChatFailure::NotInstalled),
            Err(AgentError::TimedOut) => ChatStatus::Failed(ChatFailure::TimedOut),
            Err(AgentError::Cancelled) => ChatStatus::Failed(ChatFailure::Stopped),
            Err(AgentError::Failed(line)) => ChatStatus::Failed(ChatFailure::Failed(line)),
            Err(AgentError::Io(error)) => {
                ChatStatus::Failed(ChatFailure::Failed(error.to_string()))
            }
        };
        Vec::new()
    }

    fn add_answer(&mut self, answer: ChatAnswer) {
        let turn = self.transcript.turns().len();
        for index in 0..answer.steps.len() {
            self.steps.insert((turn, index), StepStatus::Idle);
        }
        self.transcript.push(ChatTurn::Agent(answer));
        self.status = ChatStatus::Idle;
    }

    /// Stops the request in flight or the running commands.
    pub(crate) fn stop(&mut self) -> Vec<ChatEffect> {
        if self.is_asking() {
            self.generation += 1;
            self.status = ChatStatus::Failed(ChatFailure::Stopped);
            return vec![ChatEffect::CancelAsk];
        }
        let Some(batch) = &mut self.batch else {
            return Vec::new();
        };
        // Later steps are not run.
        for key in batch.queue.drain(..) {
            self.steps.insert(key, StepStatus::Idle);
        }
        match batch.current {
            Some(key) if self.steps.get(&key) == Some(&StepStatus::Running) => {
                vec![ChatEffect::StopRun]
            }
            _ => self.end_batch(false),
        }
    }

    /// Asks the last request again (after an error).
    pub(crate) fn retry(&mut self) -> Vec<ChatEffect> {
        match (&self.status, self.last_request.clone()) {
            (ChatStatus::Failed(_), Some((request, transcript))) if !self.is_running() => {
                self.ask(request, transcript)
            }
            _ => Vec::new(),
        }
    }

    /// The user allows reading files, once or for the whole conversation.
    pub(crate) fn allow_access(&mut self, for_conversation: bool) -> Vec<ChatEffect> {
        let (ChatStatus::AccessNeeded(_), Some((request, transcript))) =
            (&self.status, self.last_request.clone())
        else {
            return Vec::new();
        };
        if for_conversation {
            self.access_granted = true;
        }
        let mut effects = self.ask(request, transcript);
        if let Some(ChatEffect::Ask { access_granted, .. }) = effects.first_mut() {
            *access_granted = true;
        }
        effects
    }

    /// The user refuses file access.
    pub(crate) fn deny_access(&mut self) {
        if matches!(self.status, ChatStatus::AccessNeeded(_)) {
            self.status = ChatStatus::Idle;
        }
    }

    /// Clears an error shown under the conversation.
    pub(crate) fn dismiss_error(&mut self) {
        if matches!(self.status, ChatStatus::Failed(_) | ChatStatus::AutoPaused) {
            self.status = ChatStatus::Idle;
        }
    }

    /// Starts a new conversation (stopping what runs). Pinned items stay.
    pub(crate) fn new_chat(&mut self) -> Vec<ChatEffect> {
        let mut effects = Vec::new();
        if self.is_asking() {
            effects.push(ChatEffect::CancelAsk);
        }
        if self.running_step().is_some() {
            effects.push(ChatEffect::StopRun);
        }
        let context = std::mem::take(&mut self.context);
        let generation = self.generation + 1;
        *self = Self {
            context,
            generation,
            auto_run: self.auto_run,
            ..Self::default()
        };
        effects.push(ChatEffect::Save);
        effects
    }

    /// Shows a saved conversation instead of this one: the request and
    /// command in flight are stopped, late answers to them are ignored,
    /// and no old step starts again. Auto-run stays as it is.
    pub(crate) fn resume(
        &mut self,
        transcript: ChatTranscript,
        context: Vec<ContextItem>,
    ) -> Vec<ChatEffect> {
        let mut effects = Vec::new();
        if self.is_asking() {
            effects.push(ChatEffect::CancelAsk);
        }
        if self.running_step().is_some() {
            effects.push(ChatEffect::StopRun);
        }
        let generation = self.generation + 1;
        let auto_run = self.auto_run;
        *self = Self {
            generation,
            auto_run,
            ..Self::restore(transcript, context)
        };
        effects
    }

    /// What the user wrote in turn `turn`; `None` when that turn is not a
    /// message of the user.
    pub(crate) fn user_text(&self, turn: usize) -> Option<&str> {
        match self.transcript.turns().get(turn)? {
            ChatTurn::User { text, .. } => Some(text),
            _ => None,
        }
    }

    /// Continues as a new conversation holding what was said before turn
    /// `turn` (see [`Self::resume`]). Pinned items stay.
    pub(crate) fn branch(&mut self, turn: usize) -> Vec<ChatEffect> {
        let mut effects = self.resume(self.transcript.before(turn), self.context.clone());
        effects.push(ChatEffect::Save);
        effects
    }

    /// Pins `items` (those not pinned yet) to the next messages.
    pub(crate) fn add_context(&mut self, items: Vec<ContextItem>) -> Vec<ChatEffect> {
        let before = self.context.len();
        for item in items {
            if !self.context.contains(&item) {
                self.context.push(item);
            }
        }
        if self.context.len() == before {
            Vec::new()
        } else {
            vec![ChatEffect::Save]
        }
    }

    /// Pins exactly `items` (unpinning the others).
    pub(crate) fn replace_context(&mut self, items: Vec<ContextItem>) -> Vec<ChatEffect> {
        let mut context: Vec<ContextItem> = Vec::with_capacity(items.len());
        for item in items {
            if !context.contains(&item) {
                context.push(item);
            }
        }
        if context == self.context {
            return Vec::new();
        }
        self.context = context;
        vec![ChatEffect::Save]
    }

    /// Unpins item `index`.
    pub(crate) fn remove_context(&mut self, index: usize) -> Vec<ChatEffect> {
        if index < self.context.len() {
            self.context.remove(index);
            vec![ChatEffect::Save]
        } else {
            Vec::new()
        }
    }

    /// Shows or hides the output of step `key`.
    pub(crate) fn toggle_output(&mut self, key: StepKey) {
        if !self.expanded.remove(&key) {
            self.expanded.insert(key);
        }
    }

    fn command(&self, (turn, index): StepKey) -> Option<(String, CommandRisk)> {
        match self.transcript.turns().get(turn)? {
            ChatTurn::Agent(answer) => answer
                .steps
                .get(index)
                .map(|step| (step.command.clone(), step.risk)),
            _ => None,
        }
    }

    /// The user runs step `key` with `mode`.
    pub(crate) fn run_step(&mut self, key: StepKey, mode: RunMode) -> Vec<ChatEffect> {
        let Some((command, risk)) = self.command(key) else {
            return Vec::new();
        };
        match mode {
            RunMode::Copy => return vec![ChatEffect::Copy(command)],
            RunMode::Insert => return vec![ChatEffect::InsertInTerminal(command)],
            RunMode::Background | RunMode::Terminal => {}
        }
        if self.is_busy() {
            return Vec::new();
        }
        let terminal = mode == RunMode::Terminal;
        self.batch = Some(Batch {
            queue: Vec::new(),
            results: Vec::new(),
            current: Some(key),
            terminal,
        });
        if matches!(risk, CommandRisk::Destructive(_)) {
            self.steps.insert(key, StepStatus::Confirm);
            return Vec::new();
        }
        self.start(key, &command, terminal || needs_terminal(&command))
    }

    /// The user confirms destructive step `key` ("Run anyway").
    pub(crate) fn run_anyway(&mut self, key: StepKey) -> Vec<ChatEffect> {
        if self.steps.get(&key) != Some(&StepStatus::Confirm) {
            return Vec::new();
        }
        let Some((command, _)) = self.command(key) else {
            return Vec::new();
        };
        let batch = self.batch.get_or_insert(Batch {
            queue: Vec::new(),
            results: Vec::new(),
            current: Some(key),
            terminal: false,
        });
        let terminal = batch.terminal || needs_terminal(&command);
        self.start(key, &command, terminal)
    }

    /// The user declines destructive step `key`.
    pub(crate) fn cancel_confirm(&mut self, key: StepKey) -> Vec<ChatEffect> {
        if self.steps.get(&key) != Some(&StepStatus::Confirm) {
            return Vec::new();
        }
        self.steps.insert(key, StepStatus::Idle);
        if let Some(batch) = &mut self.batch {
            for queued in batch.queue.drain(..) {
                self.steps.insert(queued, StepStatus::Idle);
            }
        }
        self.end_batch(true)
    }

    /// The user runs every step of the answer in turn `turn` that has not
    /// succeeded, in order.
    pub(crate) fn run_all(&mut self, turn: usize) -> Vec<ChatEffect> {
        if self.is_busy() {
            return Vec::new();
        }
        let Some(ChatTurn::Agent(answer)) = self.transcript.turns().get(turn) else {
            return Vec::new();
        };
        let mut queue: Vec<StepKey> = (0..answer.steps.len())
            .map(|index| (turn, index))
            .filter(|key| {
                !matches!(self.steps.get(key), Some(StepStatus::Done(result)) if result.succeeded())
            })
            .collect();
        if queue.is_empty() {
            return Vec::new();
        }
        for key in &queue {
            self.steps.insert(*key, StepStatus::Queued);
        }
        let first = queue.remove(0);
        self.batch = Some(Batch {
            queue,
            results: Vec::new(),
            current: Some(first),
            terminal: false,
        });
        self.start_or_confirm(first)
    }

    fn start_or_confirm(&mut self, key: StepKey) -> Vec<ChatEffect> {
        let Some((command, risk)) = self.command(key) else {
            return self.end_batch(true);
        };
        if let Some(batch) = &mut self.batch {
            batch.current = Some(key);
        }
        if matches!(risk, CommandRisk::Destructive(_)) {
            self.steps.insert(key, StepStatus::Confirm);
            return Vec::new();
        }
        self.start(key, &command, needs_terminal(&command))
    }

    fn start(&mut self, key: StepKey, command: &str, in_terminal: bool) -> Vec<ChatEffect> {
        let command = command.to_owned();
        if in_terminal {
            self.steps.insert(key, StepStatus::InTerminal);
            vec![ChatEffect::RunInTerminal { key, command }]
        } else {
            self.steps.insert(key, StepStatus::Running);
            self.expanded.insert(key);
            vec![ChatEffect::RunBackground { key, command }]
        }
    }

    /// Step `key` finished with `result`.
    pub(crate) fn step_finished(&mut self, key: StepKey, result: CommandResult) -> Vec<ChatEffect> {
        if !matches!(
            self.steps.get(&key),
            Some(StepStatus::Running | StepStatus::InTerminal)
        ) {
            return Vec::new();
        }
        let failed = !result.succeeded();
        let stopped = result.stopped;
        // Output of successful steps folds away; failures stay open.
        if !failed {
            self.expanded.remove(&key);
        }
        self.steps.insert(key, StepStatus::Done(result.clone()));
        let Some(batch) = &mut self.batch else {
            return Vec::new();
        };
        batch.results.push(result);
        batch.current = None;
        // An unknown exit code (terminal without integration) does not stop
        // the sequence.
        let blocking = stopped || (failed && result_code_known(&batch.results));
        if blocking {
            for queued in batch.queue.drain(..) {
                self.steps.insert(queued, StepStatus::Idle);
            }
            return self.end_batch(!stopped);
        }
        if batch.queue.is_empty() {
            return self.end_batch(true);
        }
        let next = batch.queue.remove(0);
        self.start_or_confirm(next)
    }

    /// Ends the batch: its results join the conversation, and the agent is
    /// asked to continue when `continue_after` is set.
    fn end_batch(&mut self, continue_after: bool) -> Vec<ChatEffect> {
        let Some(batch) = self.batch.take() else {
            return Vec::new();
        };
        if batch.results.is_empty() {
            return Vec::new();
        }
        self.transcript.push(ChatTurn::Results(batch.results));
        let mut effects = vec![ChatEffect::Reload];
        if continue_after && !self.is_asking() {
            let transcript = self.transcript.clone();
            effects.extend(self.ask(ChatRequest::Continue, transcript));
        }
        effects.push(ChatEffect::Save);
        effects
    }

    /// Works out the status of each step from the results recorded after
    /// its answer (for a restored conversation).
    fn restore_steps(&mut self) {
        let turns = self.transcript.turns();
        for (turn, entry) in turns.iter().enumerate() {
            let ChatTurn::Agent(answer) = entry else {
                continue;
            };
            let mut results: Vec<&CommandResult> = turns[turn + 1..]
                .iter()
                .take_while(|later| !matches!(later, ChatTurn::Agent(_) | ChatTurn::User { .. }))
                .flat_map(|later| match later {
                    ChatTurn::Results(results) => results.iter().collect(),
                    _ => Vec::new(),
                })
                .collect();
            for (index, step) in answer.steps.iter().enumerate() {
                let status = results
                    .iter()
                    .position(|result| result.command == step.command)
                    .map_or(StepStatus::Idle, |found| {
                        StepStatus::Done(results.remove(found).clone())
                    });
                self.steps.insert((turn, index), status);
            }
        }
    }
}

/// Whether the latest result has a known exit code.
fn result_code_known(results: &[CommandResult]) -> bool {
    results
        .last()
        .is_some_and(|result| result.exit_code.is_some())
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::{SuggestedStep, classify_risk};

    use super::*;

    fn step(command: &str) -> SuggestedStep {
        SuggestedStep {
            command: command.into(),
            explanation: String::new(),
            risk: classify_risk(command),
        }
    }

    fn answer(commands: &[&str]) -> SideAgentOutcome {
        SideAgentOutcome::Answered(ChatAnswer {
            text: "ok".into(),
            steps: commands.iter().map(|command| step(command)).collect(),
            suggestions: vec!["Next".into()],
            needs_access: None,
        })
    }

    fn result(command: &str, exit_code: Option<i32>) -> CommandResult {
        CommandResult {
            command: command.into(),
            exit_code,
            output: String::new(),
            stopped: false,
        }
    }

    fn generation(effects: &[ChatEffect]) -> u64 {
        effects
            .iter()
            .find_map(|effect| match effect {
                ChatEffect::Ask { generation, .. } => Some(*generation),
                _ => None,
            })
            .expect("an Ask effect")
    }

    /// A flow that asked "hi" and got `commands` back (answer in turn 1).
    fn answered(commands: &[&str]) -> ChatFlow {
        let mut flow = ChatFlow::default();
        let effects = flow.send("hi");
        flow.finished(generation(&effects), Ok(answer(commands)));
        flow
    }

    #[test]
    fn sending_asks_with_context_and_saves() {
        let mut flow = ChatFlow::default();
        flow.add_context(vec![ContextItem::WorkingTree]);
        assert!(flow.send("   ").is_empty());
        let effects = flow.send(" Explain ");
        let [
            ChatEffect::Ask {
                request,
                transcript,
                context,
                access_granted,
                generation,
                ..
            },
            ChatEffect::Save,
        ] = effects.as_slice()
        else {
            panic!("unexpected {effects:?}");
        };
        assert_eq!(request, &ChatRequest::Message("Explain".into()));
        assert!(transcript.is_empty());
        assert_eq!(context, &[ContextItem::WorkingTree]);
        assert!(!access_granted);
        assert_eq!(*generation, 1);
        assert!(flow.is_asking());
        assert!(flow.send("again").is_empty(), "busy");
        assert_eq!(
            flow.transcript().turns()[0],
            ChatTurn::User {
                text: "Explain".into(),
                context: vec!["uncommitted changes".into()],
            }
        );
    }

    #[test]
    fn branching_keeps_earlier_turns_and_stops_the_request() {
        let mut flow = answered(&["git pull"]);
        flow.add_context(vec![ContextItem::WorkingTree]);
        let late = generation(&flow.send("second"));
        assert_eq!(flow.user_text(0), Some("hi"));
        assert_eq!(flow.user_text(1), None, "an answer");
        assert_eq!(flow.user_text(2), Some("second"));
        assert_eq!(flow.user_text(3), None);

        assert_eq!(flow.branch(2), [ChatEffect::CancelAsk, ChatEffect::Save]);
        assert_eq!(flow.transcript().turns().len(), 2);
        assert_eq!(flow.context(), [ContextItem::WorkingTree]);
        assert_eq!(flow.status(), &ChatStatus::Idle);
        assert!(
            flow.finished(late, Ok(answer(&[]))).is_empty(),
            "late answer"
        );
    }

    #[test]
    fn answers_add_idle_steps_and_stale_results_are_ignored() {
        let mut flow = ChatFlow::default();
        let first = generation(&flow.send("hi"));
        assert!(flow.finished(first + 1, Ok(answer(&[]))).is_empty());
        assert_eq!(
            flow.finished(first, Ok(answer(&["git pull"]))),
            [ChatEffect::Save]
        );
        assert_eq!(flow.status(), &ChatStatus::Idle);
        assert_eq!(flow.step_status((1, 0)), StepStatus::Idle);
        assert!(
            flow.finished(first, Ok(answer(&[]))).is_empty(),
            "not working"
        );
    }

    #[test]
    fn failures_are_shown_and_can_be_retried() {
        let cases = [
            (Err(AgentError::NotInstalled), ChatFailure::NotInstalled),
            (Err(AgentError::TimedOut), ChatFailure::TimedOut),
            (Err(AgentError::Cancelled), ChatFailure::Stopped),
            (
                Err(AgentError::Failed("x".into())),
                ChatFailure::Failed("x".into()),
            ),
            (
                Err(AgentError::Io(std::io::Error::other("io"))),
                ChatFailure::Failed("io".into()),
            ),
            (Ok(SideAgentOutcome::NoAnswer), ChatFailure::NoAnswer),
            (
                Ok(SideAgentOutcome::AccessDisabled),
                ChatFailure::AccessDisabled,
            ),
            (
                Ok(SideAgentOutcome::AccessUnsupported),
                ChatFailure::AccessUnsupported,
            ),
        ];
        for (outcome, failure) in cases {
            let mut flow = ChatFlow::default();
            let asked = generation(&flow.send("hi"));
            flow.finished(asked, outcome);
            assert_eq!(flow.status(), &ChatStatus::Failed(failure));
            let retried = flow.retry();
            assert_eq!(generation(&retried), asked + 1);
            let ChatEffect::Ask {
                request,
                transcript,
                ..
            } = &retried[0]
            else {
                panic!("expected Ask");
            };
            assert_eq!(request, &ChatRequest::Message("hi".into()));
            assert!(transcript.is_empty());
            flow.finished(asked + 1, Ok(SideAgentOutcome::NoAnswer));
            flow.dismiss_error();
            assert_eq!(flow.status(), &ChatStatus::Idle);
        }
        assert!(ChatFlow::default().retry().is_empty());
    }

    #[test]
    fn stopping_a_request_ignores_its_result() {
        let mut flow = ChatFlow::default();
        let asked = generation(&flow.send("hi"));
        assert_eq!(flow.stop(), [ChatEffect::CancelAsk]);
        assert_eq!(flow.status(), &ChatStatus::Failed(ChatFailure::Stopped));
        assert!(flow.finished(asked, Ok(answer(&[]))).is_empty());
        assert!(ChatFlow::default().stop().is_empty());
    }

    #[test]
    fn access_can_be_allowed_once_or_for_the_conversation() {
        let mut flow = ChatFlow::default();
        let asked = generation(&flow.send("read it"));
        flow.finished(asked, Ok(SideAgentOutcome::AccessNeeded("why".into())));
        assert_eq!(flow.status(), &ChatStatus::AccessNeeded("why".into()));
        let once = flow.allow_access(false);
        assert!(matches!(
            once[0],
            ChatEffect::Ask {
                access_granted: true,
                ..
            }
        ));
        flow.finished(
            generation(&once),
            Ok(SideAgentOutcome::AccessNeeded("x".into())),
        );
        flow.deny_access();
        assert_eq!(flow.status(), &ChatStatus::Idle);
        assert!(flow.allow_access(true).is_empty(), "nothing asked");

        let asked = generation(&flow.send("again"));
        flow.finished(asked, Ok(SideAgentOutcome::AccessNeeded("y".into())));
        let always = flow.allow_access(true);
        flow.finished(generation(&always), Ok(answer(&[])));
        let next = flow.send("more");
        assert!(matches!(
            next[0],
            ChatEffect::Ask {
                access_granted: true,
                ..
            }
        ));
    }

    #[test]
    fn context_is_pinned_once_and_removed() {
        let mut flow = ChatFlow::default();
        assert_eq!(
            flow.add_context(vec![ContextItem::WorkingTree, ContextItem::WorkingTree]),
            [ChatEffect::Save]
        );
        assert!(flow.add_context(vec![ContextItem::WorkingTree]).is_empty());
        flow.add_context(vec![ContextItem::Conflicts]);
        assert_eq!(flow.remove_context(0), [ChatEffect::Save]);
        assert!(flow.remove_context(5).is_empty());
        assert_eq!(flow.context(), &[ContextItem::Conflicts]);
    }

    #[test]
    fn a_step_runs_in_the_background_then_the_agent_continues() {
        let mut flow = answered(&["git fetch"]);
        assert_eq!(
            flow.run_step((1, 0), RunMode::Background),
            [ChatEffect::RunBackground {
                key: (1, 0),
                command: "git fetch".into()
            }]
        );
        assert!(flow.is_running());
        assert_eq!(flow.running_step(), Some((1, 0)));
        assert!(flow.is_expanded((1, 0)));
        assert!(flow.send("wait").is_empty(), "busy while running");
        let effects = flow.step_finished((1, 0), result("git fetch", Some(0)));
        assert_eq!(effects[0], ChatEffect::Reload);
        let ChatEffect::Ask {
            request,
            transcript,
            ..
        } = &effects[1]
        else {
            panic!("expected Ask");
        };
        assert_eq!(request, &ChatRequest::Continue);
        assert!(matches!(
            transcript.turns().last(),
            Some(ChatTurn::Results(_))
        ));
        assert_eq!(effects[2], ChatEffect::Save);
        assert!(!flow.is_expanded((1, 0)), "successful output folds");
        assert!(matches!(flow.step_status((1, 0)), StepStatus::Done(_)));
        assert!(flow.step_finished((1, 0), result("x", Some(0))).is_empty());
    }

    #[test]
    fn copy_insert_and_terminal_modes() {
        let mut flow = answered(&["git pull", "git commit"]);
        assert_eq!(
            flow.run_step((1, 0), RunMode::Copy),
            [ChatEffect::Copy("git pull".into())]
        );
        assert_eq!(
            flow.run_step((1, 0), RunMode::Insert),
            [ChatEffect::InsertInTerminal("git pull".into())]
        );
        // `git commit` without a message needs an editor: terminal.
        assert_eq!(
            flow.run_step((1, 1), RunMode::Background),
            [ChatEffect::RunInTerminal {
                key: (1, 1),
                command: "git commit".into()
            }]
        );
        assert_eq!(flow.step_status((1, 1)), StepStatus::InTerminal);
        flow.step_finished((1, 1), result("git commit", None));
        let mut terminal = answered(&["git pull"]);
        assert!(matches!(
            terminal.run_step((1, 0), RunMode::Terminal)[0],
            ChatEffect::RunInTerminal { .. }
        ));
        assert!(flow.run_step((9, 0), RunMode::Copy).is_empty());
        assert!(flow.run_step((0, 0), RunMode::Copy).is_empty(), "user turn");
    }

    #[test]
    fn destructive_steps_need_confirmation() {
        let mut flow = answered(&["git reset --hard"]);
        assert!(flow.run_step((1, 0), RunMode::Background).is_empty());
        assert_eq!(flow.step_status((1, 0)), StepStatus::Confirm);
        assert!(flow.run_anyway((1, 1)).is_empty());
        assert!(matches!(
            flow.run_anyway((1, 0))[0],
            ChatEffect::RunBackground { .. }
        ));
        let mut declined = answered(&["git reset --hard"]);
        declined.run_step((1, 0), RunMode::Background);
        assert!(declined.cancel_confirm((1, 0)).is_empty(), "nothing ran");
        assert_eq!(declined.step_status((1, 0)), StepStatus::Idle);
        assert!(!declined.is_running());
        assert!(declined.cancel_confirm((1, 0)).is_empty());
        // Confirmed after the batch was cleared.
        let mut later = answered(&["git reset --hard"]);
        later.run_step((1, 0), RunMode::Background);
        later.batch = None;
        assert!(matches!(
            later.run_anyway((1, 0))[0],
            ChatEffect::RunBackground { .. }
        ));
    }

    #[test]
    fn run_all_runs_in_order_and_stops_at_failure() {
        let mut flow = answered(&["git fetch", "git merge", "git push"]);
        let first = flow.run_all(1);
        assert!(matches!(
            &first[0],
            ChatEffect::RunBackground { key: (1, 0), .. }
        ));
        assert_eq!(flow.step_status((1, 1)), StepStatus::Queued);
        let second = flow.step_finished((1, 0), result("git fetch", Some(0)));
        assert!(matches!(
            &second[0],
            ChatEffect::RunBackground { key: (1, 1), .. }
        ));
        let failed = flow.step_finished((1, 1), result("git merge", Some(1)));
        assert_eq!(failed[0], ChatEffect::Reload);
        assert!(matches!(failed[1], ChatEffect::Ask { .. }));
        assert_eq!(flow.step_status((1, 2)), StepStatus::Idle);
        assert!(flow.is_expanded((1, 1)), "failure output stays open");
        let ChatTurn::Results(results) = &flow.transcript().turns()[2] else {
            panic!("expected results");
        };
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn run_all_pauses_at_destructive_steps_and_skips_done_ones() {
        let mut flow = answered(&["git status", "git push --force", "git log"]);
        flow.run_step((1, 0), RunMode::Background);
        let continued = flow.step_finished((1, 0), result("git status", Some(0)));
        flow.finished(generation(&continued), Ok(answer(&[])));
        let effects = flow.run_all(1);
        assert!(effects.is_empty(), "waits for confirmation");
        assert_eq!(flow.step_status((1, 1)), StepStatus::Confirm);
        let run = flow.run_anyway((1, 1));
        assert!(matches!(
            &run[0],
            ChatEffect::RunBackground { key: (1, 1), .. }
        ));
        let next = flow.step_finished((1, 1), result("git push --force", Some(0)));
        assert!(matches!(
            &next[0],
            ChatEffect::RunBackground { key: (1, 2), .. }
        ));
        let done = flow.step_finished((1, 2), result("git log", Some(0)));
        assert!(matches!(done[1], ChatEffect::Ask { .. }));
        assert!(flow.run_all(1).is_empty(), "all succeeded");
        assert!(flow.run_all(0).is_empty(), "not an answer");
    }

    #[test]
    fn declining_a_paused_run_all_reports_what_ran() {
        let mut flow = answered(&["git status", "git clean -fd"]);
        flow.run_all(1);
        flow.step_finished((1, 0), result("git status", Some(0)));
        assert_eq!(flow.step_status((1, 1)), StepStatus::Confirm);
        let effects = flow.cancel_confirm((1, 1));
        assert_eq!(effects[0], ChatEffect::Reload);
        assert!(matches!(effects[1], ChatEffect::Ask { .. }));
    }

    #[test]
    fn unknown_exit_codes_do_not_stop_run_all() {
        let mut flow = answered(&["git commit", "git push"]);
        flow.run_all(1);
        assert_eq!(flow.step_status((1, 0)), StepStatus::InTerminal);
        let next = flow.step_finished((1, 0), result("git commit", None));
        assert!(matches!(
            &next[0],
            ChatEffect::RunBackground { key: (1, 1), .. }
        ));
    }

    #[test]
    fn stopping_commands_cancels_the_rest_without_continuing() {
        let mut flow = answered(&["git fetch", "git pull"]);
        flow.run_all(1);
        assert_eq!(flow.stop(), [ChatEffect::StopRun]);
        assert_eq!(flow.step_status((1, 1)), StepStatus::Idle);
        let mut stopped = result("git fetch", None);
        stopped.stopped = true;
        let effects = flow.step_finished((1, 0), stopped);
        assert_eq!(effects, [ChatEffect::Reload, ChatEffect::Save]);
        assert!(!flow.is_busy());
        // Stopping while a confirmation waits ends the batch.
        let mut paused = answered(&["git status", "git reset --hard"]);
        paused.run_all(1);
        paused.step_finished((1, 0), result("git status", Some(0)));
        let effects = paused.stop();
        assert_eq!(effects, [ChatEffect::Reload, ChatEffect::Save]);
    }

    #[test]
    fn replacing_context_pins_exactly_the_given_items() {
        let mut flow = ChatFlow::default();
        flow.add_context(vec![ContextItem::Conflicts]);
        let file = ContextItem::File("src/main.rs".to_owned());
        assert_eq!(
            flow.replace_context(vec![file.clone(), file.clone()]),
            [ChatEffect::Save]
        );
        assert_eq!(flow.context(), std::slice::from_ref(&file));
        assert!(flow.replace_context(vec![file]).is_empty());
    }

    #[test]
    fn new_chat_keeps_context_and_stops_work() {
        let mut flow = answered(&["git fetch"]);
        flow.add_context(vec![ContextItem::Conflicts]);
        flow.run_step((1, 0), RunMode::Background);
        assert_eq!(flow.new_chat(), [ChatEffect::StopRun, ChatEffect::Save]);
        assert!(flow.transcript().is_empty());
        assert_eq!(flow.context(), &[ContextItem::Conflicts]);
        flow.send("hi");
        assert_eq!(flow.new_chat(), [ChatEffect::CancelAsk, ChatEffect::Save]);
    }

    #[test]
    fn resuming_shows_the_saved_conversation_and_stops_work() {
        let mut flow = answered(&["git fetch"]).with_auto_run(true);
        let asked = flow.send("again");
        let saved = ChatTranscript::from_turns(vec![ChatTurn::User {
            text: "old".into(),
            context: Vec::new(),
        }]);
        let effects = flow.resume(saved.clone(), vec![ContextItem::Conflicts]);
        assert_eq!(effects, [ChatEffect::CancelAsk]);
        assert_eq!(flow.transcript(), &saved);
        assert_eq!(flow.context(), &[ContextItem::Conflicts]);
        assert!(flow.auto_run());
        assert!(!flow.is_busy());
        // The answer to the stopped request is ignored.
        assert!(
            flow.finished(generation(&asked), Err(AgentError::TimedOut))
                .is_empty()
        );

        let mut running = answered(&["git fetch"]);
        running.run_step((1, 0), RunMode::Background);
        assert_eq!(
            running.resume(ChatTranscript::default(), Vec::new()),
            [ChatEffect::StopRun]
        );
        assert!(ChatFlow::default().resume(saved, Vec::new()).is_empty());
    }

    #[test]
    fn output_can_be_toggled() {
        let mut flow = ChatFlow::default();
        flow.toggle_output((1, 0));
        assert!(flow.is_expanded((1, 0)));
        flow.toggle_output((1, 0));
        assert!(!flow.is_expanded((1, 0)));
    }

    #[test]
    fn restored_conversations_know_which_steps_ran() {
        let transcript = ChatTranscript::from_turns(vec![
            ChatTurn::User {
                text: "q".into(),
                context: Vec::new(),
            },
            ChatTurn::Agent(ChatAnswer {
                text: String::new(),
                steps: vec![step("git fetch"), step("git pull")],
                suggestions: Vec::new(),
                needs_access: None,
            }),
            ChatTurn::Results(vec![result("git fetch", Some(0))]),
            ChatTurn::User {
                text: "q2".into(),
                context: Vec::new(),
            },
            ChatTurn::Results(vec![result("git pull", Some(0))]),
        ]);
        let flow = ChatFlow::restore(transcript, vec![ContextItem::WorkingTree]);
        assert!(matches!(flow.step_status((1, 0)), StepStatus::Done(_)));
        assert_eq!(flow.step_status((1, 1)), StepStatus::Idle);
        assert_eq!(flow.context(), &[ContextItem::WorkingTree]);
    }

    fn auto_flow() -> ChatFlow {
        let mut flow = ChatFlow::default();
        assert!(flow.set_auto_run(true).is_empty(), "nothing to run yet");
        assert!(flow.auto_run());
        flow
    }

    #[test]
    fn auto_run_runs_answers_and_continues_until_no_commands() {
        let mut flow = auto_flow();
        let asked = flow.send("clean up");
        assert!(matches!(asked[0], ChatEffect::Ask { auto_run: true, .. }));
        let effects = flow.finished(generation(&asked), Ok(answer(&["git branch --merged"])));
        assert_eq!(effects[0], ChatEffect::Save);
        assert!(matches!(
            &effects[1],
            ChatEffect::RunBackground { key: (1, 0), .. }
        ));
        let next = flow.step_finished((1, 0), result("git branch --merged", Some(0)));
        let continued = generation(&next);
        let effects = flow.finished(continued, Ok(answer(&["git fetch --prune"])));
        assert!(matches!(
            &effects[1],
            ChatEffect::RunBackground { key: (3, 0), .. }
        ));
        let next = flow.step_finished((3, 0), result("git fetch --prune", Some(0)));
        let done = flow.finished(generation(&next), Ok(answer(&[])));
        assert_eq!(done, [ChatEffect::Save], "no commands: the loop ends");
        assert!(!flow.is_busy());
    }

    #[test]
    fn auto_run_still_confirms_destructive_steps() {
        let mut flow = auto_flow();
        let asked = flow.send("reset");
        let effects = flow.finished(generation(&asked), Ok(answer(&["git reset --hard"])));
        assert_eq!(effects, [ChatEffect::Save]);
        assert_eq!(flow.step_status((1, 0)), StepStatus::Confirm);
        assert!(matches!(
            flow.run_anyway((1, 0))[0],
            ChatEffect::RunBackground { .. }
        ));
    }

    #[test]
    fn auto_run_pauses_after_the_round_limit_and_resumes() {
        let mut flow = auto_flow();
        let mut effects = flow.send("loop");
        for round in 0..=MAX_AUTO_ROUNDS {
            let turn = flow.transcript().turns().len();
            let finished = flow.finished(generation(&effects), Ok(answer(&["git status"])));
            if round == MAX_AUTO_ROUNDS {
                assert_eq!(finished, [ChatEffect::Save]);
                break;
            }
            effects = flow.step_finished((turn, 0), result("git status", Some(0)));
        }
        assert_eq!(flow.status(), &ChatStatus::AutoPaused);
        assert!(!flow.is_busy());
        let resumed = flow.resume_auto();
        assert!(matches!(resumed[0], ChatEffect::RunBackground { .. }));
        assert_eq!(flow.status(), &ChatStatus::Idle);
    }

    #[test]
    fn turning_auto_run_on_starts_waiting_steps_and_off_stops_the_rest() {
        let mut flow = answered(&["git fetch", "git pull"]);
        let started = flow.set_auto_run(true);
        assert!(matches!(
            &started[0],
            ChatEffect::RunBackground { key: (1, 0), .. }
        ));
        assert!(flow.set_auto_run(false).is_empty());
        assert_eq!(flow.step_status((1, 1)), StepStatus::Idle);
        let effects = flow.step_finished((1, 0), result("git fetch", Some(0)));
        assert!(matches!(
            effects[1],
            ChatEffect::Ask {
                auto_run: false,
                ..
            }
        ));
        assert!(flow.resume_auto().is_empty(), "auto-run is off");
        // A new chat keeps the choice.
        flow.set_auto_run(true);
        flow.new_chat();
        assert!(flow.auto_run());
        // A paused loop ends when auto-run is turned off or the user writes.
        flow.status = ChatStatus::AutoPaused;
        flow.set_auto_run(false);
        assert_eq!(flow.status(), &ChatStatus::Idle);
        flow.status = ChatStatus::AutoPaused;
        flow.send("hi");
        assert_eq!(flow.status(), &ChatStatus::Working);
    }

    #[test]
    fn read_only_answers_run_without_auto_run() {
        let mut flow = ChatFlow::default();
        let asked = flow.send("compare");
        let effects = flow.finished(
            generation(&asked),
            Ok(answer(&[
                "git --no-pager log --oneline main..x",
                "git diff --stat main...x",
            ])),
        );
        assert!(matches!(
            &effects[1],
            ChatEffect::RunBackground { key: (1, 0), .. }
        ));
        let mut mixed = ChatFlow::default();
        let asked = mixed.send("sync");
        let effects = mixed.finished(generation(&asked), Ok(answer(&["git status", "git pull"])));
        assert_eq!(
            effects,
            [ChatEffect::Save],
            "a changing command waits for Run"
        );
    }
}
