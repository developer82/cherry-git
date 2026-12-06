//! Progress reports from AI agents running in terminal tabs.
//!
//! Thread ownership: shared (`Arc`) between the thread that receives the
//! reports (adds them) and the UI thread (takes them). The lock guards only
//! the small queue and is never held while calling the listener.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use cherry_git_domain::AgentHookEvent;

/// Most reports waiting to be taken; older ones are dropped first (they
/// are superseded by newer ones anyway).
pub const MAX_PENDING_AGENT_REPORTS: usize = 256;

/// Called (on any thread) after a report was added.
pub type AgentHookListener = Arc<dyn Fn() + Send + Sync>;

/// One progress report: the session's report id (see
/// [`AgentLaunch::report_id`](crate::AgentLaunch::report_id)) and what
/// happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentReport {
    /// The session that reported.
    pub report_id: u64,
    /// What happened.
    pub event: AgentHookEvent,
}

/// A bounded queue of agent progress reports.
#[derive(Default)]
pub struct AgentHookFeed {
    pending: Mutex<VecDeque<AgentReport>>,
    listener: Mutex<Option<AgentHookListener>>,
}

impl AgentHookFeed {
    /// An empty feed.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the function called after each report (replacing any earlier
    /// one).
    pub fn set_listener(&self, listener: AgentHookListener) {
        *self.listener.lock().unwrap_or_else(PoisonError::into_inner) = Some(listener);
    }

    /// Adds a report and tells the listener.
    pub fn report(&self, report: AgentReport) {
        {
            let mut pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
            if pending.len() >= MAX_PENDING_AGENT_REPORTS {
                pending.pop_front();
            }
            pending.push_back(report);
        }
        let listener = self
            .listener
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(listener) = listener {
            listener();
        }
    }

    /// Removes and returns the waiting reports, oldest first.
    #[must_use]
    pub fn take(&self) -> Vec<AgentReport> {
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    fn report(report_id: u64) -> AgentReport {
        AgentReport {
            report_id,
            event: AgentHookEvent::TurnEnded,
        }
    }

    #[test]
    fn reports_are_taken_once_in_order_and_the_listener_is_told() {
        let feed = AgentHookFeed::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&calls);
        feed.set_listener(Arc::new(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }));
        feed.report(report(1));
        feed.report(report(2));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(feed.take(), vec![report(1), report(2)]);
        assert!(feed.take().is_empty());
    }

    #[test]
    fn the_oldest_reports_are_dropped_when_full() {
        let feed = AgentHookFeed::new();
        for id in 0..=MAX_PENDING_AGENT_REPORTS as u64 {
            feed.report(report(id));
        }
        let taken = feed.take();
        assert_eq!(taken.len(), MAX_PENDING_AGENT_REPORTS);
        assert_eq!(taken.first(), Some(&report(1)));
    }
}
