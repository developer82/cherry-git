//! Branch health (stale, merged, orphaned branches) and release cadence.

use super::ReportWindow;
use crate::entities::insights::{BranchRecord, InsightData, LatestTag, TagRecord};
use crate::entities::repository::{AheadBehind, UpstreamState};

/// Local branches without commits for longer are stale.
pub const STALE_BRANCH_DAYS: i64 = 90;
/// Branches kept in each list.
const TOP: usize = 10;
/// Tags kept for the release timeline.
const TIMELINE: usize = 12;

/// A branch, as shown in the branch lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchInsight {
    /// Short name.
    pub name: String,
    /// Days since the tip commit.
    pub age_days: i64,
    /// Author of the tip commit.
    pub last_author: String,
    /// Commits ahead of and behind the default branch, when compared.
    pub divergence: Option<AheadBehind>,
}

/// Branch health.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BranchInsights {
    /// The branch others are compared with.
    pub default_branch: Option<String>,
    /// Local branches.
    pub local: usize,
    /// Remote-tracking branches.
    pub remote: usize,
    /// Local branches with the newest tip commits.
    pub recent: Vec<BranchInsight>,
    /// Local branches without commits for [`STALE_BRANCH_DAYS`], oldest
    /// first (and how many there are in all).
    pub stale: Vec<BranchInsight>,
    /// Number of stale local branches.
    pub stale_count: usize,
    /// Local branches fully merged into the default branch.
    pub merged: Vec<BranchInsight>,
    /// Number of merged local branches.
    pub merged_count: usize,
    /// Local branches whose upstream no longer exists.
    pub gone: Vec<BranchInsight>,
    /// Local branches without an upstream.
    pub unpublished: Vec<BranchInsight>,
}

/// Tags and releases.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Releases {
    /// Tags.
    pub tags: usize,
    /// Tags made in the report window.
    pub tags_in_window: usize,
    /// The newest tags, newest first.
    pub timeline: Vec<TagRecord>,
    /// Average days between consecutive tags.
    pub average_days_between: Option<u32>,
    /// The newest tag reachable from `HEAD` and the commits after it.
    pub latest: Option<LatestTag>,
}

fn insight(branch: &BranchRecord, window: &ReportWindow) -> BranchInsight {
    BranchInsight {
        name: branch.name.clone(),
        age_days: (window.today - window.day_of_time(branch.last_commit_time)).max(0),
        last_author: branch.last_author.clone(),
        divergence: branch.divergence,
    }
}

/// Summarizes the state of the branches.
#[must_use]
pub fn branch_insights(data: &InsightData, window: &ReportWindow) -> BranchInsights {
    let default = data.default_branch.as_deref();
    let mut local: Vec<&BranchRecord> = data.branches.iter().filter(|b| !b.is_remote).collect();
    // Newest tip first.
    local.sort_by(|a, b| {
        b.last_commit_time
            .cmp(&a.last_commit_time)
            .then_with(|| a.name.cmp(&b.name))
    });
    let others = || {
        local
            .iter()
            .copied()
            .filter(|branch| Some(branch.name.as_str()) != default)
    };
    let list = |branches: Vec<&BranchRecord>| -> Vec<BranchInsight> {
        branches
            .into_iter()
            .take(TOP)
            .map(|branch| insight(branch, window))
            .collect()
    };

    let mut stale: Vec<&BranchRecord> = others()
        .filter(|branch| insight(branch, window).age_days > STALE_BRANCH_DAYS)
        .collect();
    stale.reverse();
    let merged: Vec<&BranchRecord> = others()
        .filter(|branch| branch.merged && !branch.is_head)
        .collect();
    BranchInsights {
        default_branch: data.default_branch.clone(),
        local: local.len(),
        remote: data.branches.len() - local.len(),
        recent: list(local.clone()),
        stale_count: stale.len(),
        stale: list(stale),
        merged_count: merged.len(),
        merged: list(merged),
        gone: list(
            local
                .iter()
                .copied()
                .filter(|branch| branch.upstream == UpstreamState::Gone)
                .collect(),
        ),
        unpublished: list(
            local
                .iter()
                .copied()
                .filter(|branch| branch.upstream == UpstreamState::None)
                .collect(),
        ),
    }
}

