//! View model of the Dashboard screen: repository insights ready to show.
//!
//! Everything is formatted or normalized for display: counts as short
//! strings, chart values as fractions of the largest value (0 to 1), and
//! chart outlines as path commands in a 1000 × 1000 view box. Words are
//! left to the UI (so they are translated there); dates are numbers.

use cherry_git_domain::InsightRange;

use super::storage::{DisplaySize, SizeUnit};

/// Width and height of the view box chart paths are drawn in.
pub const CHART_VIEWBOX: f32 = 1000.0;

/// Whether the dashboard has something to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DashboardLoad {
    /// No repository is open.
    #[default]
    Idle,
    /// Reading the repository (nothing shown yet).
    Loading,
    /// The report is shown.
    Ready,
    /// The repository could not be read.
    Failed,
}

/// How a value changed against the previous equal period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Trend {
    /// No comparison (whole history, or nothing before).
    #[default]
    None,
    /// More than before.
    Up,
    /// Less than before.
    Down,
    /// The same as before.
    Flat,
}

/// Length of one activity chart point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChartBucket {
    /// A day.
    #[default]
    Day,
    /// A week starting on Monday.
    Week,
    /// A calendar month.
    Month,
}

/// Progress of the on-demand code ownership measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OwnershipState {
    /// Not measured yet (the user can start it).
    #[default]
    NotStarted,
    /// Blaming files.
    Running,
    /// Measured.
    Ready,
    /// Could not be measured.
    Failed,
}

/// A headline number with its change and a small trend line.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Kpi {
    /// The value, formatted.
    pub value: String,
    /// Change against the previous period, e.g. "+12%" (empty without one).
    pub delta: String,
    /// Direction of the change.
    pub trend: Trend,
    /// Sparkline outline (path commands in the chart view box).
    pub spark: String,
}

/// A share shown as a gauge.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Gauge {
    /// The share, 0 to 1.
    pub fraction: f32,
    /// The share as a percentage, e.g. "72%".
    pub value: String,
    /// Whether there was anything to measure.
    pub available: bool,
}

/// One point of the activity chart.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChartPoint {
    /// First day of the point.
    pub year: i32,
    /// Month, 1–12.
    pub month: i32,
    /// Day of the month.
    pub day: i32,
    /// Commits.
    pub commits: i32,
    /// Lines added, formatted.
    pub lines_added: String,
    /// Lines deleted, formatted.
    pub lines_deleted: String,
    /// Commits as a fraction of the busiest point.
    pub commits_fraction: f32,
    /// Lines added as a fraction of the most changed lines.
    pub added_fraction: f32,
    /// Lines deleted as a fraction of the most changed lines.
    pub deleted_fraction: f32,
}

/// One day of the contribution calendar.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HeatCell {
    /// Intensity, 0–4.
    pub level: i32,
    /// Commits.
    pub count: i32,
    /// Date.
    pub year: i32,
    /// Month, 1–12.
    pub month: i32,
    /// Day of the month.
    pub day: i32,
    /// Whether the day is after today (shown empty).
    pub future: bool,
}

/// Where a month starts along the contribution calendar.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MonthMark {
    /// Week column of the month's first Monday.
    pub column: i32,
    /// Month, 1–12.
    pub month: i32,
}

/// A slice of a donut chart.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Segment {
    /// Name; empty for "other".
    pub label: String,
    /// Share as a percentage, e.g. "41%".
    pub value: String,
    /// Where the slice starts, 0 to 1 around the circle.
    pub start: f32,
    /// Where the slice ends, 0 to 1.
    pub end: f32,
    /// Color index (lane colors).
    pub tint: i32,
}

