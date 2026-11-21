//! Port for reading the current date and time.

use std::time::SystemTime;

/// The current time. Injected so time-dependent rules are testable.
pub trait WallClock: Send + Sync {
    /// The current time.
    fn now(&self) -> SystemTime;
}
