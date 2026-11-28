//! Who the user is and what time it is for them: adapters for the
//! [`UserIdentity`] and [`LocalClock`] ports.
//!
//! The OS lookups go through `whoami` and `chrono`, which hide the per-OS
//! system calls behind one interface on macOS, Linux, and Windows.

use cherry_git_application::{GitError, LocalClock, UserIdentity, WallClock};
use chrono::Timelike;

use crate::git::GitCli;

/// The user's names from git and the operating system.
#[derive(Debug, Clone, Default)]
pub struct SystemUserIdentity {
    git: GitCli,
}

impl SystemUserIdentity {
    /// Reads the git name with `git`.
    #[must_use]
    pub fn new(git: GitCli) -> Self {
        Self { git }
    }
}

impl UserIdentity for SystemUserIdentity {
    fn git_user_name(&self) -> Option<String> {
        match self.git.configured_user_name() {
            Ok(name) => name,
            Err(GitError::GitNotFound) => {
                tracing::debug!("git not found; no git user name");
                None
            }
            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "could not read the git user name"
                );
                None
            }
        }
    }

    fn os_full_name(&self) -> Option<String> {
        let full = whoami::realname().ok();
        let login = whoami::username().ok();
        full_name(full, login.as_deref())
    }

    fn os_user_name(&self) -> Option<String> {
        whoami::username()
            .ok()
            .or_else(|| login_from_env(|key| std::env::var(key).ok()))
    }
}

/// `full` unless it is just the login name: on Unix, accounts without a
/// recorded full name report their login name instead.
fn full_name(full: Option<String>, login: Option<&str>) -> Option<String> {
    full.filter(|full| Some(full.trim()) != login)
}

/// The login name from the environment (`USER` on Unix, `USERNAME` on
/// Windows), for when the OS lookup fails.
fn login_from_env(var: impl Fn(&str) -> Option<String>) -> Option<String> {
    ["USER", "USERNAME"]
        .into_iter()
        .filter_map(var)
        .find(|name| !name.trim().is_empty())
}

/// The system clock in the user's local time zone.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemLocalClock;

/// [`WallClock`] reading the system clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemWallClock;

impl WallClock for SystemWallClock {
    fn now(&self) -> std::time::SystemTime {
        std::time::SystemTime::now()
    }
}

impl LocalClock for SystemLocalClock {
    fn local_hour(&self) -> u8 {
        // `hour()` is always 0–23.
        u8::try_from(chrono::Local::now().hour()).unwrap_or_default()
    }

    fn utc_offset_minutes(&self) -> i32 {
        chrono::Local::now().offset().local_minus_utc() / 60
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_name_is_kept_when_it_differs_from_the_login() {
        let name = full_name(Some("Ada Lovelace".to_owned()), Some("ada"));
        assert_eq!(name.as_deref(), Some("Ada Lovelace"));
    }

    #[test]
    fn full_name_equal_to_the_login_is_not_a_full_name() {
        assert_eq!(full_name(Some("ada".to_owned()), Some("ada")), None);
        assert_eq!(full_name(None, Some("ada")), None);
    }

    #[test]
    fn full_name_is_kept_when_the_login_is_unknown() {
        assert_eq!(
            full_name(Some("Ada".to_owned()), None).as_deref(),
            Some("Ada")
        );
    }

    #[test]
    fn login_from_env_prefers_user_then_username() {
        let env = |key: &str| match key {
            "USER" => Some("ada".to_owned()),
            "USERNAME" => Some("ADA-PC".to_owned()),
            _ => None,
        };
        assert_eq!(login_from_env(env).as_deref(), Some("ada"));
        let windows = |key: &str| (key == "USERNAME").then(|| "ada".to_owned());
        assert_eq!(login_from_env(windows).as_deref(), Some("ada"));
        let blank = |key: &str| (key == "USER").then(|| " ".to_owned());
        assert_eq!(login_from_env(blank), None);
    }

    #[test]
    fn local_hour_is_within_a_day() {
        assert!(SystemLocalClock.local_hour() < 24);
    }

    #[test]
    fn wall_clock_reads_the_system_time() {
        let before = std::time::SystemTime::now();
        assert!(SystemWallClock.now() >= before);
    }

    #[test]
    fn os_user_name_is_available_on_this_machine() {
        let name = SystemUserIdentity::default().os_user_name();
        assert!(name.is_some_and(|name| !name.trim().is_empty()));
    }

    #[test]
    fn missing_git_gives_no_git_user_name() {
        let identity =
            SystemUserIdentity::new(GitCli::with_program("cherry-git-no-such-git-binary"));
        assert_eq!(identity.git_user_name(), None);
    }
}
