//! When the idle train may run: the window is in view but not in use, and
//! nothing has happened for a while.

use std::time::Duration;

use cherry_git_application::WindowActivity;

/// Quiet time, since the last interaction or the last trip, before the
/// next train.
pub(crate) const IDLE_TRAIN_DELAY: Duration = Duration::from_secs(120);

/// Idle-train scheduling state. Times are durations since an arbitrary
/// start (the controller's clock), so the rules are testable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IdleTrainSchedule {
    /// The user's setting.
    enabled: bool,
    /// The window is the active window (in use).
    focused: bool,
    /// The window is fully hidden.
    occluded: bool,
    /// Last interaction (input, or focus gained or lost).
    last_touch: Duration,
    /// When the last trip ended.
    last_trip_end: Option<Duration>,
    /// A trip is under way.
    running: bool,
}

impl IdleTrainSchedule {
    /// A schedule starting at `now`, with the window focused (it opens
    /// active).
    pub(crate) fn new(enabled: bool, now: Duration) -> Self {
        Self {
            enabled,
            focused: true,
            occluded: false,
            last_touch: now,
            last_trip_end: None,
            running: false,
        }
    }

    /// Turns the train on or off (the user's setting).
    pub(crate) fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    #[cfg(test)]
    /// Whether the user's setting allows trains.
    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    /// Records what the platform reported about the window at `now`.
    /// Interaction restarts the quiet time; it never stops a trip.
    pub(crate) fn on_activity(&mut self, activity: WindowActivity, now: Duration) {
        match activity {
            WindowActivity::Focused(focused) => {
                self.focused = focused;
                self.last_touch = now;
            }
            WindowActivity::Occluded(occluded) => self.occluded = occluded,
            WindowActivity::Input => self.last_touch = now,
        }
    }

    /// Whether a train should start at `now`; `in_view` tells whether the
    /// commit graph is on screen.
    pub(crate) fn due(&self, now: Duration, in_view: bool) -> bool {
        let quiet_since = self
            .last_trip_end
            .map_or(self.last_touch, |end| end.max(self.last_touch));
        self.enabled
            && in_view
            && !self.focused
            && !self.occluded
            && !self.running
            && now.saturating_sub(quiet_since) >= IDLE_TRAIN_DELAY
    }

    #[cfg(test)]
    /// Whether a trip is under way.
    pub(crate) fn running(&self) -> bool {
        self.running
    }

    /// A trip started.
    pub(crate) fn trip_started(&mut self) {
        self.running = true;
    }

    /// The trip ended (arrived or was cancelled) at `now`.
    pub(crate) fn trip_ended(&mut self, now: Duration) {
        self.running = false;
        self.last_trip_end = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    /// Enabled, unfocused at time 0.
    fn idle() -> IdleTrainSchedule {
        let mut schedule = IdleTrainSchedule::new(true, Duration::ZERO);
        schedule.on_activity(WindowActivity::Focused(false), Duration::ZERO);
        schedule
    }

    #[test]
    fn due_two_minutes_after_the_window_lost_focus() {
        let schedule = idle();
        assert!(!schedule.due(IDLE_TRAIN_DELAY - SECOND, true));
        assert!(schedule.due(IDLE_TRAIN_DELAY, true));
    }

    #[test]
    fn not_due_while_focused() {
        let schedule = IdleTrainSchedule::new(true, Duration::ZERO);
        assert!(!schedule.due(10 * IDLE_TRAIN_DELAY, true));
    }

    #[test]
    fn not_due_when_hidden_out_of_view_or_disabled() {
        let mut schedule = idle();
        assert!(!schedule.due(IDLE_TRAIN_DELAY, false), "graph not shown");
        schedule.on_activity(WindowActivity::Occluded(true), SECOND);
        assert!(!schedule.due(IDLE_TRAIN_DELAY, true), "window hidden");
        schedule.on_activity(WindowActivity::Occluded(false), 2 * SECOND);
        assert!(
            schedule.due(IDLE_TRAIN_DELAY, true),
            "visibility is not a touch"
        );
        schedule.set_enabled(false);
        assert!(!schedule.enabled());
        assert!(!schedule.due(IDLE_TRAIN_DELAY, true), "setting off");
    }

    #[test]
    fn input_restarts_the_quiet_time() {
        let mut schedule = idle();
        schedule.on_activity(WindowActivity::Input, 100 * SECOND);
        assert!(!schedule.due(IDLE_TRAIN_DELAY, true));
        assert!(schedule.due(100 * SECOND + IDLE_TRAIN_DELAY, true));
    }

    #[test]
    fn next_train_waits_two_minutes_after_the_last_trip() {
        let mut schedule = idle();
        schedule.trip_started();
        assert!(schedule.running());
        assert!(!schedule.due(IDLE_TRAIN_DELAY, true), "one at a time");
        schedule.trip_ended(150 * SECOND);
        assert!(!schedule.running());
        assert!(!schedule.due(200 * SECOND, true));
        assert!(schedule.due(150 * SECOND + IDLE_TRAIN_DELAY, true));
    }

    #[test]
    fn interaction_during_a_trip_keeps_it_running() {
        let mut schedule = idle();
        schedule.trip_started();
        schedule.on_activity(WindowActivity::Input, 130 * SECOND);
        schedule.on_activity(WindowActivity::Focused(true), 131 * SECOND);
        assert!(schedule.running());
        schedule.on_activity(WindowActivity::Focused(false), 132 * SECOND);
        schedule.trip_ended(140 * SECOND);
        assert!(!schedule.due(140 * SECOND + IDLE_TRAIN_DELAY - SECOND, true));
        assert!(schedule.due(132 * SECOND + IDLE_TRAIN_DELAY + 8 * SECOND, true));
    }
}
