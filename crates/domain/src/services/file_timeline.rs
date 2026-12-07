//! Lays out a file's history as a timeline chart: one lane per author, a
//! dot per commit placed by its date and sized by the lines it changed,
//! with bars for the lines it added and deleted, and labelled ticks along
//! the time axis.
//!
//! Positions are fractions (0 to 1) of the chart's width; the UI scales
//! them. Time runs from left to right (the UI mirrors it for right-to-left
//! languages).

use std::collections::HashMap;

use crate::entities::file_history::FileHistoryEntry;
use crate::services::insights::calendar::{
    SECONDS_PER_DAY, civil_from_days, days_from_civil, month_start, next_month_start, week_start,
};

/// Most lanes the chart shows; with more authors, the least active ones
/// share the last lane ("Others").
pub const MAX_TIMELINE_LANES: usize = 8;

/// The smallest dot, as a fraction of the largest (so one-line changes
/// stay visible and clickable).
pub const MIN_DOT_FRACTION: f32 = 0.3;

/// How far back the timeline reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimelineRange {
    /// The last 30 days.
    Month,
    /// The last 182 days.
    HalfYear,
    /// The last 365 days.
    Year,
    /// The whole history.
    #[default]
    All,
}

impl TimelineRange {
    /// Days the range covers, `None` for the whole history.
    #[must_use]
    pub const fn days(self) -> Option<i64> {
        match self {
            Self::Month => Some(30),
            Self::HalfYear => Some(182),
            Self::Year => Some(365),
            Self::All => None,
        }
    }
}

/// An author's lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineLane {
    /// The author's name; empty for the shared "Others" lane.
    pub author: String,
    /// Commits in the lane within the range.
    pub commits: usize,
    /// Whether this is the shared lane of the least active authors.
    pub others: bool,
}

/// One commit on the chart.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelinePoint {
    /// Index of the commit in the history given to [`layout_timeline`].
    pub entry: usize,
    /// Index of its lane.
    pub lane: usize,
    /// Position along the time axis, 0 (start) to 1 (end).
    pub x: f32,
    /// Dot size, [`MIN_DOT_FRACTION`] to 1 (the commit changing the most
    /// lines).
    pub size: f32,
    /// Bar heights for the lines added and deleted, 0 to 1 (1: the most
    /// any commit in range added or deleted).
    pub added: f32,
    pub deleted: f32,
}

/// What a tick on the time axis marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickUnit {
    /// The start of a week; labelled `MM-DD`.
    Week,
    /// The start of a month; labelled `YYYY-MM`.
    Month,
    /// The start of a year; labelled `YYYY`.
    Year,
}

/// A labelled tick on the time axis.
#[derive(Debug, Clone, PartialEq)]
pub struct TimelineTick {
    /// Position along the time axis, 0 to 1.
    pub x: f32,
    /// The label (digits and `-`, the same in every language).
    pub label: String,
}

/// The chart of a file's history.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Timeline {
    /// Lanes, most active author first; "Others" last.
    pub lanes: Vec<TimelineLane>,
    /// Commits within the range, oldest first.
    pub points: Vec<TimelinePoint>,
    /// Ticks along the time axis.
    pub ticks: Vec<TimelineTick>,
    /// The time axis: seconds since the epoch at its start and end.
    pub start: i64,
    pub end: i64,
}

impl Timeline {
    /// Where moment `time` (seconds since the epoch) falls on the time
    /// axis, 0 to 1 (clamped).
    #[must_use]
    pub fn position(&self, time: i64) -> f32 {
        fraction(time, self.start, self.end)
    }
}

