//! When the open repository fetches from its remotes on its own: every
//! interval, when the window gains focus, and when a repository opens —
//! and when a failure is worth telling the user about.

use std::time::Duration;

use cherry_git_domain::AutoFetchInterval;

/// Shortest time between two automatic fetches started by focus changes,
/// so switching windows back and forth does not fetch each time.
pub(crate) const FOCUS_FETCH_GAP: Duration = Duration::from_secs(30);

/// How much earlier than a full interval a timer tick may fetch: the timer
/// and the clock are not exactly in step.
const TICK_SLACK: Duration = Duration::from_secs(2);

/// Why an automatic fetch would start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FetchTrigger {
    /// The interval timer fired.
    Timer,
    /// The window gained focus.
    Focus,
    /// Another repository was opened.
    Opened,
}

/// How an automatic fetch ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FetchOutcome {
    /// Fetched every remote.
    Succeeded,
    /// git failed (offline, credentials needed, ...).
    Failed,
    /// Stopped (e.g. another repository was opened meanwhile).
    Cancelled,
}

/// Automatic fetch scheduling state. Times are durations since an
/// arbitrary start (the controller's clock), so the rules are testable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AutoFetchSchedule {
    /// The user's setting.
    enabled: bool,
    /// Time between timer fetches.
    interval: AutoFetchInterval,
    /// When the last automatic fetch started.
    last_attempt: Option<Duration>,
    /// An automatic fetch is under way.
    in_flight: bool,
    /// The last fetch failed, and the user was told (until one succeeds).
    failing: bool,
}

impl AutoFetchSchedule {
    pub(crate) fn new(enabled: bool, interval: AutoFetchInterval) -> Self {
        Self {
            enabled,
            interval,
            last_attempt: None,
            in_flight: false,
            failing: false,
        }
    }

    /// Whether automatic fetching is on (the user's setting).
    pub(crate) fn enabled(&self) -> bool {
        self.enabled
    }

    /// Time between timer fetches.
    pub(crate) fn interval(&self) -> AutoFetchInterval {
        self.interval
    }

    /// Turns automatic fetching on or off.
    pub(crate) fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Changes the time between timer fetches.
    pub(crate) fn set_interval(&mut self, interval: AutoFetchInterval) {
        self.interval = interval;
    }

    /// Forgets the last fetch and any failure streak (another repository
    /// is shown). A fetch still under way is no longer waited for.
    pub(crate) fn reset(&mut self) {
        self.last_attempt = None;
        self.in_flight = false;
        self.failing = false;
    }

    /// Whether `trigger` at `now` should start a fetch: never while off or
    /// while one is under way; a timer tick only once an interval passed
    /// since the last one, a focus change only after [`FOCUS_FETCH_GAP`],
    /// and opening a repository always.
    pub(crate) fn is_due(&self, trigger: FetchTrigger, now: Duration) -> bool {
        if !self.enabled || self.in_flight {
            return false;
        }
        let Some(last) = self.last_attempt else {
            return true;
        };
        let elapsed = now.saturating_sub(last);
        match trigger {
            FetchTrigger::Timer => elapsed + TICK_SLACK >= self.interval.duration(),
            FetchTrigger::Focus => elapsed >= FOCUS_FETCH_GAP,
            FetchTrigger::Opened => true,
        }
    }

    /// Records that a fetch started at `now`.
    pub(crate) fn begin(&mut self, now: Duration) {
        self.last_attempt = Some(now);
        self.in_flight = true;
    }

    /// Records how the fetch ended. Returns whether to tell the user it
    /// failed: only for the first failure after a success (or after the
    /// schedule started), so an offline laptop shows one notice.
    #[must_use]
    pub(crate) fn finish(&mut self, outcome: FetchOutcome) -> bool {
        self.in_flight = false;
        match outcome {
            FetchOutcome::Succeeded => {
                self.failing = false;
                false
            }
            FetchOutcome::Failed => !std::mem::replace(&mut self.failing, true),
            FetchOutcome::Cancelled => false,
        }
    }

    /// A fetch the user started succeeded: the next automatic failure is
    /// worth a notice again.
    pub(crate) fn fetched_by_user(&mut self) {
        self.failing = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);
    const MINUTE: Duration = Duration::from_secs(60);

    fn schedule() -> AutoFetchSchedule {
        AutoFetchSchedule::new(true, AutoFetchInterval::OneMinute)
    }

