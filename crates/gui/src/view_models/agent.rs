//! View model for the agent chat panel.

/// Who wrote a chat message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatRole {
    /// The user.
    User,
    /// The agent.
    Agent,
}

/// One chat message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    /// Author of the message.
    pub role: ChatRole,
    /// Message text.
    pub text: String,
    /// Git commands the agent proposes; empty when there are none.
    pub commands: Vec<String>,
    /// Note shown under the proposed commands; may be empty.
    pub note: String,
    /// Whether the proposed commands were already run.
    pub ran: bool,
}

/// What the agent panel should display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentViewModel {
    /// Conversation, oldest first.
    pub messages: Vec<ChatMessage>,
    /// Description of what the agent has in context, e.g. `5d02e7a · main`.
    pub context: String,
}
