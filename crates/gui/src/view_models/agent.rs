//! View model of the side agent (the inspector's chat panel).

use super::terminal_assist::StepRiskView;

/// Whether the chat can be used, and if not, why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatAvailability {
    /// Ready to chat.
    #[default]
    Ready,
    /// No AI agent is chosen in the settings.
    NoAgent,
    /// The chosen agent is not installed.
    NotInstalled,
    /// No repository is open.
    NoRepository,
}

/// Who wrote an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatEntryKind {
    /// The user.
    #[default]
    User,
    /// The agent.
    Agent,
}

/// What a block of an answer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatBlockKind {
    /// A paragraph.
    #[default]
    Paragraph,
    /// A list item (with a marker).
    ListItem,
    /// A code block.
    Code,
}

/// One block of an answer.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatBlockView {
    /// What it is.
    pub kind: ChatBlockKind,
    /// List bullet or number (list items only).
    pub marker: String,
    /// Inline Markdown (escaped, only what the panel renders), for
    /// paragraphs and list items; commit ids and branch names are links
    /// `commit:<id>` and `branch:<name>`.
    pub markdown: String,
    /// The same text without markup (fallback and screen readers), or the
    /// code of a code block.
    pub plain: String,
}

/// How far a proposed step got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StepStateView {
    /// Not run.
    #[default]
    Idle,
    /// Destructive: waits for "Run anyway".
    Confirm,
    /// Waits for earlier steps.
    Queued,
    /// Running in the background.
    Running,
    /// Sent to the terminal.
    InTerminal,
    /// Exit code 0.
    Succeeded,
    /// Non-zero exit code.
    Failed,
    /// Stopped by the user.
    Stopped,
    /// Finished with an unknown exit code (terminal without integration).
    Unknown,
}

/// A proposed step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatStepView {
    /// The command line.
    pub command: String,
    /// What it does.
    pub explanation: String,
    /// Whether it may destroy data.
    pub risk: StepRiskView,
    /// How far it got.
    pub state: StepStateView,
    /// Its output (finished steps; the running one shows live output).
    pub output: String,
    /// Whether the output is shown.
    pub expanded: bool,
    /// Exit code of a failed step.
    pub exit_code: i32,
    /// It runs in the terminal even when "Run" is clicked.
    pub needs_terminal: bool,
}

/// One message of the conversation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatEntryView {
    /// Stable id (the turn's index).
    pub id: usize,
    /// Who wrote it.
    pub kind: ChatEntryKind,
    /// The user's text, or the answer's text without markup.
    pub text: String,
    /// The answer's blocks.
    pub blocks: Vec<ChatBlockView>,
    /// Proposed steps.
    pub steps: Vec<ChatStepView>,
    /// Labels of what was in context (user messages).
    pub context: Vec<String>,
    /// Steps can be run now (nothing else is running or being asked).
    pub actionable: bool,
    /// "Run all" is offered (several steps, not all succeeded).
    pub can_run_all: bool,
}

/// Kind of a pinned item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChipKind {
    /// A commit (label: short id).
    #[default]
    Commit,
    /// Uncommitted changes.
    WorkingTree,
    /// A branch (label: its name).
    Branch,
    /// A file (label: its path).
    File,
    /// Merge conflicts.
    Conflicts,
    /// A failed operation.
    Error,
}

/// A pinned item.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChipView {
    /// What it is.
    pub kind: ChipKind,
    /// Short label (id, name, path); empty for kinds with a fixed label.
    pub label: String,
    /// Longer description (commit subject, error text).
    pub detail: String,
}

/// Where a quick prompt comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SuggestionKind {
    /// Suggested by the agent (text as given).
    #[default]
    Agent,
    ResolveConflicts,
    ExplainCommit,
    ReviewCommit,
    ReviewChanges,
    WriteCommitMessage,
    SyncWithUpstream,
    LeaveDetachedHead,
    SummarizeBranch,
    WhatChangedRecently,
}

/// A quick prompt bubble.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SuggestionView {
    /// Where it comes from (translated in the UI unless `Agent`).
    pub kind: SuggestionKind,
    /// The agent's text (`Agent` only).
    pub text: String,
}

/// Why the last request gave no answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatErrorView {
    #[default]
    None,
    NotInstalled,
    TimedOut,
    Failed,
    NoAnswer,
    AccessDisabled,
    AccessUnsupported,
    Stopped,
}

/// What the conversation is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatStatusView {
    /// Waiting for the user.
    #[default]
    Idle,
    /// Waiting for the agent.
    Working,
    /// Commands are running.
    Running,
    /// The agent asks to read files (`status_detail`: its reason).
    AccessNeeded,
    /// The last request failed (`error`, `status_detail`).
    Error,
    /// Auto-run paused after many rounds.
    AutoPaused,
}

/// What the agent is doing right now (live).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActivityKind {
    #[default]
    Thinking,
    Reading,
    Searching,
    Running,
}

/// The agent's current activity.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ActivityView {
    /// What it does.
    pub kind: ActivityKind,
    /// The file, pattern, or command.
    pub detail: String,
}

/// Everything the panel shows (except live progress).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatPanelView {
    /// Whether chatting is possible.
    pub availability: ChatAvailability,
    /// Product name of the agent (not translated).
    pub agent_name: String,
    /// The agent's tools cannot be limited: no repository content is sent.
    pub limited_context: bool,
    /// The conversation, oldest first.
    pub entries: Vec<ChatEntryView>,
    /// Items pinned to the next message.
    pub chips: Vec<ChipView>,
    /// Quick prompt bubbles.
    pub suggestions: Vec<SuggestionView>,
    /// What the conversation is doing.
    pub status: ChatStatusView,
    /// Why the last request failed.
    pub error: ChatErrorView,
    /// Error line or access reason.
    pub status_detail: String,
    /// Proposed commands run by themselves.
    pub auto_run: bool,
}

/// How long ago a saved conversation last changed, in the largest unit
/// that fits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatAge {
    /// Less than a minute ago (or in the future: the clock moved).
    #[default]
    JustNow,
    /// Whole minutes (1–59).
    Minutes(u64),
    /// Whole hours (1–23).
    Hours(u64),
    /// Whole days (1–6).
    Days(u64),
    /// Whole weeks (1–4).
    Weeks(u64),
    /// Whole months of 30 days (1–11).
    Months(u64),
    /// Whole years of 365 days.
    Years(u64),
}

/// A row of the chat history menu.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatSessionRowView {
    /// The conversation's id (passed back when the row is picked).
    pub id: String,
    /// Its first message, shortened; empty: show "Untitled chat".
    pub title: String,
    /// When it last changed.
    pub age: ChatAge,
    /// It is the conversation shown now.
    pub current: bool,
}

/// What the chat history menu shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatSessionsView {
    /// Matching conversations, most recent first.
    pub rows: Vec<ChatSessionRowView>,
    /// The repository has saved conversations (none may match the search).
    pub any: bool,
}
