//! Terminal AI assist card and prompt hint, ready to display.

/// Which card is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AssistCardKind {
    /// No card.
    #[default]
    Hidden,
    /// Waiting for the agent.
    Thinking,
    /// The agent asks to read files.
    NeedsAccess,
    /// A suggested step waits to be run.
    Step,
    /// A suggested step is running.
    StepRunning,
    /// The previous step failed; the sequence stopped.
    StepFailed,
    /// An informational answer.
    Info,
    /// The request failed.
    Error,
}

/// Why a request failed (the card words it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AssistErrorView {
    /// No error.
    #[default]
    None,
    /// The agent is not installed.
    NotInstalled,
    /// No answer in time.
    TimedOut,
    /// The agent failed (details in the card message).
    Failed,
    /// The agent answered nothing.
    NoAnswer,
    /// File reading is turned off in the settings.
    AccessDisabled,
    /// This agent cannot be limited to reading files.
    AccessUnsupported,
}

/// Why a step is flagged as destructive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StepRiskView {
    /// Not destructive.
    #[default]
    None,
    DeletesFiles,
    DiscardsChanges,
    ForcePush,
    DeletesReferences,
    System,
}

/// One suggested command.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AssistStepView {
    pub command: String,
    pub explanation: String,
    pub risk: StepRiskView,
}

/// Everything the assist card shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AssistCardView {
    pub kind: AssistCardKind,
    /// Product name of the agent, e.g. "Claude" (not translated).
    pub agent_name: String,
    /// What the user asked.
    pub request: String,
    /// Information text, the agent's reason for wanting file access, or an
    /// error detail.
    pub message: String,
    pub error: AssistErrorView,
    /// All suggested steps.
    pub steps: Vec<AssistStepView>,
    /// Index of the step offered, running, or failed.
    pub current_step: usize,
    /// A destructive step waits for a second confirmation.
    pub confirm_destructive: bool,
    /// Exit code of the failed step.
    pub exit_code: i32,
}

/// The dim hint shown at an empty prompt.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AssistHintView {
    pub visible: bool,
    /// Cell where the hint starts (the cursor cell).
    pub row: u16,
    pub column: u16,
    /// The trigger character, e.g. `#`.
    pub trigger: String,
}
