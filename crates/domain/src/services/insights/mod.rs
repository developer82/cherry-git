//! Repository insights: pure summaries of [`InsightData`] for the
//! dashboard.
//!
//! [`build_report`] runs every section. Each module summarizes one topic and
//! can be tested on its own. Days are counted in the viewer's time zone
//! (the `now` passed in), so "today" and the chart buckets match the
//! viewer's calendar; hours of the day (punch card, habits) use each
//! author's own time zone.

pub mod activity;
pub mod ai_assist;
pub mod branches;
pub mod calendar;
pub mod commit_quality;
pub mod contributors;
pub mod files;
pub mod habits;
pub mod overview;
pub mod ownership;

use crate::entities::insights::{CommitRecord, InsightData};
use crate::value_objects::insight_range::{BucketSize, InsightRange};
use calendar::LocalTime;

pub use activity::{Activity, ActivityPoint, HEATMAP_WEEKS, Heatmap};
pub use ai_assist::{AiAssist, agent_of};
pub use branches::{BranchInsight, BranchInsights, Releases, STALE_BRANCH_DAYS};
pub use commit_quality::{
    COMMIT_SIZE_BUCKETS, CommitQuality, CommitType, LargeCommit, SignatureSummary, commit_type_of,
};
pub use contributors::{Contributor, Contributors};
pub use files::{Coupling, FileActivity, FileInsights, LanguageShare};
pub use habits::Habits;
pub use overview::Overview;
pub use ownership::{DirectoryOwner, Ownership};

/// The days a report covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportWindow {
    /// The requested range.
    pub range: InsightRange,
    /// Today, in days since 1970-01-01 (viewer's time zone).
    pub today: i64,
    /// First day of the range.
    pub start_day: i64,
    /// The viewer's UTC offset, in minutes.
    pub utc_offset_minutes: i32,
    /// Length of one chart point.
    pub bucket: BucketSize,
}

impl ReportWindow {
    /// The window of `range` ending at `now`, starting at the oldest loaded
    /// commit for [`InsightRange::All`].
    #[must_use]
    pub fn new(range: InsightRange, now: LocalTime, data: &InsightData) -> Self {
        let today = now.day();
        let first_day = data
            .commits
            .iter()
            .map(|commit| LocalTime::new(commit.authored.unix, now.utc_offset_minutes).day())
            .min();
        let start_day = range.start_day(today, first_day);
        Self {
            range,
            today,
            start_day,
            utc_offset_minutes: now.utc_offset_minutes,
            bucket: range.bucket_size(today - start_day + 1),
        }
    }

    /// The viewer's day on which `commit` was authored.
    #[must_use]
    pub fn day_of(&self, commit: &CommitRecord) -> i64 {
        LocalTime::new(commit.authored.unix, self.utc_offset_minutes).day()
    }

    /// The viewer's day of the moment `unix`.
    #[must_use]
    pub fn day_of_time(&self, unix: i64) -> i64 {
        LocalTime::new(unix, self.utc_offset_minutes).day()
    }

    /// Whether `commit` was authored within the window.
    #[must_use]
    pub fn contains(&self, commit: &CommitRecord) -> bool {
        let day = self.day_of(commit);
        day >= self.start_day && day <= self.today
    }

    /// The equally long period just before this one, or `None` for the
    /// whole history.
    #[must_use]
    pub fn previous(&self) -> Option<(i64, i64)> {
        let days = self.range.days()?;
        Some((self.start_day - days, self.start_day - 1))
    }

    /// The commits within the window.
    pub fn commits<'a>(
        &'a self,
        data: &'a InsightData,
    ) -> impl Iterator<Item = &'a CommitRecord> + 'a {
        data.commits.iter().filter(|commit| self.contains(commit))
    }
}

/// Every dashboard section for one range.
#[derive(Debug, Clone, PartialEq)]
pub struct DashboardReport {
    /// The days covered.
    pub window: ReportWindow,
    /// All-time totals.
    pub overview: Overview,
    /// Commit activity over time.
    pub activity: Activity,
    /// Who contributed.
    pub contributors: Contributors,
    /// Commits made with AI agents.
    pub ai_assist: AiAssist,
    /// Code, files, and hotspots.
    pub files: FileInsights,
    /// Branch health.
    pub branches: BranchInsights,
    /// Tags and releases.
    pub releases: Releases,
    /// Commit message conventions and sizes.
    pub quality: CommitQuality,
    /// When people work.
    pub habits: Habits,
}

