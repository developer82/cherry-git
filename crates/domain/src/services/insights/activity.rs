//! Commit activity over time: the chart series, the contribution
//! calendar, the weekday-by-hour punch card, and streaks.

use std::collections::BTreeSet;

use super::ReportWindow;
use super::calendar::{month_start, next_month_start, week_start};
use crate::entities::insights::InsightData;
use crate::value_objects::insight_range::BucketSize;

/// Weeks shown by the contribution calendar (always the last year).
pub const HEATMAP_WEEKS: usize = 53;

/// Commits and changed lines of one chart point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ActivityPoint {
    /// First day of the point (days since 1970-01-01).
    pub start_day: i64,
    /// Commits authored.
    pub commits: u32,
    /// Lines added.
    pub lines_added: u64,
    /// Lines deleted.
    pub lines_deleted: u64,
}

/// Commits per day over the last [`HEATMAP_WEEKS`] weeks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Heatmap {
    /// The Monday of the first column.
    pub first_day: i64,
    /// Commits per day, one week (Monday to Sunday) after another.
    pub counts: Vec<u32>,
    /// Intensity of each day, 0 (none) to 4 (busiest).
    pub levels: Vec<u8>,
    /// The busiest day's commits.
    pub max: u32,
}

/// Commit activity in the report window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Activity {
    /// One point per [`BucketSize`] from the window start to today.
    pub series: Vec<ActivityPoint>,
    /// Commits in the window.
    pub commits: u32,
    /// Lines added in the window.
    pub lines_added: u64,
    /// Lines deleted in the window.
    pub lines_deleted: u64,
    /// Commits in the equally long period before, if the range is fixed.
    pub previous_commits: Option<u32>,
    /// Days with at least one commit in the window.
    pub active_days: u32,
    /// Longest run of consecutive days with commits (whole history).
    pub longest_streak: u32,
    /// Run of days with commits ending today or yesterday.
    pub current_streak: u32,
    /// The contribution calendar.
    pub heatmap: Heatmap,
    /// Commits by weekday (0 = Monday) and the author's local hour.
    pub punch_card: [[u32; 24]; 7],
}

/// Summarizes when commits were made.
#[must_use]
pub fn activity(data: &InsightData, window: &ReportWindow) -> Activity {
    let starts = bucket_starts(window);
    let mut series: Vec<ActivityPoint> = starts
        .iter()
        .map(|&start_day| ActivityPoint {
            start_day,
            ..ActivityPoint::default()
        })
        .collect();
    let mut punch_card = [[0_u32; 24]; 7];
    let mut active = BTreeSet::new();
    let mut all_days = BTreeSet::new();
    let mut previous_commits = window.previous().map(|_| 0_u32);

    for commit in &data.commits {
        let day = window.day_of(commit);
        all_days.insert(day);
        if let (Some((from, to)), Some(count)) = (window.previous(), previous_commits.as_mut())
            && day >= from
            && day <= to
        {
            *count += 1;
        }
        if !window.contains(commit) {
            continue;
        }
        active.insert(day);
        let index = starts
            .partition_point(|&start| start <= day)
            .saturating_sub(1);
        if let Some(point) = series.get_mut(index) {
            point.commits += 1;
            point.lines_added += commit.lines_added();
            point.lines_deleted += commit.lines_deleted();
        }
        let local = commit.authored;
        punch_card[usize::from(local.weekday())][usize::from(local.hour())] += 1;
    }

    let (longest_streak, current_streak) = streaks(&all_days, window.today);
    Activity {
        commits: series.iter().map(|point| point.commits).sum(),
        lines_added: series.iter().map(|point| point.lines_added).sum(),
        lines_deleted: series.iter().map(|point| point.lines_deleted).sum(),
        series,
        previous_commits,
        active_days: u32::try_from(active.len()).unwrap_or(u32::MAX),
        longest_streak,
        current_streak,
        heatmap: heatmap(data, window),
        punch_card,
    }
}

