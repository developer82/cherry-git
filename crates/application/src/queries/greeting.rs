//! Queries behind the Welcome screen greeting.

use std::sync::Arc;

use cherry_git_domain::{DayPeriod, first_name, first_usable_name};

use crate::ports::local_clock::LocalClock;
use crate::ports::user_identity::UserIdentity;

/// Finds the first name to greet the user with, taken from the git
/// `user.name`, otherwise the OS account's full name, otherwise its login
/// name.
#[derive(Clone)]
pub struct LoadUserDisplayName {
    identity: Arc<dyn UserIdentity>,
}

impl LoadUserDisplayName {
    /// Creates the query with an injected identity source.
    #[must_use]
    pub fn new(identity: Arc<dyn UserIdentity>) -> Self {
        Self { identity }
    }

    /// Executes the query; `None` when no source has a usable name. May
    /// block: run off the UI thread.
    #[must_use]
    pub fn execute(&self) -> Option<String> {
        let identity = &self.identity;
        let sources: [&dyn Fn() -> Option<String>; 3] = [
            &|| identity.git_user_name(),
            &|| identity.os_full_name(),
            &|| identity.os_user_name(),
        ];
        first_usable_name(sources.into_iter().map(|source| source()))
            .map(|name| first_name(&name).to_owned())
    }
}

/// The current part of the day, from the local clock.
#[derive(Clone)]
pub struct CurrentDayPeriod {
    clock: Arc<dyn LocalClock>,
}

impl CurrentDayPeriod {
    /// Creates the query with an injected clock.
    #[must_use]
    pub fn new(clock: Arc<dyn LocalClock>) -> Self {
        Self { clock }
    }

    /// Executes the query. Cheap; safe on the UI thread.
    #[must_use]
    pub fn execute(&self) -> DayPeriod {
        DayPeriod::from_hour(self.clock.local_hour())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Hand-written fake recording which sources were asked.
    #[derive(Default)]
    struct FakeIdentity {
        git: Option<&'static str>,
        full: Option<&'static str>,
        user: Option<&'static str>,
        asked: Mutex<Vec<&'static str>>,
    }

    impl FakeIdentity {
        fn ask(&self, source: &'static str, value: Option<&'static str>) -> Option<String> {
            self.asked.lock().unwrap().push(source);
            value.map(str::to_owned)
        }
    }

    impl UserIdentity for FakeIdentity {
        fn git_user_name(&self) -> Option<String> {
            self.ask("git", self.git)
        }
        fn os_full_name(&self) -> Option<String> {
            self.ask("full", self.full)
        }
        fn os_user_name(&self) -> Option<String> {
            self.ask("user", self.user)
        }
    }

    fn resolve(identity: FakeIdentity) -> (Option<String>, Vec<&'static str>) {
        let identity = Arc::new(identity);
        let name = LoadUserDisplayName::new(Arc::clone(&identity) as _).execute();
        let asked = identity.asked.lock().unwrap().clone();
        (name, asked)
    }

    #[test]
    fn prefers_the_git_name_without_asking_the_os() {
        let (name, asked) = resolve(FakeIdentity {
            git: Some("Ada Lovelace"),
            full: Some("Ada L."),
            user: Some("ada"),
            ..FakeIdentity::default()
        });
        assert_eq!(name.as_deref(), Some("Ada"));
        assert_eq!(asked, ["git"]);
    }

    #[test]
    fn falls_back_to_the_os_full_name() {
        let (name, asked) = resolve(FakeIdentity {
            git: Some("   "),
            full: Some("Ada L."),
            user: Some("ada"),
            ..FakeIdentity::default()
        });
        assert_eq!(name.as_deref(), Some("Ada"));
        assert_eq!(asked, ["git", "full"]);
    }

    #[test]
    fn falls_back_to_the_os_user_name() {
        let (name, asked) = resolve(FakeIdentity {
            user: Some("ada"),
            ..FakeIdentity::default()
        });
        assert_eq!(name.as_deref(), Some("ada"));
        assert_eq!(asked, ["git", "full", "user"]);
    }

    #[test]
    fn has_no_name_when_every_source_is_empty() {
        let (name, asked) = resolve(FakeIdentity::default());
        assert_eq!(name, None);
        assert_eq!(asked, ["git", "full", "user"]);
    }

    struct FixedClock(u8);

    impl LocalClock for FixedClock {
        fn local_hour(&self) -> u8 {
            self.0
        }
    }

    #[test]
    fn day_period_follows_the_local_hour() {
        let period = |hour| CurrentDayPeriod::new(Arc::new(FixedClock(hour))).execute();
        assert_eq!(period(9), DayPeriod::Morning);
        assert_eq!(period(14), DayPeriod::Afternoon);
        assert_eq!(period(19), DayPeriod::Evening);
        assert_eq!(period(2), DayPeriod::Night);
    }
}