/// A row of a ranked list or bar chart.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InsightRow {
    /// Main text (name, path, branch).
    pub label: String,
    /// Secondary text (email, second path, author).
    pub detail: String,
    /// Value shown at the end, formatted.
    pub value: String,
    /// Bar length, 0 to 1.
    pub fraction: f32,
    /// Color index (lane colors).
    pub tint: i32,
    /// Avatar color index, or -1 for no avatar.
    pub avatar: i32,
    /// Avatar initials.
    pub initials: String,
    /// A number the UI words itself (days, commits, hour).
    pub number: i32,
    /// Commits ahead of the default branch.
    pub ahead: i32,
    /// Commits behind the default branch.
    pub behind: i32,
    /// Whether `ahead` and `behind` are known.
    pub has_divergence: bool,
    /// When set, `value` is a size in this unit.
    pub size_unit: Option<SizeUnit>,
}

/// The repository's working copy and upstream, from the open snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WorkingCopyFacts {
    /// Current branch name (empty when detached).
    pub branch: String,
    /// Abbreviated `HEAD` commit id.
    pub head: String,
    /// Files with staged changes.
    pub staged: i32,
    /// Changed files (staged or not).
    pub unstaged: i32,
    /// Untracked files.
    pub untracked: i32,
    /// Files with conflicts.
    pub conflicted: i32,
    /// Whether the branch has an upstream.
    pub has_upstream: bool,
    /// Commits ahead of the upstream.
    pub ahead: i32,
    /// Commits behind the upstream.
    pub behind: i32,
    /// Stashes.
    pub stashes: i32,
}

/// Scalar values of the Dashboard screen.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DashboardSummary {
    /// Load state.
    pub load: DashboardLoad,
    /// Shown range.
    pub range: InsightRange,
    /// Whether old commits were left out of the statistics.
    pub truncated: bool,
    /// Commits the statistics cover, formatted.
    pub loaded_commits: String,
    /// Length of an activity chart point.
    pub bucket: ChartBucket,
    /// The working copy.
    pub working_copy: WorkingCopyFacts,

    /// Commits reachable from `HEAD`, formatted.
    pub total_commits: String,
    /// Days since the first commit (-1 without commits).
    pub age_days: i32,
    /// Date of the first commit, e.g. "2024-03-01" (empty without one).
    pub first_commit: String,
    /// Days since the newest commit (-1 without commits).
    pub last_commit_days: i32,
    /// Distinct authors, formatted.
    pub contributors_all_time: String,
    /// Local branches, formatted.
    pub local_branches: String,
    /// Remote-tracking branches, formatted.
    pub remote_branches: String,
    /// Tags, formatted.
    pub tags: String,
    /// Files in `HEAD`, formatted.
    pub files: String,
    /// Bytes of the files in `HEAD`.
    pub tracked_size: DisplaySize,
    /// Bytes of the object database.
    pub objects_size: DisplaySize,

    /// Commits in the range.
    pub kpi_commits: Kpi,
    /// Lines changed in the range.
    pub kpi_lines: Kpi,
    /// Authors active in the range.
    pub kpi_authors: Kpi,
    /// Days with commits in the range.
    pub kpi_active_days: Kpi,

    /// Activity line (path commands).
    pub activity_line: String,
    /// Activity area under the line (closed path commands).
    pub activity_area: String,
    /// The busiest point's commits, formatted.
    pub activity_peak: String,
    /// Lines added in the range, formatted.
    pub lines_added: String,
    /// Lines deleted in the range, formatted.
    pub lines_deleted: String,
    /// Commits in the contribution calendar, formatted.
    pub heatmap_total: String,
    /// Longest streak of days with commits.
    pub longest_streak: i32,
    /// Current streak.
    pub current_streak: i32,

    /// Authors whose first commit is in the range.
    pub newcomers: i32,
    /// Commits applied by someone other than their author.
    pub committed_by_others: i32,
    /// Share of commits made with AI agents.
    pub ai_share: Gauge,

    /// Files unchanged for a year.
    pub stale_files: i32,
    /// Files in Git LFS.
    pub lfs_files: i32,

    /// The default branch.
    pub default_branch: String,
    /// Stale local branches.
    pub stale_branches: i32,
    /// Merged local branches.
    pub merged_branches: i32,
    /// Tags made in the range.
    pub tags_in_range: i32,
    /// Average days between tags (-1 if unknown).
    pub release_cadence_days: i32,
    /// The newest tag on `HEAD` (empty if none).
    pub latest_tag: String,
    /// Commits since it (-1 if none).
    pub commits_since_tag: i32,

    /// Share of Conventional Commits.
    pub conventional: Gauge,
    /// Share of fixes among fixes and features.
    pub fix_ratio: Gauge,
    /// Share of merge commits.
    pub merge_ratio: Gauge,
    /// Share of signed commits among the newest.
    pub signed: Gauge,
    /// Median changed lines per commit, formatted.
    pub median_lines: String,
    /// Subjects over 72 characters.
    pub long_subjects: i32,
    /// Reverts.
    pub reverts: i32,
    /// WIP and fixup commits.
    pub unfinished: i32,

    /// Busiest hour (-1 without commits).
    pub peak_hour: i32,
    /// Share of weekend commits.
    pub weekend: Gauge,
    /// Selected habits filter (0 = everyone, then the authors).
    pub habits_author_index: i32,

    /// Ownership measurement progress.
    pub ownership: OwnershipState,
    /// Files blamed so far.
    pub ownership_done: i32,
    /// Files to blame.
    pub ownership_total: i32,
    /// Fewest authors owning most lines (0 if unknown).
    pub bus_factor: i32,
    /// Lines blamed, formatted.
    pub owned_lines: String,
}