/// First day of every chart point from the window start to today.
fn bucket_starts(window: &ReportWindow) -> Vec<i64> {
    let mut starts = Vec::new();
    let mut day = match window.bucket {
        BucketSize::Day => window.start_day,
        BucketSize::Week => week_start(window.start_day),
        BucketSize::Month => month_start(window.start_day),
    };
    while day <= window.today {
        starts.push(day);
        day = match window.bucket {
            BucketSize::Day => day + 1,
            BucketSize::Week => day + 7,
            BucketSize::Month => next_month_start(day),
        };
    }
    starts
}

fn heatmap(data: &InsightData, window: &ReportWindow) -> Heatmap {
    let weeks = i64::try_from(HEATMAP_WEEKS).unwrap_or(53);
    let first_day = week_start(window.today) - (weeks - 1) * 7;
    let mut counts = vec![0_u32; HEATMAP_WEEKS * 7];
    for commit in &data.commits {
        let day = window.day_of(commit);
        if day < first_day || day > window.today {
            continue;
        }
        if let Some(count) = usize::try_from(day - first_day)
            .ok()
            .and_then(|index| counts.get_mut(index))
        {
            *count += 1;
        }
    }
    let max = counts.iter().copied().max().unwrap_or(0);
    let levels = counts.iter().map(|&count| level(count, max)).collect();
    Heatmap {
        first_day,
        counts,
        levels,
        max,
    }
}

/// Intensity 1–4 of `count` relative to the busiest day (0 for none).
fn level(count: u32, max: u32) -> u8 {
    if count == 0 || max == 0 {
        return 0;
    }
    let scaled = (u64::from(count) * 4).div_ceil(u64::from(max));
    u8::try_from(scaled.clamp(1, 4)).unwrap_or(4)
}