/// Summarizes tags and release cadence.
#[must_use]
pub fn releases(data: &InsightData, window: &ReportWindow) -> Releases {
    let mut tags = data.tags.clone();
    tags.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.name.cmp(&b.name)));
    let average_days_between = match (tags.first(), tags.last()) {
        (Some(newest), Some(oldest)) if tags.len() > 1 => {
            let days = (newest.time - oldest.time).max(0) / super::calendar::SECONDS_PER_DAY;
            let gaps = i64::try_from(tags.len() - 1).unwrap_or(i64::MAX);
            u32::try_from(days / gaps).ok()
        }
        _ => None,
    };
    let tags_in_window = tags
        .iter()
        .filter(|tag| {
            let day = window.day_of_time(tag.time);
            day >= window.start_day && day <= window.today
        })
        .count();
    Releases {
        tags: tags.len(),
        tags_in_window,
        average_days_between,
        timeline: tags.into_iter().take(TIMELINE).collect(),
        latest: data.latest_tag.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::insights::test_support::{days_ago, now};
    use crate::value_objects::insight_range::InsightRange;

    fn branch(name: &str, days: i64, upstream: UpstreamState, merged: bool) -> BranchRecord {
        BranchRecord {
            name: name.to_owned(),
            is_remote: false,
            is_head: false,
            last_commit_time: days_ago(days),
            last_author: "Ada".to_owned(),
            upstream,
            merged,
            divergence: None,
        }
    }

    fn data() -> InsightData {
        let tracking = UpstreamState::Tracking(AheadBehind::default());
        let mut head = branch("feature/now", 0, UpstreamState::None, true);
        head.is_head = true;
        let mut remote = branch("origin/main", 1, UpstreamState::None, false);
        remote.is_remote = true;
        InsightData {
            branches: vec![
                branch("main", 200, tracking, true),
                branch("old", 120, tracking, false),
                branch("older", 300, UpstreamState::Gone, true),
                branch("fresh", 5, UpstreamState::None, true),
                head,
                remote,
            ],
            default_branch: Some("main".to_owned()),
            ..InsightData::default()
        }
    }

    #[test]
    fn lists_stale_merged_gone_and_unpublished_branches() {
        let data = data();
        let window = ReportWindow::new(InsightRange::Year, now(), &data);
        let insights = branch_insights(&data, &window);
        assert_eq!((insights.local, insights.remote), (5, 1));
        let names =
            |list: &[BranchInsight]| list.iter().map(|b| b.name.clone()).collect::<Vec<_>>();
        assert_eq!(
            names(&insights.recent),
            ["feature/now", "fresh", "old", "main", "older"]
        );
        // The default branch is never stale or merged; oldest first.
        assert_eq!(names(&insights.stale), ["older", "old"]);
        assert_eq!(insights.stale_count, 2);
        // The checked-out branch is not offered as merged.
        assert_eq!(names(&insights.merged), ["fresh", "older"]);
        assert_eq!(insights.merged_count, 2);
        assert_eq!(names(&insights.gone), ["older"]);
        assert_eq!(names(&insights.unpublished), ["feature/now", "fresh"]);
        assert_eq!(insights.stale[0].age_days, 300);
    }

    #[test]
    fn releases_report_cadence_and_unreleased_work() {
        let data = InsightData {
            tags: vec![
                TagRecord {
                    name: "v1".to_owned(),
                    time: days_ago(100),
                },
                TagRecord {
                    name: "v3".to_owned(),
                    time: days_ago(10),
                },
                TagRecord {
                    name: "v2".to_owned(),
                    time: days_ago(40),
                },
            ],
            latest_tag: Some(LatestTag {
                name: "v3".to_owned(),
                commits_since: 4,
            }),
            ..InsightData::default()
        };
        let window = ReportWindow::new(InsightRange::Days90, now(), &data);
        let releases = releases(&data, &window);
        assert_eq!(releases.tags, 3);
        assert_eq!(releases.tags_in_window, 2);
        assert_eq!(releases.average_days_between, Some(45));
        assert_eq!(releases.timeline[0].name, "v3");
        assert_eq!(releases.latest.map(|tag| tag.commits_since), Some(4));
    }

    #[test]
    fn one_tag_has_no_cadence() {
        let data = InsightData {
            tags: vec![TagRecord {
                name: "v1".to_owned(),
                time: days_ago(1),
            }],
            ..InsightData::default()
        };
        let window = ReportWindow::new(InsightRange::Year, now(), &data);
        assert_eq!(releases(&data, &window).average_days_between, None);
    }
}