/// Summarizes `data` over `range` as seen at `now`. `habits_author` (an
/// [`Identity::key`](crate::entities::insights::Identity::key)) limits the
/// working-hours section to one person.
#[must_use]
pub fn build_report(
    data: &InsightData,
    range: InsightRange,
    now: LocalTime,
    habits_author: Option<&str>,
) -> DashboardReport {
    let window = ReportWindow::new(range, now, data);
    DashboardReport {
        window,
        overview: overview::overview(data, &window),
        activity: activity::activity(data, &window),
        contributors: contributors::contributors(data, &window),
        ai_assist: ai_assist::ai_assist(data, &window),
        files: files::file_insights(data, &window),
        branches: branches::branch_insights(data, &window),
        releases: branches::releases(data, &window),
        quality: commit_quality::commit_quality(data, &window),
        habits: habits::habits(data, &window, habits_author),
    }
}

/// Shared builders for the insight tests.
#[cfg(test)]
pub(crate) mod test_support {
    use super::calendar::{LocalTime, SECONDS_PER_DAY, days_from_civil};
    use crate::entities::insights::{CommitRecord, FileStat, Identity};

    /// Noon UTC on a date.
    pub fn noon(year: i32, month: u8, day: u8) -> i64 {
        days_from_civil(year, month, day) * SECONDS_PER_DAY + 12 * 3_600
    }

    /// "Now" for the tests: 2026-11-27 12:00 UTC.
    pub fn now() -> LocalTime {
        LocalTime::new(noon(2026, 11, 27), 0)
    }

    /// A commit by `email` at `unix` (UTC) changing `files` (path, added,
    /// deleted).
    pub fn commit(
        email: &str,
        unix: i64,
        subject: &str,
        files: &[(&str, u32, u32)],
    ) -> CommitRecord {
        CommitRecord {
            id: format!("{unix:040x}"),
            parent_count: 1,
            author: Identity::new(email.split('@').next().unwrap_or(email), email),
            committer_email: email.to_owned(),
            authored: LocalTime::new(unix, 0),
            subject: subject.to_owned(),
            co_authors: Vec::new(),
            files: files
                .iter()
                .map(|(path, added, deleted)| FileStat {
                    path: (*path).to_owned(),
                    added: Some(*added),
                    deleted: Some(*deleted),
                })
                .collect(),
        }
    }

    /// `days` days before [`now`].
    pub fn days_ago(days: i64) -> i64 {
        now().unix - days * SECONDS_PER_DAY
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{commit, days_ago, now};
    use super::*;
    use crate::entities::insights::InsightData;

    fn data() -> InsightData {
        InsightData {
            commits: vec![
                commit("ada@example.org", days_ago(1), "feat: a", &[("a.rs", 5, 0)]),
                commit("ada@example.org", days_ago(40), "fix: b", &[("a.rs", 1, 1)]),
                commit("bob@example.org", days_ago(400), "init", &[("a.rs", 10, 0)]),
            ],
            total_commits: 3,
            ..InsightData::default()
        }
    }

    #[test]
    fn windows_cover_the_range_ending_today() {
        let data = data();
        let window = ReportWindow::new(InsightRange::Days30, now(), &data);
        assert_eq!(window.today - window.start_day, 29);
        assert_eq!(window.commits(&data).count(), 1);
        assert_eq!(
            window.previous(),
            Some((window.start_day - 30, window.start_day - 1))
        );
        assert_eq!(window.bucket, BucketSize::Day);
    }

    #[test]
    fn the_whole_history_starts_at_the_oldest_commit() {
        let data = data();
        let window = ReportWindow::new(InsightRange::All, now(), &data);
        assert_eq!(window.today - window.start_day, 400);
        assert_eq!(window.commits(&data).count(), 3);
        assert_eq!(window.previous(), None);
        assert_eq!(window.bucket, BucketSize::Week);
    }

    #[test]
    fn the_report_summarizes_every_section() {
        let report = build_report(&data(), InsightRange::Year, now(), None);
        assert_eq!(report.window.range, InsightRange::Year);
        assert_eq!(report.overview.total_commits, 3);
        assert_eq!(report.activity.commits, 2);
        assert_eq!(report.contributors.active, 1);
        assert_eq!(report.quality.commits, 2);
    }

    #[test]
    fn days_use_the_viewers_time_zone() {
        // 23:30 UTC yesterday is already today in UTC+2.
        let mut data = data();
        data.commits[0].authored = LocalTime::new(now().unix - 12 * 3_600 - 1_800, 0);
        let utc = ReportWindow::new(InsightRange::Days30, now(), &data);
        let east = ReportWindow::new(InsightRange::Days30, LocalTime::new(now().unix, 120), &data);
        assert_eq!(utc.today - utc.day_of(&data.commits[0]), 1);
        assert_eq!(east.today - east.day_of(&data.commits[0]), 0);
    }
}
