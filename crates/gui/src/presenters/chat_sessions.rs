//! The chat history menu: saved conversations of the open repository,
//! filtered by what the user types, with how long ago each changed.

use std::time::{Duration, SystemTime};

use cherry_git_application::{ChatSessionId, ChatSessionSummary};

use crate::view_models::{ChatAge, ChatSessionRowView, ChatSessionsView};

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const WEEK: u64 = 7 * DAY;
const MONTH: u64 = 30 * DAY;
const YEAR: u64 = 365 * DAY;

/// The rows of `sessions` whose title contains `query` (ignoring case and
/// surrounding spaces), `current` marked, ages counted up to `now`.
pub(crate) fn present_chat_sessions(
    sessions: &[ChatSessionSummary],
    query: &str,
    current: Option<&ChatSessionId>,
    now: SystemTime,
) -> ChatSessionsView {
    let query = query.trim().to_lowercase();
    let rows = sessions
        .iter()
        .filter(|session| query.is_empty() || session.title.to_lowercase().contains(&query))
        .map(|session| ChatSessionRowView {
            id: session.id.as_str().to_owned(),
            title: session.title.clone(),
            age: chat_age(now.duration_since(session.updated).unwrap_or_default()),
            current: current == Some(&session.id),
        })
        .collect();
    ChatSessionsView {
        rows,
        any: !sessions.is_empty(),
    }
}

/// `elapsed` in the largest whole unit that fits.
pub(crate) fn chat_age(elapsed: Duration) -> ChatAge {
    let seconds = elapsed.as_secs();
    match seconds {
        s if s < MINUTE => ChatAge::JustNow,
        s if s < HOUR => ChatAge::Minutes(s / MINUTE),
        s if s < DAY => ChatAge::Hours(s / HOUR),
        s if s < WEEK => ChatAge::Days(s / DAY),
        s if s < MONTH => ChatAge::Weeks(s / WEEK),
        s if s < YEAR => ChatAge::Months(s / MONTH),
        s => ChatAge::Years(s / YEAR),
    }
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use super::*;

    fn session(id: &str, title: &str, updated: u64) -> ChatSessionSummary {
        ChatSessionSummary {
            id: ChatSessionId::parse(id).unwrap(),
            title: title.into(),
            created: UNIX_EPOCH,
            updated: UNIX_EPOCH + Duration::from_secs(updated),
            turns: 4,
        }
    }

    #[test]
    fn ages_use_the_largest_whole_unit() {
        let age = |seconds| chat_age(Duration::from_secs(seconds));
        assert_eq!(age(0), ChatAge::JustNow);
        assert_eq!(age(59), ChatAge::JustNow);
        assert_eq!(age(60), ChatAge::Minutes(1));
        assert_eq!(age(HOUR - 1), ChatAge::Minutes(59));
        assert_eq!(age(HOUR), ChatAge::Hours(1));
        assert_eq!(age(DAY * 2), ChatAge::Days(2));
        assert_eq!(age(WEEK * 3), ChatAge::Weeks(3));
        assert_eq!(age(MONTH * 2), ChatAge::Months(2));
        assert_eq!(age(YEAR * 3), ChatAge::Years(3));
    }

    #[test]
    fn rows_are_filtered_and_mark_the_current_conversation() {
        let sessions = [
            session("b", "Fix the Rebase", 1_000),
            session("a", "Explain commit", 400),
        ];
        let now = UNIX_EPOCH + Duration::from_secs(1_000 + 2 * HOUR);
        let current = ChatSessionId::parse("a").unwrap();
        let view = present_chat_sessions(&sessions, "", Some(&current), now);
        assert!(view.any);
        assert_eq!(view.rows.len(), 2);
        assert_eq!(view.rows[0].id, "b");
        assert_eq!(view.rows[0].age, ChatAge::Hours(2));
        assert!(!view.rows[0].current);
        assert!(view.rows[1].current);

        let filtered = present_chat_sessions(&sessions, "  rebase ", None, now);
        assert_eq!(filtered.rows.len(), 1);
        assert_eq!(filtered.rows[0].title, "Fix the Rebase");
        let none = present_chat_sessions(&sessions, "push", None, now);
        assert!(none.rows.is_empty());
        assert!(none.any);
        assert!(!present_chat_sessions(&[], "", None, now).any);

        // A clock that moved back shows "just now".
        let past = present_chat_sessions(&sessions, "", None, UNIX_EPOCH);
        assert_eq!(past.rows[0].age, ChatAge::JustNow);
    }
}
