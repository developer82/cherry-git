//! Port for reading the local time of day.

/// The current time in the user's time zone.
///
/// Implementations must be cheap and non-blocking: they are called on the
/// UI thread.
pub trait LocalClock: Send + Sync {
    /// The current local hour, 0–23.
    fn local_hour(&self) -> u8;

    /// The user's current offset from UTC, in minutes (east is positive).
    /// Defaults to UTC for clocks that do not know the time zone.
    fn utc_offset_minutes(&self) -> i32 {
        0
    }
}