/// Everything the Dashboard screen shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DashboardViewModel {
    /// Scalars.
    pub summary: DashboardSummary,
    /// Activity chart points.
    pub points: Vec<ChartPoint>,
    /// Contribution calendar days, week after week.
    pub heatmap: Vec<HeatCell>,
    /// Month labels of the calendar.
    pub heatmap_months: Vec<MonthMark>,
    /// Weekday × hour cells (fraction = dot size, number = commits).
    pub punch_card: Vec<InsightRow>,
    /// Top contributors.
    pub contributors: Vec<InsightRow>,
    /// AI agents and their commits.
    pub ai_agents: Vec<InsightRow>,
    /// Language slices.
    pub languages: Vec<Segment>,
    /// Most often changed files.
    pub hotspots: Vec<InsightRow>,
    /// Files with the most changed lines.
    pub churn: Vec<InsightRow>,
    /// Largest files.
    pub largest_files: Vec<InsightRow>,
    /// Largest historic file versions.
    pub largest_blobs: Vec<InsightRow>,
    /// Large binaries outside Git LFS.
    pub large_binaries: Vec<InsightRow>,
    /// Files that change together (label and detail are the two paths).
    pub coupling: Vec<InsightRow>,
    /// Recently active branches.
    pub recent_branches: Vec<InsightRow>,
    /// Stale branches.
    pub stale_branches: Vec<InsightRow>,
    /// Merged branches.
    pub merged_branches: Vec<InsightRow>,
    /// Branches whose upstream is gone.
    pub gone_branches: Vec<InsightRow>,
    /// Branches without an upstream.
    pub unpublished_branches: Vec<InsightRow>,
    /// Newest tags (number = days ago).
    pub tag_timeline: Vec<InsightRow>,
    /// Commit type slices.
    pub commit_types: Vec<Segment>,
    /// Commit size histogram.
    pub commit_sizes: Vec<InsightRow>,
    /// Largest commits.
    pub large_commits: Vec<InsightRow>,
    /// Commits per hour (number = hour).
    pub hours: Vec<InsightRow>,
    /// Commits per time zone.
    pub time_zones: Vec<InsightRow>,
    /// Habits filter choices after "everyone" (author names).
    pub habit_authors: Vec<String>,
    /// Code owners.
    pub owners: Vec<InsightRow>,
    /// Main owner per directory.
    pub directories: Vec<InsightRow>,
}