/// Lays out `history` (newest first, as git lists it) for `range`, ending
/// at `now` (seconds since the epoch).
#[must_use]
pub fn layout_timeline(history: &[FileHistoryEntry], range: TimelineRange, now: i64) -> Timeline {
    let in_range: Vec<usize> = (0..history.len())
        .filter(|&index| match range.days() {
            Some(days) => history[index].authored.unix >= now - days * SECONDS_PER_DAY,
            None => true,
        })
        .collect();
    if in_range.is_empty() {
        return Timeline::default();
    }
    let (start, end) = axis(history, &in_range, range, now);
    let (lanes, lane_of) = lanes(history, &in_range);
    let largest = in_range
        .iter()
        .map(|&index| history[index].changed_lines())
        .max()
        .unwrap_or(0);
    let largest_side = in_range
        .iter()
        .map(|&index| history[index].additions.max(history[index].deletions))
        .max()
        .unwrap_or(0);
    let mut points: Vec<TimelinePoint> = in_range
        .iter()
        .map(|&index| {
            let entry = &history[index];
            TimelinePoint {
                entry: index,
                lane: lane_of[&entry.author.key()],
                x: fraction(entry.authored.unix, start, end),
                size: dot_size(entry.changed_lines(), largest),
                added: ratio(entry.additions, largest_side),
                deleted: ratio(entry.deletions, largest_side),
            }
        })
        .collect();
    points.reverse();
    Timeline {
        lanes,
        points,
        ticks: ticks(start, end),
        start,
        end,
    }
}

/// The time axis: the range's start (or the oldest commit's day, for the
/// whole history) to `now`, at least a day long.
fn axis(
    history: &[FileHistoryEntry],
    in_range: &[usize],
    range: TimelineRange,
    now: i64,
) -> (i64, i64) {
    let newest = in_range
        .iter()
        .map(|&index| history[index].authored.unix)
        .max()
        .unwrap_or(now);
    let oldest = in_range
        .iter()
        .map(|&index| history[index].authored.unix)
        .min()
        .unwrap_or(now);
    let end = now.max(newest);
    let start = match range.days() {
        Some(days) => end - days * SECONDS_PER_DAY,
        None => oldest.div_euclid(SECONDS_PER_DAY) * SECONDS_PER_DAY,
    };
    if end - start < SECONDS_PER_DAY {
        (end - SECONDS_PER_DAY, end)
    } else {
        (start, end)
    }
}

/// Lanes by author, most commits first (ties by name), and each author
/// key's lane. Past [`MAX_TIMELINE_LANES`] the rest share an "Others" lane.
fn lanes(
    history: &[FileHistoryEntry],
    in_range: &[usize],
) -> (Vec<TimelineLane>, HashMap<String, usize>) {
    let mut authors: Vec<(String, String, usize)> = Vec::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for &index in in_range {
        let author = &history[index].author;
        let key = author.key();
        match seen.get(&key) {
            Some(&slot) => authors[slot].2 += 1,
            None => {
                seen.insert(key.clone(), authors.len());
                authors.push((key, author.name.clone(), 1));
            }
        }
    }
    authors.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(&b.1)));
    let own_lanes = if authors.len() > MAX_TIMELINE_LANES {
        MAX_TIMELINE_LANES - 1
    } else {
        authors.len()
    };
    let mut lanes = Vec::with_capacity(own_lanes + 1);
    let mut lane_of = HashMap::with_capacity(authors.len());
    for (position, (key, name, commits)) in authors.into_iter().enumerate() {
        if position < own_lanes {
            lane_of.insert(key, position);
            lanes.push(TimelineLane {
                author: name,
                commits,
                others: false,
            });
        } else {
            if lanes.len() == own_lanes {
                lanes.push(TimelineLane {
                    author: String::new(),
                    commits: 0,
                    others: true,
                });
            }
            lanes[own_lanes].commits += commits;
            lane_of.insert(key, own_lanes);
        }
    }
    (lanes, lane_of)
}

