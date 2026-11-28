//! All-time repository totals for the dashboard header.

use super::ReportWindow;
use crate::entities::insights::{InsightData, ObjectStats};

/// All-time totals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Overview {
    /// Commits reachable from `HEAD`.
    pub total_commits: u64,
    /// Commits loaded for the statistics (at most the loading limit).
    pub loaded_commits: u64,
    /// Whether older commits were left out of the statistics.
    pub truncated: bool,
    /// Oldest loaded commit (Unix seconds); the first commit when not
    /// truncated.
    pub first_commit: Option<i64>,
    /// Newest commit (Unix seconds).
    pub last_commit: Option<i64>,
    /// Days from the oldest loaded commit to today.
    pub age_days: Option<i64>,
    /// Local branches.
    pub local_branches: usize,
    /// Remote-tracking branches.
    pub remote_branches: usize,
    /// Tags.
    pub tags: usize,
    /// Files in the `HEAD` tree.
    pub tracked_files: usize,
    /// Bytes of the files in the `HEAD` tree.
    pub tracked_bytes: u64,
    /// Object database totals.
    pub objects: ObjectStats,
}

/// Summarizes the repository as a whole.
#[must_use]
pub fn overview(data: &InsightData, window: &ReportWindow) -> Overview {
    let first_commit = data.commits.iter().map(|commit| commit.authored.unix).min();
    let last_commit = data.commits.iter().map(|commit| commit.authored.unix).max();
    Overview {
        total_commits: data.total_commits,
        loaded_commits: data.commits.len() as u64,
        truncated: data.is_truncated(),
        first_commit,
        last_commit,
        age_days: first_commit.map(|time| (window.today - window.day_of_time(time)).max(0)),
        local_branches: data
            .branches
            .iter()
            .filter(|branch| !branch.is_remote)
            .count(),
        remote_branches: data
            .branches
            .iter()
            .filter(|branch| branch.is_remote)
            .count(),
        tags: data.tags.len(),
        tracked_files: data.files.len(),
        tracked_bytes: data.files.iter().map(|file| file.size).sum(),
        objects: data.objects,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::insights::{BranchRecord, TagRecord, TrackedFile};
    use crate::entities::repository::UpstreamState;
    use crate::services::insights::test_support::{commit, days_ago, now};
    use crate::value_objects::insight_range::InsightRange;

    fn branch(name: &str, is_remote: bool) -> BranchRecord {
        BranchRecord {
            name: name.to_owned(),
            is_remote,
            is_head: false,
            last_commit_time: 0,
            last_author: String::new(),
            upstream: UpstreamState::None,
            merged: false,
            divergence: None,
        }
    }

    #[test]
    fn totals_count_history_refs_and_files() {
        let data = InsightData {
            commits: vec![
                commit("a@x", days_ago(1), "new", &[]),
                commit("a@x", days_ago(10), "old", &[]),
            ],
            total_commits: 7,
            branches: vec![branch("main", false), branch("origin/main", true)],
            tags: vec![TagRecord {
                name: "v1".to_owned(),
                time: 0,
            }],
            files: vec![
                TrackedFile {
                    path: "a".to_owned(),
                    size: 10,
                    lfs: false,
                },
                TrackedFile {
                    path: "b".to_owned(),
                    size: 5,
                    lfs: true,
                },
            ],
            ..InsightData::default()
        };
        let window = ReportWindow::new(InsightRange::Year, now(), &data);
        let overview = overview(&data, &window);
        assert_eq!(overview.total_commits, 7);
        assert_eq!(overview.loaded_commits, 2);
        assert!(overview.truncated);
        assert_eq!(overview.first_commit, Some(days_ago(10)));
        assert_eq!(overview.last_commit, Some(days_ago(1)));
        assert_eq!(overview.age_days, Some(10));
        assert_eq!((overview.local_branches, overview.remote_branches), (1, 1));
        assert_eq!(overview.tags, 1);
        assert_eq!((overview.tracked_files, overview.tracked_bytes), (2, 15));
    }

    #[test]
    fn an_empty_repository_has_no_dates() {
        let data = InsightData::default();
        let window = ReportWindow::new(InsightRange::Year, now(), &data);
        let overview = overview(&data, &window);
        assert_eq!(overview.first_commit, None);
        assert_eq!(overview.age_days, None);
        assert!(!overview.truncated);
    }
}