/// Longest run of consecutive days, and the run ending today or yesterday.
fn streaks(days: &BTreeSet<i64>, today: i64) -> (u32, u32) {
    let mut longest = 0_u32;
    let mut run = 0_u32;
    let mut previous: Option<i64> = None;
    for &day in days {
        run = if previous == Some(day - 1) {
            run + 1
        } else {
            1
        };
        longest = longest.max(run);
        previous = Some(day);
    }
    let mut current = 0_u32;
    let mut day = if days.contains(&today) {
        today
    } else {
        today - 1
    };
    while days.contains(&day) {
        current += 1;
        day -= 1;
    }
    (longest, current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::insights::calendar::{LocalTime, days_from_civil};
    use crate::services::insights::test_support::{commit, days_ago, noon, now};
    use crate::value_objects::insight_range::InsightRange;

    fn window(range: InsightRange, data: &InsightData) -> ReportWindow {
        ReportWindow::new(range, now(), data)
    }

    #[test]
    fn daily_points_count_commits_and_lines() {
        let data = InsightData {
            commits: vec![
                commit("a@x", days_ago(0), "a", &[("a.rs", 3, 1)]),
                commit("a@x", days_ago(0), "b", &[("a.rs", 2, 0)]),
                commit("b@x", days_ago(29), "c", &[("b.rs", 1, 4)]),
                commit("b@x", days_ago(31), "d", &[("b.rs", 9, 9)]),
            ],
            ..InsightData::default()
        };
        let activity = activity(&data, &window(InsightRange::Days30, &data));
        assert_eq!(activity.series.len(), 30);
        assert_eq!(activity.series[0].commits, 1);
        assert_eq!(activity.series[29].commits, 2);
        assert_eq!(activity.series[29].lines_added, 5);
        assert_eq!(activity.commits, 3);
        assert_eq!(activity.lines_added, 6);
        assert_eq!(activity.lines_deleted, 5);
        assert_eq!(activity.previous_commits, Some(1));
        assert_eq!(activity.active_days, 2);
    }

    #[test]
    fn weekly_points_start_on_monday() {
        let data = InsightData::default();
        let activity = activity(&data, &window(InsightRange::Days90, &data));
        assert!(
            activity
                .series
                .iter()
                .all(|point| super::super::calendar::weekday(point.start_day) == 0)
        );
        assert_eq!(
            activity.series.last().map(|p| p.start_day),
            Some(week_start(now().day()))
        );
        assert_eq!(activity.commits, 0);
    }

    #[test]
    fn monthly_points_start_on_the_first() {
        let data = InsightData {
            commits: vec![
                commit("a@x", noon(2020, 3, 15), "old", &[]),
                commit("a@x", noon(2026, 11, 2), "new", &[]),
            ],
            ..InsightData::default()
        };
        let activity = activity(&data, &window(InsightRange::All, &data));
        assert_eq!(activity.series[0].start_day, days_from_civil(2020, 3, 1));
        assert_eq!(
            activity.series.last().map(|p| p.start_day),
            Some(days_from_civil(2026, 11, 1))
        );
        assert_eq!(activity.series[0].commits, 1);
        assert_eq!(activity.series.last().map(|p| p.commits), Some(1));
        assert_eq!(activity.previous_commits, None);
    }

    #[test]
    fn the_heatmap_covers_the_last_year_with_relative_levels() {
        let data = InsightData {
            commits: vec![
                commit("a@x", days_ago(0), "a", &[]),
                commit("a@x", days_ago(0), "b", &[]),
                commit("a@x", days_ago(0), "c", &[]),
                commit("a@x", days_ago(0), "d", &[]),
                commit("a@x", days_ago(3), "e", &[]),
                commit("a@x", days_ago(800), "too old", &[]),
            ],
            ..InsightData::default()
        };
        let heatmap = activity(&data, &window(InsightRange::Days30, &data)).heatmap;
        assert_eq!(heatmap.counts.len(), HEATMAP_WEEKS * 7);
        assert_eq!(super::super::calendar::weekday(heatmap.first_day), 0);
        assert_eq!(heatmap.max, 4);
        let today = usize::try_from(now().day() - heatmap.first_day).unwrap();
        assert_eq!(heatmap.counts[today], 4);
        assert_eq!(heatmap.levels[today], 4);
        assert_eq!(heatmap.levels[today - 3], 1);
        assert_eq!(heatmap.counts.iter().sum::<u32>(), 5);
        assert_eq!(heatmap.levels[0], 0);
    }

    #[test]
    fn levels_scale_with_the_busiest_day() {
        assert_eq!(level(0, 10), 0);
        assert_eq!(level(1, 10), 1);
        assert_eq!(level(5, 10), 2);
        assert_eq!(level(8, 10), 4);
        assert_eq!(level(10, 10), 4);
        assert_eq!(level(3, 0), 0);
    }

    #[test]
    fn streaks_count_consecutive_days() {
        let today = 100;
        let days: BTreeSet<i64> = [90, 91, 92, 93, 98, 99].into_iter().collect();
        // Yesterday counts so a streak is not broken before today's commit.
        assert_eq!(streaks(&days, today), (4, 2));
        let with_today: BTreeSet<i64> = [99, 100].into_iter().collect();
        assert_eq!(streaks(&with_today, today), (2, 2));
        let broken: BTreeSet<i64> = [95].into_iter().collect();
        assert_eq!(streaks(&broken, today), (1, 0));
        assert_eq!(streaks(&BTreeSet::new(), today), (0, 0));
    }

    #[test]
    fn the_punch_card_uses_the_authors_local_hour() {
        // Friday 2026-11-27 12:00 UTC is 21:00 in UTC+9.
        let mut late = commit("a@x", now().unix, "late", &[]);
        late.authored = LocalTime::new(now().unix, 9 * 60);
        let data = InsightData {
            commits: vec![late, commit("b@x", now().unix, "noon", &[])],
            ..InsightData::default()
        };
        let card = activity(&data, &window(InsightRange::Days30, &data)).punch_card;
        assert_eq!(card[4][21], 1);
        assert_eq!(card[4][12], 1);
        assert_eq!(card.iter().flatten().sum::<u32>(), 2);
    }
}
