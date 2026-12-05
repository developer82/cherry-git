//! Presents the recent repositories on the Settings dialog's History page.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use cherry_git_domain::{RecentRepositories, repository_display_name};

use crate::presenters::chat_sessions::chat_age;
use crate::presenters::sidebar::repo_initials;
use crate::view_models::{RecentHistoryRow, RecentHistoryView};

/// What is known about a recent repository beyond its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HistoryDetails {
    /// Whether it could be read.
    pub available: bool,
    /// When its checked-out commit was made.
    pub last_commit: Option<SystemTime>,
}

/// Input of [`present_recent_history`].
pub struct RecentHistoryInput<'a> {
    /// The recent repositories.
    pub recent: &'a RecentRepositories,
    /// Details read so far, by repository path.
    pub details: &'a HashMap<PathBuf, HistoryDetails>,
    /// The open repository, if any.
    pub current: Option<&'a Path>,
    /// Whether details are being read.
    pub loading: bool,
    /// Whether a change is being saved.
    pub busy: bool,
    /// The current time.
    pub now: SystemTime,
}

/// The History page for `input`.
#[must_use]
pub fn present_recent_history(input: &RecentHistoryInput<'_>) -> RecentHistoryView {
    let mut pinned_index = 0;
    let rows = input
        .recent
        .iter()
        .map(|path| {
            let name = repository_display_name(path);
            let details = input.details.get(path);
            let pinned = input.recent.is_pinned(path);
            let row = RecentHistoryRow {
                initials: repo_initials(&name),
                name,
                path: path.display().to_string(),
                pinned,
                pinned_index,
                current: Some(path) == input.current,
                available: details.map(|details| details.available),
                last_commit: details
                    .and_then(|details| details.last_commit)
                    .map(|time| chat_age(input.now.duration_since(time).unwrap_or_default())),
            };
            if pinned {
                pinned_index += 1;
            }
            row
        })
        .collect();
    RecentHistoryView {
        rows,
        pinned_count: input.recent.pinned_count(),
        loading: input.loading,
        busy: input.busy,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;
    use crate::view_models::ChatAge;

    #[test]
    fn rows_list_pinned_repositories_first_with_their_details() {
        let recent = RecentRepositories::from_entries(
            [
                PathBuf::from("/code/pinned-one"),
                PathBuf::from("/code/two"),
            ],
            [PathBuf::from("/code/alpha"), PathBuf::from("/gone")],
            None,
        );
        let now = UNIX_EPOCH + Duration::from_secs(10 * 86_400);
        let details = HashMap::from([
            (
                PathBuf::from("/code/two"),
                HistoryDetails {
                    available: true,
                    last_commit: Some(UNIX_EPOCH + Duration::from_secs(7 * 86_400)),
                },
            ),
            (
                PathBuf::from("/code/alpha"),
                HistoryDetails {
                    available: true,
                    last_commit: None,
                },
            ),
            (
                PathBuf::from("/gone"),
                HistoryDetails {
                    available: false,
                    last_commit: None,
                },
            ),
        ]);
        let view = present_recent_history(&RecentHistoryInput {
            recent: &recent,
            details: &details,
            current: Some(Path::new("/code/alpha")),
            loading: true,
            busy: false,
            now,
        });
        assert_eq!(view.pinned_count, 2);
        assert!(view.loading);
        assert!(!view.busy);
        let first = &view.rows[0];
        assert_eq!(first.name, "pinned-one");
        assert_eq!(first.initials, repo_initials("pinned-one"));
        assert!(first.pinned);
        assert_eq!(first.pinned_index, 0);
        assert_eq!(first.available, None);
        assert_eq!(first.last_commit, None);
        let second = &view.rows[1];
        assert_eq!(second.pinned_index, 1);
        assert_eq!(second.available, Some(true));
        assert_eq!(second.last_commit, Some(ChatAge::Days(3)));
        let third = &view.rows[2];
        assert!(!third.pinned);
        assert!(third.current);
        assert_eq!(third.path, Path::new("/code/alpha").display().to_string());
        assert_eq!(view.rows[3].available, Some(false));
        assert!(!view.rows[3].current);
    }

    #[test]
    fn a_commit_in_the_future_is_just_now() {
        let recent = RecentRepositories::from_paths([PathBuf::from("/a")]);
        let details = HashMap::from([(
            PathBuf::from("/a"),
            HistoryDetails {
                available: true,
                last_commit: Some(UNIX_EPOCH + Duration::from_secs(100)),
            },
        )]);
        let view = present_recent_history(&RecentHistoryInput {
            recent: &recent,
            details: &details,
            current: None,
            loading: false,
            busy: true,
            now: UNIX_EPOCH,
        });
        assert_eq!(view.rows[0].last_commit, Some(ChatAge::JustNow));
        assert!(view.busy);
        assert_eq!(view.pinned_count, 0);
    }
}
