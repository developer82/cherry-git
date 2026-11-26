//! The side agent: a chat with the user's AI agent about the open
//! repository, shown in the inspector.
//!
//! The agent CLIs run one request at a time, so the conversation is kept
//! here ([`transcript`]) and replayed in every prompt ([`prompt`]). Replies
//! use tagged lines ([`answer`]); their text is light Markdown
//! ([`markdown`]). Commands the agent proposes are run by the user;
//! [`interactive`] tells which need a real terminal. Quick prompts shown
//! before the agent has suggested any come from [`suggestions`].

pub mod answer;
pub mod context;
pub mod interactive;
pub mod markdown;
pub mod prompt;
pub mod read_only;
pub mod suggestions;
pub mod transcript;
