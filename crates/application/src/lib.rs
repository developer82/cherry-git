//! Application layer: use cases, queries, and ports.
//!
//! Ports are traits describing capabilities the application needs.
//! Concrete implementations live in `cherry-git-infrastructure` and are
//! injected by the composition root (`cherry-git` app crate).

pub mod errors;
pub mod ports;
pub mod queries;

pub use errors::ApplicationError;
pub use ports::greeting_source::GreetingSource;
pub use queries::get_greeting::GetGreeting;