/// Ticks for the axis from `start` to `end`: weeks for up to about two
/// months, months for up to about two years, years beyond.
fn ticks(start: i64, end: i64) -> Vec<TimelineTick> {
    let span_days = (end - start) / SECONDS_PER_DAY;
    let unit = if span_days <= 62 {
        TickUnit::Week
    } else if span_days <= 731 {
        TickUnit::Month
    } else {
        TickUnit::Year
    };
    let first_day = start.div_euclid(SECONDS_PER_DAY);
    let last_day = end.div_euclid(SECONDS_PER_DAY);
    let mut day = match unit {
        TickUnit::Week => week_start(first_day),
        TickUnit::Month => month_start(first_day),
        TickUnit::Year => days_from_civil(civil_from_days(first_day).year, 1, 1),
    };
    let mut ticks = Vec::new();
    while day <= last_day {
        let time = day * SECONDS_PER_DAY;
        if time >= start {
            let date = civil_from_days(day);
            let label = match unit {
                TickUnit::Week => format!("{:02}-{:02}", date.month, date.day),
                TickUnit::Month => format!("{:04}-{:02}", date.year, date.month),
                TickUnit::Year => format!("{:04}", date.year),
            };
            ticks.push(TimelineTick {
                x: fraction(time, start, end),
                label,
            });
        }
        day = match unit {
            TickUnit::Week => day + 7,
            TickUnit::Month => next_month_start(day),
            TickUnit::Year => days_from_civil(civil_from_days(day).year + 1, 1, 1),
        };
    }
    ticks
}

#[allow(clippy::cast_precision_loss)]
fn fraction(time: i64, start: i64, end: i64) -> f32 {
    if end <= start {
        return 1.0;
    }
    let offset = (time - start).clamp(0, end - start);
    (offset as f64 / (end - start) as f64) as f32
}

#[allow(clippy::cast_precision_loss)]
fn ratio(value: u32, largest: u32) -> f32 {
    if largest == 0 {
        0.0
    } else {
        (f64::from(value) / f64::from(largest)) as f32
    }
}

