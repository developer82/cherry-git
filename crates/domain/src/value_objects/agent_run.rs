//! The state of an AI agent running interactively in a terminal tab
//! ([`AgentTracker`]).
//!
//! The tracker turns what is known about the agent into one of a few
//! states the user cares about: is it working, does it need an answer, did
//! it finish. Agents that report their progress through hooks
//! ([`AgentHookSupport`]) are tracked from those reports; for the others
//! (and until the first report arrives) the state is guessed from the
//! terminal: pressing Enter submits work, output keeps it working, and a
//! quiet period ends it. A bell or a terminal notification asks for the
//! user.
//!
//! Time is passed in by the caller (a monotonic duration since any fixed
//! point), so the tracker is deterministic.

use std::time::Duration;

use super::ai_agent::AgentHookSupport;

/// How long a working agent may print nothing before its turn is taken to
/// have ended. Agents animate a spinner or timer while they work, so a
/// quiet agent is waiting.
pub const AGENT_QUIET_AFTER: Duration = Duration::from_secs(8);

/// What an agent in a terminal tab is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentRunState {
    /// The program is being started.
    Starting,
    /// Running and waiting for the user's first request (or after its
    /// finished state was seen).
    Idle,
    /// Working on a request.
    Working,
    /// Waiting for the user to answer (a question or a permission).
    NeedsAttention,
    /// Finished its turn.
    Done,
    /// The program ended with this exit code.
    Exited(u32),
}

impl AgentRunState {
    /// Whether quitting or leaving now would interrupt the agent or lose a
    /// question it asked.
    #[must_use]
    pub const fn is_busy(self) -> bool {
        matches!(self, Self::Working | Self::NeedsAttention)
    }

    /// Whether the agent program is still running.
    #[must_use]
    pub const fn is_running(self) -> bool {
        !matches!(self, Self::Exited(_))
    }
}

/// A progress report an agent sent through the hooks Cherry Git added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentHookEvent {
    /// The agent session started.
    SessionStarted,
    /// The user submitted a request.
    PromptSubmitted,
    /// The agent is using a tool (so any permission was answered).
    ToolUse,
    /// The agent waits for the user (a question or a permission).
    NeedsInput,
    /// The agent finished its turn.
    TurnEnded,
}

impl AgentHookEvent {
    /// Every event, in a stable order.
    pub const ALL: [Self; 5] = [
        Self::SessionStarted,
        Self::PromptSubmitted,
        Self::ToolUse,
        Self::NeedsInput,
        Self::TurnEnded,
    ];

    /// The event's name on the command line of the hook helper.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SessionStarted => "session-start",
            Self::PromptSubmitted => "prompt",
            Self::ToolUse => "tool",
            Self::NeedsInput => "attention",
            Self::TurnEnded => "turn-end",
        }
    }

    /// The event called `name` (see [`Self::name`]).
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|event| event.name() == name)
    }
}

/// Something that happened to an agent in a terminal tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentSignal {
    /// The program started.
    Started,
    /// The user pressed Enter in the tab.
    Submitted,
    /// The program printed something.
    Output,
    /// The program rang the bell or sent a terminal notification.
    Alert,
    /// A hook report.
    Hook(AgentHookEvent),
    /// The program ended with this exit code.
    Exited(u32),
}

/// The state of one agent tab; see the module documentation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTracker {
    support: AgentHookSupport,
    state: AgentRunState,
    /// A hook report arrived: reports are trusted over guesses.
    reporting: bool,
    /// When the program last printed something while working.
    last_output: Option<Duration>,
    /// A finished or waiting state the user has not looked at yet.
    unread: bool,
}

impl AgentTracker {
    /// A tracker for an agent being started, with `support` for hooks.
    #[must_use]
    pub const fn new(support: AgentHookSupport) -> Self {
        Self {
            support,
            state: AgentRunState::Starting,
            reporting: false,
            last_output: None,
            unread: false,
        }
    }

