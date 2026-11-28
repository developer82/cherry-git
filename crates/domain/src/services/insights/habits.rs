//! When people work: hours of the day, weekends, and time zones.

use std::collections::{BTreeMap, HashMap};

use super::ReportWindow;
use crate::entities::insights::{Identity, InsightData};

/// Authors offered as filters.
const TOP_AUTHORS: usize = 12;

/// Working habits in the report window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Habits {
    /// The author the hours are limited to ([`Identity::key`]), if any.
    pub author: Option<String>,
    /// Authors with the most commits in the window, for filtering.
    pub authors: Vec<Identity>,
    /// Commits per local hour of the author (0–23).
    pub hours: [u32; 24],
    /// Commits made on Saturday or Sunday.
    pub weekend_commits: u32,
    /// Commits counted.
    pub commits: u32,
    /// Commits per author UTC offset (minutes), from west to east.
    pub utc_offsets: Vec<(i32, u32)>,
}

impl Habits {
    /// Share of commits made on weekends, 0 to 1.
    #[must_use]
    pub fn weekend_share(&self) -> f64 {
        if self.commits == 0 {
            0.0
        } else {
            f64::from(self.weekend_commits) / f64::from(self.commits)
        }
    }

    /// The busiest hour, if any commit was counted.
    #[must_use]
    pub fn peak_hour(&self) -> Option<u8> {
        if self.commits == 0 {
            return None;
        }
        (0_u8..24).max_by_key(|&hour| (self.hours[usize::from(hour)], std::cmp::Reverse(hour)))
    }
}

/// Summarizes when commits are made, for everyone or for `author` (an
/// [`Identity::key`]). Time zones are always for everyone.
#[must_use]
pub fn habits(data: &InsightData, window: &ReportWindow, author: Option<&str>) -> Habits {
    let mut habits = Habits {
        author: author.map(str::to_owned),
        ..Habits::default()
    };
    let mut offsets: BTreeMap<i32, u32> = BTreeMap::new();
    let mut authors: HashMap<String, (Identity, u32)> = HashMap::new();
    for commit in window.commits(data) {
        let key = commit.author.key();
        *offsets
            .entry(commit.authored.utc_offset_minutes)
            .or_default() += 1;
        authors
            .entry(key.clone())
            .or_insert_with(|| (commit.author.clone(), 0))
            .1 += 1;
        if author.is_some_and(|wanted| wanted != key) {
            continue;
        }
        habits.commits += 1;
        habits.hours[usize::from(commit.authored.hour())] += 1;
        if commit.authored.weekday() >= 5 {
            habits.weekend_commits += 1;
        }
    }
    let mut authors: Vec<(Identity, u32)> = authors.into_values().collect();
    authors.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.name.cmp(&b.0.name)));
    habits.authors = authors
        .into_iter()
        .take(TOP_AUTHORS)
        .map(|(identity, _)| identity)
        .collect();
    habits.utc_offsets = offsets.into_iter().collect();
    habits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::insights::calendar::LocalTime;
    use crate::services::insights::test_support::{commit, noon, now};
    use crate::value_objects::insight_range::InsightRange;

    fn data() -> InsightData {
        // 2026-11-21 is a Saturday.
        let mut tokyo = commit("bo@x", noon(2026, 11, 25), "b", &[]);
        tokyo.authored = LocalTime::new(noon(2026, 11, 25), 540);
        InsightData {
            commits: vec![
                commit("ada@x", noon(2026, 11, 21), "a", &[]),
                commit("ada@x", noon(2026, 11, 24), "a", &[]),
                commit("ada@x", noon(2026, 11, 26), "a", &[]),
                tokyo,
            ],
            ..InsightData::default()
        }
    }

    #[test]
    fn counts_hours_weekends_and_time_zones() {
        let data = data();
        let window = ReportWindow::new(InsightRange::Days30, now(), &data);
        let habits = habits(&data, &window, None);
        assert_eq!(habits.commits, 4);
        assert_eq!(habits.hours[12], 3);
        assert_eq!(habits.hours[21], 1);
        assert_eq!(habits.peak_hour(), Some(12));
        assert_eq!(habits.weekend_commits, 1);
        assert!((habits.weekend_share() - 0.25).abs() < 1e-9);
        assert_eq!(habits.utc_offsets, vec![(0, 3), (540, 1)]);
        assert_eq!(habits.authors[0].email, "ada@x");
        assert_eq!(habits.author, None);
    }

    #[test]
    fn limits_hours_to_one_author() {
        let data = data();
        let window = ReportWindow::new(InsightRange::Days30, now(), &data);
        let habits = habits(&data, &window, Some("bo@x"));
        assert_eq!(habits.commits, 1);
        assert_eq!(habits.peak_hour(), Some(21));
        assert_eq!(habits.weekend_commits, 0);
        // Time zones and filter choices still cover everyone.
        assert_eq!(habits.utc_offsets.len(), 2);
        assert_eq!(habits.authors.len(), 2);
    }

    #[test]
    fn no_commits_have_no_peak() {
        let habits = Habits::default();
        assert_eq!(habits.peak_hour(), None);
        assert!(habits.weekend_share().abs() < f64::EPSILON);
    }
}