/// Dot size by area: the square root of the lines changed, relative to the
/// largest commit, never below [`MIN_DOT_FRACTION`].
#[allow(clippy::cast_possible_truncation)]
fn dot_size(changed: u32, largest: u32) -> f32 {
    if largest == 0 {
        return MIN_DOT_FRACTION;
    }
    let size = (f64::from(changed) / f64::from(largest)).sqrt() as f32;
    size.max(MIN_DOT_FRACTION)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::change_details::ChangeKind;
    use crate::entities::insights::Identity;
    use crate::services::insights::calendar::LocalTime;

    const DAY: i64 = SECONDS_PER_DAY;
    /// 2024-06-01 00:00 UTC.
    const NOW: i64 = 1_717_200_000;

    fn entry(author: &str, unix: i64, additions: u32, deletions: u32) -> FileHistoryEntry {
        FileHistoryEntry {
            id: format!("{author}{unix}"),
            short_id: String::new(),
            subject: String::new(),
            author: Identity::new(author, format!("{author}@x")),
            authored: LocalTime::new(unix, 0),
            path: "a".into(),
            old_path: None,
            change: ChangeKind::Modified,
            additions,
            deletions,
        }
    }

    #[test]
    fn an_empty_history_has_an_empty_chart() {
        assert_eq!(
            layout_timeline(&[], TimelineRange::All, NOW),
            Timeline::default()
        );
    }

    #[test]
    fn points_are_placed_by_date_oldest_first() {
        let history = [entry("ann", NOW, 10, 0), entry("ann", NOW - 10 * DAY, 1, 1)];
        let timeline = layout_timeline(&history, TimelineRange::Month, NOW);
        assert_eq!(timeline.points.len(), 2);
        assert_eq!(timeline.points[0].entry, 1);
        assert_eq!(timeline.points[1].entry, 0);
        assert!((timeline.points[1].x - 1.0).abs() < 1e-6);
        assert!((timeline.points[0].x - 20.0 / 30.0).abs() < 1e-3);
    }

    #[test]
    fn the_range_leaves_older_commits_out() {
        let history = [
            entry("ann", NOW - DAY, 1, 0),
            entry("ann", NOW - 40 * DAY, 1, 0),
        ];
        assert_eq!(
            layout_timeline(&history, TimelineRange::Month, NOW)
                .points
                .len(),
            1
        );
        assert_eq!(
            layout_timeline(&history, TimelineRange::HalfYear, NOW)
                .points
                .len(),
            2
        );
        assert!(
            layout_timeline(
                &[entry("ann", NOW - 400 * DAY, 1, 0)],
                TimelineRange::Year,
                NOW
            )
            .points
            .is_empty()
        );
    }

    #[test]
    fn the_whole_history_starts_on_the_oldest_day() {
        let history = [entry("ann", NOW - 3 * DAY + 500, 1, 0)];
        let timeline = layout_timeline(&history, TimelineRange::All, NOW);
        assert_eq!(timeline.start, NOW - 3 * DAY);
        assert_eq!(timeline.end, NOW);
        assert!(timeline.position(NOW - 10 * DAY).abs() < 1e-6);
    }

    #[test]
    fn a_single_moment_still_spans_a_day() {
        let history = [entry("ann", NOW, 1, 0)];
        let timeline = layout_timeline(&history, TimelineRange::All, NOW);
        assert_eq!(timeline.end - timeline.start, DAY);
    }

    #[test]
    fn dots_and_bars_scale_with_the_lines_changed() {
        let history = [
            entry("ann", NOW, 100, 0),
            entry("ann", NOW - DAY, 25, 0),
            entry("ann", NOW - 2 * DAY, 0, 1),
        ];
        let timeline = layout_timeline(&history, TimelineRange::All, NOW);
        let size = |entry: usize| {
            timeline
                .points
                .iter()
                .find(|point| point.entry == entry)
                .unwrap()
                .clone()
        };
        assert!((size(0).size - 1.0).abs() < 1e-6);
        assert!((size(1).size - 0.5).abs() < 1e-6);
        assert!((size(2).size - MIN_DOT_FRACTION).abs() < 1e-6);
        assert!((size(1).added - 0.25).abs() < 1e-6);
        assert!((size(2).deleted - 0.01).abs() < 1e-6);
    }

    #[test]
    fn lanes_follow_activity_and_group_the_rest() {
        let mut history = Vec::new();
        for (index, author) in ["a", "b", "c", "d", "e", "f", "g", "h", "i"]
            .iter()
            .enumerate()
        {
            for count in 0..=index {
                let offset = i64::try_from(index * 10 + count).unwrap();
                history.push(entry(author, NOW - offset * 3600, 1, 0));
            }
        }
        let timeline = layout_timeline(&history, TimelineRange::All, NOW);
        assert_eq!(timeline.lanes.len(), MAX_TIMELINE_LANES);
        assert_eq!(timeline.lanes[0].author, "i");
        assert_eq!(timeline.lanes[0].commits, 9);
        let others = timeline.lanes.last().unwrap();
        assert!(others.others);
        // "a" (1 commit) and "b" (2 commits) share the last lane.
        assert_eq!(others.commits, 3);
        assert!(
            timeline
                .points
                .iter()
                .all(|point| point.lane < MAX_TIMELINE_LANES)
        );
    }

    #[test]
    fn the_same_author_with_another_case_shares_a_lane() {
        let mut other = entry("ann", NOW - DAY, 1, 0);
        other.author.email = "ANN@X".into();
        let history = [entry("ann", NOW, 1, 0), other];
        assert_eq!(
            layout_timeline(&history, TimelineRange::All, NOW)
                .lanes
                .len(),
            1
        );
    }

    #[test]
    fn ticks_match_the_span() {
        let month = layout_timeline(&[entry("a", NOW, 1, 0)], TimelineRange::Month, NOW);
        assert!(month.ticks.len() >= 4);
        assert!(month.ticks.iter().all(|tick| tick.label.len() == 5));
        let year = layout_timeline(&[entry("a", NOW, 1, 0)], TimelineRange::Year, NOW);
        assert!(year.ticks.iter().any(|tick| tick.label == "2024-01"));
        let all = layout_timeline(
            &[entry("a", NOW, 1, 0), entry("a", NOW - 1500 * DAY, 1, 0)],
            TimelineRange::All,
            NOW,
        );
        assert!(all.ticks.iter().any(|tick| tick.label == "2022"));
        assert!(all.ticks.iter().all(|tick| (0.0..=1.0).contains(&tick.x)));
    }
}