    /// The current state.
    #[must_use]
    pub const fn state(&self) -> AgentRunState {
        self.state
    }

    /// Whether the agent finished or asked something the user has not seen.
    #[must_use]
    pub const fn unread(&self) -> bool {
        self.unread
    }

    /// The user looked at the agent: nothing stays unread. The state is
    /// kept (a question still waits for its answer).
    pub fn seen(&mut self) {
        self.unread = false;
    }

    /// Applies `signal` received at `now`. Returns the new state when it
    /// changed.
    pub fn signal(&mut self, signal: AgentSignal, now: Duration) -> Option<AgentRunState> {
        let before = self.state;
        if let AgentRunState::Exited(_) = before {
            // Only a new start brings an ended agent back.
            if signal == AgentSignal::Started {
                *self = Self::new(self.support);
                self.state = AgentRunState::Idle;
            }
            return self.changed(before);
        }
        match signal {
            AgentSignal::Started => {
                if before == AgentRunState::Starting {
                    self.state = AgentRunState::Idle;
                }
            }
            AgentSignal::Exited(code) => {
                self.state = AgentRunState::Exited(code);
                self.last_output = None;
                self.unread = false;
            }
            AgentSignal::Hook(event) => self.hook(event, now),
            AgentSignal::Submitted => {
                if !self.reporting_fully() {
                    self.state = AgentRunState::Working;
                    self.last_output = Some(now);
                }
            }
            AgentSignal::Output => {
                if self.state == AgentRunState::Working {
                    self.last_output = Some(now);
                }
            }
            AgentSignal::Alert => {
                if !self.reporting_fully() && self.state != AgentRunState::Starting {
                    self.state = AgentRunState::NeedsAttention;
                    self.last_output = None;
                }
            }
        }
        self.changed(before)
    }

    /// Checks for a quiet period at `now` (call periodically while
    /// [`Self::needs_ticks`]). Returns the new state when it changed.
    pub fn tick(&mut self, now: Duration) -> Option<AgentRunState> {
        let before = self.state;
        if self.state == AgentRunState::Working
            && !self.reporting_fully()
            && let Some(last) = self.last_output
            && now.saturating_sub(last) >= AGENT_QUIET_AFTER
        {
            self.last_output = None;
            // An agent that reports finished turns and has not reported
            // this one is waiting for an answer.
            self.state = if self.reporting && self.support == AgentHookSupport::TurnEnd {
                AgentRunState::NeedsAttention
            } else {
                AgentRunState::Done
            };
        }
        self.changed(before)
    }

    /// Whether [`Self::tick`] may change the state.
    #[must_use]
    pub const fn needs_ticks(&self) -> bool {
        matches!(self.state, AgentRunState::Working)
            && self.last_output.is_some()
            && !self.reporting_fully()
    }

    /// Hook reports describe every state change, so no guessing is needed.
    const fn reporting_fully(&self) -> bool {
        self.reporting && matches!(self.support, AgentHookSupport::Full)
    }

    fn hook(&mut self, event: AgentHookEvent, now: Duration) {
        if self.support == AgentHookSupport::None {
            return;
        }
        self.reporting = true;
        match event {
            AgentHookEvent::SessionStarted => {
                if self.state == AgentRunState::Starting {
                    self.state = AgentRunState::Idle;
                }
            }
            AgentHookEvent::PromptSubmitted | AgentHookEvent::ToolUse => {
                self.state = AgentRunState::Working;
                self.last_output = Some(now);
            }
            AgentHookEvent::NeedsInput => {
                // Agents also remind the user of a finished turn; that is
                // not a new question.
                if !matches!(self.state, AgentRunState::Done | AgentRunState::Idle) {
                    self.state = AgentRunState::NeedsAttention;
                    self.last_output = None;
                }
            }
            AgentHookEvent::TurnEnded => {
                self.state = AgentRunState::Done;
                self.last_output = None;
            }
        }
    }

