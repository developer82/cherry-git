//! Port for reading the local time of day.

/// The current time in the user's time zone.
///
/// Implementations must be cheap and non-blocking: they are called on the
/// UI thread.
pub trait LocalClock: Send + Sync {
    /// The current local hour, 0–23.
    fn local_hour(&self) -> u8;
}