    #[test]
    fn the_first_fetch_is_due_whatever_starts_it() {
        let schedule = schedule();
        for trigger in [
            FetchTrigger::Timer,
            FetchTrigger::Focus,
            FetchTrigger::Opened,
        ] {
            assert!(schedule.is_due(trigger, Duration::ZERO), "{trigger:?}");
        }
    }

    #[test]
    fn nothing_is_due_while_off() {
        let mut schedule = schedule();
        schedule.set_enabled(false);
        assert!(!schedule.enabled());
        for trigger in [
            FetchTrigger::Timer,
            FetchTrigger::Focus,
            FetchTrigger::Opened,
        ] {
            assert!(!schedule.is_due(trigger, 10 * MINUTE));
        }
        schedule.set_enabled(true);
        assert!(schedule.is_due(FetchTrigger::Timer, 10 * MINUTE));
    }

    #[test]
    fn nothing_is_due_while_a_fetch_is_under_way() {
        let mut schedule = schedule();
        schedule.begin(Duration::ZERO);
        assert!(!schedule.is_due(FetchTrigger::Opened, 10 * MINUTE));
        assert!(!schedule.finish(FetchOutcome::Succeeded));
        assert!(schedule.is_due(FetchTrigger::Opened, 10 * MINUTE));
    }

    #[test]
    fn timer_ticks_wait_for_the_interval() {
        let mut schedule = schedule();
        schedule.begin(Duration::ZERO);
        let _ = schedule.finish(FetchOutcome::Succeeded);
        assert!(!schedule.is_due(FetchTrigger::Timer, 30 * SECOND));
        // A tick slightly early (timer drift) still fetches.
        assert!(schedule.is_due(FetchTrigger::Timer, 59 * SECOND));
        assert!(schedule.is_due(FetchTrigger::Timer, MINUTE));
        schedule.set_interval(AutoFetchInterval::FiveMinutes);
        assert_eq!(schedule.interval(), AutoFetchInterval::FiveMinutes);
        assert!(!schedule.is_due(FetchTrigger::Timer, 2 * MINUTE));
        assert!(schedule.is_due(FetchTrigger::Timer, 5 * MINUTE));
    }

    #[test]
    fn focus_changes_are_throttled() {
        let mut schedule = schedule();
        schedule.begin(10 * SECOND);
        let _ = schedule.finish(FetchOutcome::Succeeded);
        assert!(!schedule.is_due(FetchTrigger::Focus, 20 * SECOND));
        assert!(schedule.is_due(FetchTrigger::Focus, 10 * SECOND + FOCUS_FETCH_GAP));
        // Opening a repository is never throttled.
        assert!(schedule.is_due(FetchTrigger::Opened, 11 * SECOND));
    }

    #[test]
    fn only_the_first_failure_of_a_streak_is_reported() {
        let mut schedule = schedule();
        schedule.begin(Duration::ZERO);
        assert!(schedule.finish(FetchOutcome::Failed));
        schedule.begin(MINUTE);
        assert!(!schedule.finish(FetchOutcome::Failed));
        schedule.begin(2 * MINUTE);
        assert!(!schedule.finish(FetchOutcome::Succeeded));
        schedule.begin(3 * MINUTE);
        assert!(schedule.finish(FetchOutcome::Failed), "new streak");
    }

    #[test]
    fn cancelled_fetches_neither_report_nor_end_a_streak() {
        let mut schedule = schedule();
        schedule.begin(Duration::ZERO);
        assert!(schedule.finish(FetchOutcome::Failed));
        schedule.begin(MINUTE);
        assert!(!schedule.finish(FetchOutcome::Cancelled));
        schedule.begin(2 * MINUTE);
        assert!(
            !schedule.finish(FetchOutcome::Failed),
            "still the same streak"
        );
    }

    #[test]
    fn a_user_fetch_or_a_reset_ends_the_streak() {
        let mut schedule = schedule();
        schedule.begin(Duration::ZERO);
        assert!(schedule.finish(FetchOutcome::Failed));
        schedule.fetched_by_user();
        schedule.begin(MINUTE);
        assert!(schedule.finish(FetchOutcome::Failed));
        schedule.reset();
        assert!(schedule.is_due(FetchTrigger::Focus, MINUTE));
        schedule.begin(MINUTE);
        assert!(schedule.finish(FetchOutcome::Failed));
    }

    #[test]
    fn a_reset_stops_waiting_for_the_fetch_under_way() {
        let mut schedule = schedule();
        schedule.begin(Duration::ZERO);
        schedule.reset();
        assert!(schedule.is_due(FetchTrigger::Opened, SECOND));
    }
}