    fn changed(&mut self, before: AgentRunState) -> Option<AgentRunState> {
        if self.state == before {
            return None;
        }
        // Working again, idle, or ended leaves nothing to look at.
        self.unread = matches!(
            self.state,
            AgentRunState::Done | AgentRunState::NeedsAttention
        );
        Some(self.state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn at(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn started(support: AgentHookSupport) -> AgentTracker {
        let mut tracker = AgentTracker::new(support);
        tracker.signal(AgentSignal::Started, at(0));
        tracker
    }

    #[test]
    fn a_new_tracker_is_starting_and_becomes_idle_once_started() {
        let mut tracker = AgentTracker::new(AgentHookSupport::None);
        assert_eq!(tracker.state(), AgentRunState::Starting);
        assert_eq!(
            tracker.signal(AgentSignal::Started, at(0)),
            Some(AgentRunState::Idle)
        );
        assert!(!tracker.unread());
        assert_eq!(tracker.signal(AgentSignal::Started, at(1)), None);
    }

    #[test]
    fn guessing_enter_starts_work_and_a_quiet_period_finishes_it() {
        let mut tracker = started(AgentHookSupport::None);
        assert_eq!(
            tracker.signal(AgentSignal::Submitted, at(1)),
            Some(AgentRunState::Working)
        );
        assert!(tracker.needs_ticks());
        tracker.signal(AgentSignal::Output, at(5));
        assert_eq!(tracker.tick(at(12)), None, "output 7 s ago");
        assert_eq!(tracker.tick(at(13)), Some(AgentRunState::Done));
        assert!(tracker.unread());
        assert!(!tracker.needs_ticks());
    }

    #[test]
    fn output_while_not_working_changes_nothing() {
        let mut tracker = started(AgentHookSupport::None);
        assert_eq!(tracker.signal(AgentSignal::Output, at(1)), None);
        assert!(!tracker.needs_ticks());
        assert_eq!(tracker.tick(at(100)), None);
    }

    #[test]
    fn an_alert_asks_for_the_user_and_enter_answers_it() {
        let mut tracker = started(AgentHookSupport::None);
        tracker.signal(AgentSignal::Submitted, at(1));
        assert_eq!(
            tracker.signal(AgentSignal::Alert, at(2)),
            Some(AgentRunState::NeedsAttention)
        );
        assert!(tracker.unread());
        assert!(!tracker.needs_ticks());
        assert_eq!(
            tracker.signal(AgentSignal::Submitted, at(3)),
            Some(AgentRunState::Working)
        );
        assert!(!tracker.unread());
    }

    #[test]
    fn alerts_before_the_program_started_are_ignored() {
        let mut tracker = AgentTracker::new(AgentHookSupport::None);
        assert_eq!(tracker.signal(AgentSignal::Alert, at(0)), None);
    }

    #[test]
    fn seeing_clears_unread_and_keeps_the_state() {
        let mut tracker = started(AgentHookSupport::None);
        tracker.signal(AgentSignal::Submitted, at(1));
        tracker.tick(at(20));
        tracker.seen();
        assert_eq!(tracker.state(), AgentRunState::Done);
        assert!(!tracker.unread());

        tracker.signal(AgentSignal::Alert, at(21));
        tracker.seen();
        assert_eq!(tracker.state(), AgentRunState::NeedsAttention);
        assert!(!tracker.unread());
    }

    #[test]
    fn full_hooks_drive_the_state_and_disable_guessing() {
        let mut tracker = AgentTracker::new(AgentHookSupport::Full);
        assert_eq!(
            tracker.signal(AgentSignal::Hook(AgentHookEvent::SessionStarted), at(0)),
            Some(AgentRunState::Idle)
        );
        // Enter alone is not a request (e.g. picking a menu entry).
        assert_eq!(tracker.signal(AgentSignal::Submitted, at(1)), None);
        assert_eq!(
            tracker.signal(AgentSignal::Hook(AgentHookEvent::PromptSubmitted), at(1)),
            Some(AgentRunState::Working)
        );
        assert!(!tracker.needs_ticks());
        assert_eq!(tracker.tick(at(60)), None, "quiet is not done");
        assert_eq!(
            tracker.signal(AgentSignal::Hook(AgentHookEvent::NeedsInput), at(61)),
            Some(AgentRunState::NeedsAttention)
        );
        assert_eq!(tracker.signal(AgentSignal::Alert, at(62)), None);
        assert_eq!(
            tracker.signal(AgentSignal::Hook(AgentHookEvent::ToolUse), at(63)),
            Some(AgentRunState::Working)
        );
        assert_eq!(
            tracker.signal(AgentSignal::Hook(AgentHookEvent::TurnEnded), at(64)),
            Some(AgentRunState::Done)
        );
        assert!(tracker.unread());
    }

    #[test]
    fn a_reminder_after_a_finished_turn_is_not_a_question() {
        let mut tracker = started(AgentHookSupport::Full);
        tracker.signal(AgentSignal::Hook(AgentHookEvent::PromptSubmitted), at(1));
        tracker.signal(AgentSignal::Hook(AgentHookEvent::TurnEnded), at(2));
        assert_eq!(
            tracker.signal(AgentSignal::Hook(AgentHookEvent::NeedsInput), at(62)),
            None
        );
    }

    #[test]
    fn hooks_from_an_agent_without_support_are_ignored() {
        let mut tracker = started(AgentHookSupport::None);
        assert_eq!(
            tracker.signal(AgentSignal::Hook(AgentHookEvent::TurnEnded), at(1)),
            None
        );
        // Still guessing.
        tracker.signal(AgentSignal::Submitted, at(2));
        assert!(tracker.needs_ticks());
    }

    #[test]
    fn turn_end_reports_make_a_quiet_unreported_turn_a_question() {
        let mut tracker = started(AgentHookSupport::TurnEnd);
        // Before the first report, quiet means done.
        tracker.signal(AgentSignal::Submitted, at(1));
        assert_eq!(tracker.tick(at(20)), Some(AgentRunState::Done));
        tracker.signal(AgentSignal::Submitted, at(21));
        assert_eq!(
            tracker.signal(AgentSignal::Hook(AgentHookEvent::TurnEnded), at(22)),
            Some(AgentRunState::Done)
        );
        // Reporting now: a quiet turn without a report waits for approval.
        tracker.signal(AgentSignal::Submitted, at(30));
        assert_eq!(tracker.tick(at(40)), Some(AgentRunState::NeedsAttention));
    }

    #[test]
    fn exiting_ends_everything_until_started_again() {
        let mut tracker = started(AgentHookSupport::None);
        tracker.signal(AgentSignal::Submitted, at(1));
        assert_eq!(
            tracker.signal(AgentSignal::Exited(2), at(2)),
            Some(AgentRunState::Exited(2))
        );
        assert!(!tracker.unread());
        assert!(!tracker.state().is_running());
        assert_eq!(tracker.signal(AgentSignal::Submitted, at(3)), None);
        assert_eq!(tracker.signal(AgentSignal::Alert, at(3)), None);
        assert_eq!(
            tracker.signal(AgentSignal::Started, at(4)),
            Some(AgentRunState::Idle)
        );
    }

    #[test]
    fn busy_states_are_working_and_waiting() {
        assert!(AgentRunState::Working.is_busy());
        assert!(AgentRunState::NeedsAttention.is_busy());
        assert!(!AgentRunState::Done.is_busy());
        assert!(!AgentRunState::Idle.is_busy());
        assert!(!AgentRunState::Starting.is_busy());
        assert!(!AgentRunState::Exited(0).is_busy());
        assert!(AgentRunState::Starting.is_running());
    }

    #[test]
    fn hook_event_names_round_trip() {
        for event in AgentHookEvent::ALL {
            assert_eq!(AgentHookEvent::from_name(event.name()), Some(event));
        }
        assert_eq!(AgentHookEvent::from_name("other"), None);
    }
}
