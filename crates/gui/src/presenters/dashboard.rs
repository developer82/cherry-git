//! Dashboard report → [`DashboardViewModel`].
//!
//! Pure formatting: short counts, percentages, fractions of the largest
//! value for bars, and chart outlines as path commands in a
//! [`CHART_VIEWBOX`]-sized box (y grows downwards).

use std::fmt::Write as _;

use cherry_git_domain::services::insights::{
    ActivityPoint, BranchInsight, COMMIT_SIZE_BUCKETS, CommitType, Ownership,
};
use cherry_git_domain::{
    BucketSize, DashboardReport, InsightRange, RepositorySnapshot, civil_from_days,
};

use super::history::{avatar_index, initials};
use super::storage::display_size;
use super::terminal_assist::agent_display_name;
use crate::view_models::{
    CHART_VIEWBOX, ChartBucket, ChartPoint, DashboardLoad, DashboardSummary, DashboardViewModel,
    Gauge, HeatCell, InsightRow, Kpi, MonthMark, OwnershipState, Segment, Trend, WorkingCopyFacts,
};

/// Contributors and owners listed.
const TOP_PEOPLE: usize = 8;
/// Language slices before the rest is grouped as "other".
const TOP_LANGUAGES: usize = 6;
/// Space left above the highest chart point, as a fraction of the height.
const CHART_HEADROOM: f32 = 0.1;

/// The on-demand ownership measurement, as the dashboard shows it.
#[derive(Debug, Clone, Copy, Default)]
pub struct OwnershipProgress<'a> {
    /// Where the measurement is.
    pub state: OwnershipState,
    /// Files blamed so far.
    pub done: usize,
    /// Files to blame.
    pub total: usize,
    /// The result, once measured.
    pub result: Option<&'a Ownership>,
}

/// What the dashboard shows.
#[derive(Debug, Clone, Copy)]
pub struct DashboardInput<'a> {
    /// Load state.
    pub load: DashboardLoad,
    /// Requested range.
    pub range: InsightRange,
    /// The summarized report, when there is one.
    pub report: Option<&'a DashboardReport>,
    /// The open repository's working copy.
    pub working_copy: &'a WorkingCopyFacts,
    /// Code ownership.
    pub ownership: OwnershipProgress<'a>,
    /// Selected habits filter (0 = everyone).
    pub habits_author_index: usize,
}

/// `count` in at most four characters: "999", "12.4k", "3.1M".
#[must_use]
pub fn format_count(count: u64) -> String {
    // Display only: precision loss above 2^53 is irrelevant.
    #[allow(clippy::cast_precision_loss)]
    let value = count as f64;
    if count < 1_000 {
        count.to_string()
    } else if count < 10_000 {
        format!("{:.1}k", value / 1_000.0)
    } else if count < 1_000_000 {
        format!("{:.0}k", value / 1_000.0)
    } else if count < 10_000_000 {
        format!("{:.1}M", value / 1_000_000.0)
    } else {
        format!("{:.0}M", value / 1_000_000.0)
    }
}

/// `fraction` (0 to 1) as a whole percentage, e.g. "42%".
#[must_use]
pub fn percent(fraction: f64) -> String {
    format!("{:.0}%", (fraction * 100.0).clamp(0.0, 100.0))
}

/// `part` of `whole` as a gauge (unavailable when `whole` is 0).
#[must_use]
pub fn gauge(part: u64, whole: u64) -> Gauge {
    if whole == 0 {
        return Gauge::default();
    }
    #[allow(clippy::cast_precision_loss)]
    let fraction = (part as f64 / whole as f64).clamp(0.0, 1.0);
    share_gauge(fraction)
}

fn share_gauge(fraction: f64) -> Gauge {
    #[allow(clippy::cast_possible_truncation)]
    Gauge {
        fraction: fraction as f32,
        value: percent(fraction),
        available: true,
    }
}

/// Change of `current` against `previous`: "+12%", "−5%", or "0%".
#[must_use]
pub fn delta(current: u32, previous: Option<u32>) -> (String, Trend) {
    let Some(previous) = previous.filter(|previous| *previous > 0) else {
        return (String::new(), Trend::None);
    };
    let change = (f64::from(current) - f64::from(previous)) / f64::from(previous) * 100.0;
    let rounded = change.round();
    if rounded == 0.0 {
        ("0%".to_owned(), Trend::Flat)
    } else if rounded > 0.0 {
        (format!("+{rounded:.0}%"), Trend::Up)
    } else {
        (format!("\u{2212}{:.0}%", -rounded), Trend::Down)
    }
}

/// `value` over `max` (0 when `max` is 0).
fn fraction(value: u64, max: u64) -> f32 {
    if max == 0 {
        0.0
    } else {
        #[allow(clippy::cast_precision_loss)]
        let fraction = value as f32 / max as f32;
        fraction.clamp(0.0, 1.0)
    }
}

/// The x of point `index` of `count` across the view box.
fn point_x(index: usize, count: usize) -> f32 {
    if count <= 1 {
        return CHART_VIEWBOX / 2.0;
    }
    #[allow(clippy::cast_precision_loss)]
    let x = index as f32 / (count - 1) as f32 * CHART_VIEWBOX;
    x
}

fn point_y(value: f32) -> f32 {
    CHART_VIEWBOX - value.clamp(0.0, 1.0) * CHART_VIEWBOX * (1.0 - CHART_HEADROOM)
}

/// Line through `values` (fractions 0 to 1) and the closed area under it.
/// Empty paths for no values.
#[must_use]
pub fn line_paths(values: &[f32]) -> (String, String) {
    if values.is_empty() {
        return (String::new(), String::new());
    }
    let mut line = String::new();
    let points: Vec<(f32, f32)> = if values.len() == 1 {
        // A single point is drawn as a level line across the chart.
        let y = point_y(values[0]);
        vec![(0.0, y), (CHART_VIEWBOX, y)]
    } else {
        values
            .iter()
            .enumerate()
            .map(|(index, value)| (point_x(index, values.len()), point_y(*value)))
            .collect()
    };
    for (index, (x, y)) in points.iter().enumerate() {
        let command = if index == 0 { 'M' } else { 'L' };
        let _ = write!(line, "{command}{x:.1} {y:.1} ");
    }
    let first_x = points.first().map_or(0.0, |point| point.0);
    let last_x = points.last().map_or(0.0, |point| point.0);
    let area = format!("{line}L{last_x:.1} {CHART_VIEWBOX:.1} L{first_x:.1} {CHART_VIEWBOX:.1} Z");
    (line.trim_end().to_owned(), area)
}

fn bucket(size: BucketSize) -> ChartBucket {
    match size {
        BucketSize::Day => ChartBucket::Day,
        BucketSize::Week => ChartBucket::Week,
        BucketSize::Month => ChartBucket::Month,
    }
}

fn to_i32(value: impl TryInto<i32>) -> i32 {
    value.try_into().unwrap_or(i32::MAX)
}

/// The working copy and upstream of `snapshot` as the dashboard shows them.
#[must_use]
pub fn working_copy_facts(snapshot: Option<&RepositorySnapshot>) -> WorkingCopyFacts {
    let Some(snapshot) = snapshot else {
        return WorkingCopyFacts::default();
    };
    let tree = &snapshot.working_tree;
    let (has_upstream, ahead, behind) = match snapshot.upstream {
        Some(counts) => (true, to_i32(counts.ahead), to_i32(counts.behind)),
        None => (false, 0, 0),
    };
    WorkingCopyFacts {
        branch: snapshot.head.branch_name().unwrap_or_default().to_owned(),
        head: snapshot
            .head_commit
            .as_deref()
            .map(|id| id.chars().take(8).collect())
            .unwrap_or_default(),
        staged: to_i32(tree.staged),
        unstaged: to_i32(tree.changed),
        untracked: to_i32(tree.untracked),
        conflicted: to_i32(tree.conflicted),
        has_upstream,
        ahead,
        behind,
        stashes: to_i32(snapshot.stashes.len()),
    }
}

fn row(label: impl Into<String>, value: impl Into<String>, fraction: f32) -> InsightRow {
    InsightRow {
        label: label.into(),
        value: value.into(),
        fraction,
        avatar: -1,
        ..InsightRow::default()
    }
}

fn person_row(name: &str, email: &str, value: String, fraction: f32) -> InsightRow {
    InsightRow {
        detail: email.to_owned(),
        avatar: to_i32(avatar_index(name)),
        initials: initials(name),
        ..row(name, value, fraction)
    }
}

fn size_row(label: &str, bytes: u64, max: u64) -> InsightRow {
    let size = display_size(bytes);
    InsightRow {
        size_unit: Some(size.unit),
        ..row(label, size.value, fraction(bytes, max))
    }
}

fn branch_row(branch: &BranchInsight) -> InsightRow {
    let (has_divergence, ahead, behind) = branch
        .divergence
        .map_or((false, 0, 0), |d| (true, to_i32(d.ahead), to_i32(d.behind)));
    InsightRow {
        detail: branch.last_author.clone(),
        number: to_i32(branch.age_days),
        ahead,
        behind,
        has_divergence,
        ..row(branch.name.clone(), String::new(), 0.0)
    }
}

fn kpi(value: String, delta: (String, Trend), spark: &[f32]) -> Kpi {
    Kpi {
        value,
        delta: delta.0,
        trend: delta.1,
        spark: if spark.len() > 1 {
            line_paths(spark).0
        } else {
            String::new()
        },
    }
}

fn commit_type_label(kind: CommitType) -> &'static str {
    match kind {
        CommitType::Feat => "feat",
        CommitType::Fix => "fix",
        CommitType::Docs => "docs",
        CommitType::Style => "style",
        CommitType::Refactor => "refactor",
        CommitType::Perf => "perf",
        CommitType::Test => "test",
        CommitType::Build => "build",
        CommitType::Ci => "ci",
        CommitType::Chore => "chore",
        CommitType::Revert => "revert",
    }
}

/// Slices for `parts` (label, amount), largest first; amounts after the
/// first `keep` are grouped into an unlabeled "other" slice.
fn segments(parts: &[(String, u64)], keep: usize) -> Vec<Segment> {
    let total: u64 = parts.iter().map(|part| part.1).sum();
    if total == 0 {
        return Vec::new();
    }
    let mut slices: Vec<(String, u64)> = parts.iter().take(keep).cloned().collect();
    let rest: u64 = parts.iter().skip(keep).map(|part| part.1).sum();
    if rest > 0 {
        match slices.iter_mut().find(|slice| slice.0.is_empty()) {
            Some(other) => other.1 += rest,
            None => slices.push((String::new(), rest)),
        }
    }
    // "Other" always goes last.
    slices.sort_by_key(|slice| slice.0.is_empty());
    let mut start = 0.0_f32;
    let mut result = Vec::with_capacity(slices.len());
    for (index, (label, amount)) in slices.into_iter().enumerate() {
        let share = fraction(amount, total);
        let end = if index == 0 && rest == 0 && parts.len() == 1 {
            1.0
        } else {
            (start + share).min(1.0)
        };
        #[allow(clippy::cast_precision_loss)]
        let value = percent(amount as f64 / total as f64);
        result.push(Segment {
            tint: if label.is_empty() { -1 } else { to_i32(index) },
            label,
            value,
            start,
            end,
        });
        start = end;
    }
    result
}

fn utc_offset_label(minutes: i32) -> String {
    let sign = if minutes < 0 { '\u{2212}' } else { '+' };
    let minutes = minutes.unsigned_abs();
    format!("UTC{sign}{:02}:{:02}", minutes / 60, minutes % 60)
}

fn present_points(series: &[ActivityPoint]) -> Vec<ChartPoint> {
    let max_commits = series
        .iter()
        .map(|point| u64::from(point.commits))
        .max()
        .unwrap_or(0);
    let max_lines = series
        .iter()
        .map(|point| point.lines_added.max(point.lines_deleted))
        .max()
        .unwrap_or(0);
    series
        .iter()
        .map(|point| {
            let date = civil_from_days(point.start_day);
            ChartPoint {
                year: date.year,
                month: i32::from(date.month),
                day: i32::from(date.day),
                commits: to_i32(point.commits),
                lines_added: format_count(point.lines_added),
                lines_deleted: format_count(point.lines_deleted),
                commits_fraction: fraction(u64::from(point.commits), max_commits),
                added_fraction: fraction(point.lines_added, max_lines),
                deleted_fraction: fraction(point.lines_deleted, max_lines),
            }
        })
        .collect()
}

fn present_heatmap(report: &DashboardReport) -> (Vec<HeatCell>, Vec<MonthMark>) {
    let heatmap = &report.activity.heatmap;
    let today = report.window.today;
    let cells = heatmap
        .counts
        .iter()
        .zip(&heatmap.levels)
        .enumerate()
        .map(|(index, (count, level))| {
            let day = heatmap.first_day + i64::try_from(index).unwrap_or(0);
            let date = civil_from_days(day);
            HeatCell {
                level: i32::from(*level),
                count: to_i32(*count),
                year: date.year,
                month: i32::from(date.month),
                day: i32::from(date.day),
                future: day > today,
            }
        })
        .collect();
    let mut months: Vec<MonthMark> = Vec::new();
    let weeks = heatmap.counts.len() / 7;
    let mut previous = None;
    for column in 0..weeks {
        let monday = heatmap.first_day + i64::try_from(column * 7).unwrap_or(0);
        let month = civil_from_days(monday).month;
        if previous != Some(month) {
            months.push(MonthMark {
                column: to_i32(column),
                month: i32::from(month),
            });
            previous = Some(month);
        }
    }
    // A first label squeezed against the next one is dropped.
    if months.len() > 1 && months[1].column - months[0].column < 3 {
        months.remove(0);
    }
    (cells, months)
}

fn present_ownership(
    progress: OwnershipProgress<'_>,
    summary: &mut DashboardSummary,
) -> (Vec<InsightRow>, Vec<InsightRow>) {
    summary.ownership = progress.state;
    summary.ownership_done = to_i32(progress.done);
    summary.ownership_total = to_i32(progress.total);
    let Some(ownership) = progress.result else {
        return (Vec::new(), Vec::new());
    };
    summary.bus_factor = to_i32(ownership.bus_factor);
    summary.owned_lines = format_count(ownership.lines);
    let max = ownership.authors.first().map_or(0, |author| author.1);
    let owners = ownership
        .authors
        .iter()
        .take(TOP_PEOPLE)
        .map(|(identity, lines)| {
            #[allow(clippy::cast_precision_loss)]
            let share = *lines as f64 / ownership.lines.max(1) as f64;
            InsightRow {
                number: to_i32(*lines),
                ..person_row(
                    &identity.name,
                    &identity.email,
                    percent(share),
                    fraction(*lines, max),
                )
            }
        })
        .collect();
    let directories = ownership
        .directories
        .iter()
        .map(|directory| {
            #[allow(clippy::cast_possible_truncation)]
            InsightRow {
                detail: directory.owner.name.clone(),
                avatar: to_i32(avatar_index(&directory.owner.name)),
                initials: initials(&directory.owner.name),
                number: to_i32(directory.lines),
                ..row(
                    if directory.directory.is_empty() {
                        "/".to_owned()
                    } else {
                        format!("{}/", directory.directory)
                    },
                    percent(directory.share),
                    directory.share as f32,
                )
            }
        })
        .collect();
    (owners, directories)
}

/// The Dashboard screen for `input`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn present_dashboard(input: &DashboardInput<'_>) -> DashboardViewModel {
    let mut summary = DashboardSummary {
        load: input.load,
        range: input.range,
        working_copy: input.working_copy.clone(),
        habits_author_index: to_i32(input.habits_author_index),
        age_days: -1,
        last_commit_days: -1,
        release_cadence_days: -1,
        commits_since_tag: -1,
        peak_hour: -1,
        ..DashboardSummary::default()
    };
    let (owners, directories) = present_ownership(input.ownership, &mut summary);
    let Some(report) = input.report else {
        return DashboardViewModel {
            summary,
            owners,
            directories,
            ..DashboardViewModel::default()
        };
    };

    let window = &report.window;
    let overview = &report.overview;
    let activity = &report.activity;
    summary.range = window.range;
    summary.bucket = bucket(window.bucket);
    summary.truncated = overview.truncated;
    summary.loaded_commits = format_count(overview.loaded_commits);
    summary.total_commits = format_count(overview.total_commits);
    summary.age_days = overview.age_days.map_or(-1, to_i32);
    summary.first_commit = overview
        .first_commit
        .map(|time| civil_from_days(window.day_of_time(time)).to_string())
        .unwrap_or_default();
    summary.last_commit_days = overview.last_commit.map_or(-1, |time| {
        to_i32((window.today - window.day_of_time(time)).max(0))
    });
    summary.contributors_all_time = format_count(report.contributors.all_time as u64);
    summary.local_branches = format_count(overview.local_branches as u64);
    summary.remote_branches = format_count(overview.remote_branches as u64);
    summary.tags = format_count(overview.tags as u64);
    summary.files = format_count(overview.tracked_files as u64);
    summary.tracked_size = display_size(overview.tracked_bytes);
    summary.objects_size = display_size(overview.objects.pack_bytes + overview.objects.loose_bytes);

    // Activity.
    let points = present_points(&activity.series);
    let commit_values: Vec<f32> = points.iter().map(|point| point.commits_fraction).collect();
    let line_totals: Vec<u64> = activity
        .series
        .iter()
        .map(|point| point.lines_added + point.lines_deleted)
        .collect();
    let max_lines = line_totals.iter().copied().max().unwrap_or(0);
    let line_values: Vec<f32> = line_totals
        .iter()
        .map(|lines| fraction(*lines, max_lines))
        .collect();
    let (activity_line, activity_area) = line_paths(&commit_values);
    summary.activity_line = activity_line;
    summary.activity_area = activity_area;
    summary.activity_peak = format_count(
        activity
            .series
            .iter()
            .map(|point| u64::from(point.commits))
            .max()
            .unwrap_or(0),
    );
    summary.lines_added = format_count(activity.lines_added);
    summary.lines_deleted = format_count(activity.lines_deleted);
    summary.kpi_commits = kpi(
        format_count(u64::from(activity.commits)),
        delta(activity.commits, activity.previous_commits),
        &commit_values,
    );
    summary.kpi_lines = kpi(
        format_count(activity.lines_added + activity.lines_deleted),
        (String::new(), Trend::None),
        &line_values,
    );
    summary.kpi_authors = kpi(
        format_count(report.contributors.active as u64),
        (String::new(), Trend::None),
        &[],
    );
    summary.kpi_active_days = kpi(
        format_count(u64::from(activity.active_days)),
        (String::new(), Trend::None),
        &[],
    );
    summary.longest_streak = to_i32(activity.longest_streak);
    summary.current_streak = to_i32(activity.current_streak);
    summary.heatmap_total = format_count(
        activity
            .heatmap
            .counts
            .iter()
            .map(|count| u64::from(*count))
            .sum(),
    );
    let (heatmap, heatmap_months) = present_heatmap(report);
    let punch_max = activity
        .punch_card
        .iter()
        .flatten()
        .copied()
        .max()
        .unwrap_or(0);
    let punch_card = activity
        .punch_card
        .iter()
        .flatten()
        .map(|count| {
            // Dot area (not radius) follows the count.
            let size = fraction(u64::from(*count), u64::from(punch_max)).sqrt();
            InsightRow {
                number: to_i32(*count),
                ..row(String::new(), String::new(), size)
            }
        })
        .collect();

    // Contributors and AI assistance.
    let contributors = &report.contributors;
    summary.newcomers = to_i32(contributors.newcomers);
    summary.committed_by_others = to_i32(contributors.committed_by_others);
    let max_commits = contributors
        .ranked
        .first()
        .map_or(0, |c| u64::from(c.commits));
    let people = contributors
        .ranked
        .iter()
        .take(TOP_PEOPLE)
        .map(|contributor| {
            let name = &contributor.identity.name;
            InsightRow {
                number: to_i32((window.today - window.day_of_time(contributor.last_commit)).max(0)),
                detail: format!(
                    "+{} \u{2212}{}",
                    format_count(contributor.lines_added),
                    format_count(contributor.lines_deleted)
                ),
                ..person_row(
                    name,
                    &contributor.identity.email,
                    format_count(u64::from(contributor.commits)),
                    fraction(u64::from(contributor.commits), max_commits),
                )
            }
        })
        .collect();
    summary.ai_share = if report.ai_assist.commits > 0 {
        share_gauge(report.ai_assist.share())
    } else {
        Gauge::default()
    };
    let max_agent = report
        .ai_assist
        .by_agent
        .first()
        .map_or(0, |a| u64::from(a.1));
    let ai_agents = report
        .ai_assist
        .by_agent
        .iter()
        .enumerate()
        .map(|(index, (agent, count))| InsightRow {
            tint: to_i32(index),
            number: to_i32(*count),
            ..row(
                agent_display_name(*agent),
                format_count(u64::from(*count)),
                fraction(u64::from(*count), max_agent),
            )
        })
        .collect();

    // Code and files.
    let files = &report.files;
    summary.stale_files = to_i32(files.stale_files);
    summary.lfs_files = to_i32(files.lfs_files);
    let language_parts: Vec<(String, u64)> = files
        .languages
        .iter()
        .map(|share| (share.language.unwrap_or_default().to_owned(), share.bytes))
        .collect();
    let languages = segments(&language_parts, TOP_LANGUAGES);
    let ranked_files = |list: &[cherry_git_domain::services::insights::FileActivity],
                        churn: bool| {
        let value = |file: &cherry_git_domain::services::insights::FileActivity| {
            if churn {
                file.churn
            } else {
                u64::from(file.commits)
            }
        };
        let max = list.iter().map(value).max().unwrap_or(0);
        list.iter()
            .map(|file| InsightRow {
                number: to_i32(file.commits),
                ..row(
                    file.path.clone(),
                    format_count(value(file)),
                    fraction(value(file), max),
                )
            })
            .collect::<Vec<_>>()
    };
    let hotspots = ranked_files(&files.hotspots, false);
    let churn = ranked_files(&files.churn, true);
    let sized = |list: Vec<(String, u64)>| {
        let max = list.iter().map(|item| item.1).max().unwrap_or(0);
        list.iter()
            .map(|(path, size)| size_row(path, *size, max))
            .collect::<Vec<_>>()
    };
    let largest_files = sized(
        files
            .largest_files
            .iter()
            .map(|f| (f.path.clone(), f.size))
            .collect(),
    );
    let largest_blobs = sized(
        files
            .largest_blobs
            .iter()
            .map(|b| (b.path.clone(), b.size))
            .collect(),
    );
    let large_binaries = sized(
        files
            .large_binaries
            .iter()
            .map(|f| (f.path.clone(), f.size))
            .collect(),
    );
    #[allow(clippy::cast_possible_truncation)]
    let coupling = files
        .coupling
        .iter()
        .map(|pair| InsightRow {
            detail: pair.second.clone(),
            number: to_i32(pair.together),
            ..row(
                pair.first.clone(),
                percent(pair.strength),
                pair.strength as f32,
            )
        })
        .collect();

    // Branches and releases.
    let branches = &report.branches;
    summary.default_branch = branches.default_branch.clone().unwrap_or_default();
    summary.stale_branches = to_i32(branches.stale_count);
    summary.merged_branches = to_i32(branches.merged_count);
    let branch_rows = |list: &[BranchInsight]| list.iter().map(branch_row).collect::<Vec<_>>();
    let releases = &report.releases;
    summary.tags_in_range = to_i32(releases.tags_in_window);
    summary.release_cadence_days = releases.average_days_between.map_or(-1, to_i32);
    if let Some(latest) = &releases.latest {
        summary.latest_tag = latest.name.clone();
        summary.commits_since_tag = to_i32(latest.commits_since);
    }
    let tag_timeline = releases
        .timeline
        .iter()
        .map(|tag| {
            let day = window.day_of_time(tag.time);
            InsightRow {
                detail: civil_from_days(day).to_string(),
                number: to_i32((window.today - day).max(0)),
                ..row(tag.name.clone(), String::new(), 0.0)
            }
        })
        .collect();

    // Commit quality.
    let quality = &report.quality;
    let all_commits = u64::from(quality.commits);
    summary.conventional = gauge(u64::from(quality.conventional), all_commits);
    let fixes = u64::from(quality.count(CommitType::Fix));
    let features = u64::from(quality.count(CommitType::Feat));
    summary.fix_ratio = gauge(fixes, fixes + features);
    summary.merge_ratio = gauge(
        u64::from(quality.merges),
        all_commits + u64::from(quality.merges),
    );
    summary.signed = gauge(
        u64::from(quality.signatures.signed()),
        u64::from(quality.signatures.sampled),
    );
    summary.median_lines = format_count(quality.median_lines);
    summary.long_subjects = to_i32(quality.long_subjects);
    summary.reverts = to_i32(quality.reverts);
    summary.unfinished = to_i32(quality.unfinished);
    let type_parts: Vec<(String, u64)> = quality
        .types
        .iter()
        .map(|(kind, count)| (commit_type_label(*kind).to_owned(), u64::from(*count)))
        .collect();
    let commit_types = segments(&type_parts, TOP_LANGUAGES);
    let size_max = quality.size_buckets.iter().copied().max().unwrap_or(0);
    let mut lower = 0_u64;
    let commit_sizes = quality
        .size_buckets
        .iter()
        .enumerate()
        .map(|(index, count)| {
            let label = match COMMIT_SIZE_BUCKETS.get(index) {
                Some(&upper) if index == 0 => format!("\u{2264}{}", format_count(upper)),
                Some(&upper) => {
                    format!("{}\u{2013}{}", format_count(lower + 1), format_count(upper))
                }
                None => format!(">{}", format_count(lower)),
            };
            lower = COMMIT_SIZE_BUCKETS.get(index).copied().unwrap_or(lower);
            InsightRow {
                number: to_i32(*count),
                tint: to_i32(index),
                ..row(
                    label,
                    format_count(u64::from(*count)),
                    fraction(u64::from(*count), u64::from(size_max)),
                )
            }
        })
        .collect();
    let large_max = quality.large_commits.first().map_or(0, |c| c.lines);
    let large_commits = quality
        .large_commits
        .iter()
        .map(|commit| InsightRow {
            detail: commit.id.chars().take(8).collect(),
            ..row(
                commit.subject.clone(),
                format_count(commit.lines),
                fraction(commit.lines, large_max),
            )
        })
        .collect();

    // Working habits.
    let habits = &report.habits;
    summary.peak_hour = habits.peak_hour().map_or(-1, i32::from);
    summary.weekend = if habits.commits > 0 {
        share_gauge(habits.weekend_share())
    } else {
        Gauge::default()
    };
    let hour_max = habits.hours.iter().copied().max().unwrap_or(0);
    let hours = habits
        .hours
        .iter()
        .enumerate()
        .map(|(hour, count)| InsightRow {
            number: to_i32(hour),
            ..row(
                String::new(),
                format_count(u64::from(*count)),
                fraction(u64::from(*count), u64::from(hour_max)),
            )
        })
        .collect();
    let zone_max = habits.utc_offsets.iter().map(|z| z.1).max().unwrap_or(0);
    let time_zones = habits
        .utc_offsets
        .iter()
        .map(|(offset, count)| InsightRow {
            number: to_i32(*count),
            ..row(
                utc_offset_label(*offset),
                format_count(u64::from(*count)),
                fraction(u64::from(*count), u64::from(zone_max)),
            )
        })
        .collect();
    let habit_authors = habits
        .authors
        .iter()
        .map(|author| author.name.clone())
        .collect();

    DashboardViewModel {
        summary,
        points,
        heatmap,
        heatmap_months,
        punch_card,
        contributors: people,
        ai_agents,
        languages,
        hotspots,
        churn,
        largest_files,
        largest_blobs,
        large_binaries,
        coupling,
        recent_branches: branch_rows(&branches.recent),
        stale_branches: branch_rows(&branches.stale),
        merged_branches: branch_rows(&branches.merged),
        gone_branches: branch_rows(&branches.gone),
        unpublished_branches: branch_rows(&branches.unpublished),
        tag_timeline,
        commit_types,
        commit_sizes,
        large_commits,
        hours,
        time_zones,
        habit_authors,
        owners,
        directories,
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::{
        BlameRecord, CommitRecord, FileStat, Identity, InsightData, LocalTime, TagRecord,
        TrackedFile, build_report, services::insights::ownership::ownership,
    };

    use super::*;

    const DAY: i64 = 86_400;
    /// 2026-11-27 12:00 UTC.
    const NOW: i64 = 20_784 * DAY + 12 * 3_600;

    fn commit(email: &str, days_ago: i64, subject: &str, lines: u32) -> CommitRecord {
        CommitRecord {
            id: format!("{days_ago:040}"),
            parent_count: 1,
            author: Identity::new(email.split('@').next().unwrap_or(email), email),
            committer_email: email.to_owned(),
            authored: LocalTime::new(NOW - days_ago * DAY, 0),
            subject: subject.to_owned(),
            co_authors: Vec::new(),
            files: vec![FileStat {
                path: "src/a.rs".to_owned(),
                added: Some(lines),
                deleted: Some(1),
            }],
        }
    }

    fn data() -> InsightData {
        InsightData {
            commits: vec![
                commit("ada@x", 0, "feat: a", 10),
                commit("ada@x", 1, "fix: b", 5),
                commit("bob@x", 2, "docs: c", 2),
                commit("bob@x", 40, "feat: old", 1),
            ],
            total_commits: 4,
            files: vec![
                TrackedFile {
                    path: "src/a.rs".to_owned(),
                    size: 2_048,
                    lfs: false,
                },
                TrackedFile {
                    path: "README.md".to_owned(),
                    size: 100,
                    lfs: false,
                },
            ],
            tags: vec![TagRecord {
                name: "v1".to_owned(),
                time: NOW - 3 * DAY,
            }],
            ..InsightData::default()
        }
    }

    static NO_WORKING_COPY: WorkingCopyFacts = WorkingCopyFacts {
        branch: String::new(),
        head: String::new(),
        staged: 0,
        unstaged: 0,
        untracked: 0,
        conflicted: 0,
        has_upstream: false,
        ahead: 0,
        behind: 0,
        stashes: 0,
    };

    fn input<'a>(report: Option<&'a DashboardReport>) -> DashboardInput<'a> {
        DashboardInput {
            load: DashboardLoad::Ready,
            range: InsightRange::Days30,
            report,
            working_copy: &NO_WORKING_COPY,
            ownership: OwnershipProgress::default(),
            habits_author_index: 0,
        }
    }

    #[test]
    fn counts_are_short() {
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1_234), "1.2k");
        assert_eq!(format_count(45_678), "46k");
        assert_eq!(format_count(3_100_000), "3.1M");
        assert_eq!(format_count(45_000_000), "45M");
    }

    #[test]
    fn deltas_compare_with_the_previous_period() {
        assert_eq!(delta(12, Some(10)), ("+20%".to_owned(), Trend::Up));
        assert_eq!(delta(5, Some(10)), ("\u{2212}50%".to_owned(), Trend::Down));
        assert_eq!(delta(10, Some(10)), ("0%".to_owned(), Trend::Flat));
        assert_eq!(delta(3, Some(0)), (String::new(), Trend::None));
        assert_eq!(delta(3, None), (String::new(), Trend::None));
    }

    #[test]
    fn gauges_need_something_to_measure() {
        assert_eq!(gauge(0, 0), Gauge::default());
        let half = gauge(1, 2);
        assert!(half.available);
        assert!((half.fraction - 0.5).abs() < 1e-6);
        assert_eq!(half.value, "50%");
        assert_eq!(gauge(5, 2).value, "100%");
    }

    #[test]
    fn line_paths_span_the_view_box() {
        let (line, area) = line_paths(&[0.0, 1.0, 0.5]);
        assert_eq!(line, "M0.0 1000.0 L500.0 100.0 L1000.0 550.0");
        assert!(area.starts_with(&line));
        assert!(area.ends_with("L1000.0 1000.0 L0.0 1000.0 Z"));
        let (single, _) = line_paths(&[1.0]);
        assert_eq!(single, "M0.0 100.0 L1000.0 100.0");
        assert_eq!(line_paths(&[]), (String::new(), String::new()));
    }

    #[test]
    fn segments_group_the_rest_as_other() {
        let parts: Vec<(String, u64)> = [("Rust", 50), ("", 10), ("Slint", 30), ("Go", 10)]
            .into_iter()
            .map(|(name, amount)| (name.to_owned(), amount))
            .collect();
        let slices = segments(&parts, 2);
        // Kept: Rust, the unlabeled part (merged into other); rest: Slint, Go.
        assert_eq!(slices.len(), 2);
        assert_eq!(slices[0].label, "Rust");
        assert_eq!(slices[0].tint, 0);
        assert_eq!(slices[1].label, "");
        assert_eq!(slices[1].tint, -1);
        assert_eq!(slices[1].value, "50%");
        assert!((slices[1].end - 1.0).abs() < 1e-6);
        assert!(segments(&[], 3).is_empty());
        let whole = segments(&[("Rust".to_owned(), 7)], 3);
        assert!((whole[0].end - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn utc_offsets_read_as_hours_and_minutes() {
        assert_eq!(utc_offset_label(120), "UTC+02:00");
        assert_eq!(utc_offset_label(-330), "UTC\u{2212}05:30");
        assert_eq!(utc_offset_label(0), "UTC+00:00");
    }

    #[test]
    fn a_report_fills_every_section() {
        let report = build_report(&data(), InsightRange::Days30, LocalTime::new(NOW, 0), None);
        let view = present_dashboard(&input(Some(&report)));
        let summary = &view.summary;
        assert_eq!(summary.load, DashboardLoad::Ready);
        assert_eq!(summary.bucket, ChartBucket::Day);
        assert_eq!(summary.total_commits, "4");
        assert_eq!(summary.age_days, 40);
        assert_eq!(summary.first_commit, "2026-10-18");
        assert_eq!(summary.last_commit_days, 0);
        assert_eq!(summary.kpi_commits.value, "3");
        assert_eq!(summary.kpi_commits.delta, "+200%");
        assert_eq!(summary.kpi_commits.trend, Trend::Up);
        assert!(summary.kpi_commits.spark.starts_with('M'));
        assert_eq!(summary.kpi_authors.value, "2");
        assert_eq!(summary.files, "2");
        assert_eq!(summary.tracked_size.value, "2.1");
        assert_eq!(view.points.len(), 30);
        assert_eq!(view.points[29].commits, 1);
        assert_eq!((view.points[29].month, view.points[29].day), (11, 27));
        assert!((view.points[29].commits_fraction - 1.0).abs() < 1e-6);
        assert_eq!(view.heatmap.len(), 53 * 7);
        assert!(view.heatmap.iter().any(|cell| cell.future) || view.heatmap.last().is_some());
        assert!(!view.heatmap_months.is_empty());
        assert_eq!(view.punch_card.len(), 168);
        assert_eq!(view.contributors[0].label, "ada");
        assert_eq!(view.contributors[0].initials, "a");
        assert_eq!(view.contributors[0].value, "2");
        assert_eq!(view.languages[0].label, "Rust");
        assert_eq!(view.hotspots[0].label, "src/a.rs");
        assert_eq!(
            view.largest_files[0].size_unit,
            Some(crate::view_models::SizeUnit::Kilobytes)
        );
        assert_eq!(view.tag_timeline[0].number, 3);
        assert_eq!(summary.conventional.value, "100%");
        assert_eq!(summary.fix_ratio.value, "50%");
        assert_eq!(view.commit_types.len(), 3);
        assert_eq!(view.commit_sizes.len(), 6);
        assert_eq!(view.commit_sizes[0].label, "\u{2264}10");
        assert_eq!(view.commit_sizes[1].label, "11\u{2013}50");
        assert_eq!(view.commit_sizes[5].label, ">1.0k");
        assert_eq!(view.hours.len(), 24);
        assert_eq!(summary.peak_hour, 12);
        assert_eq!(view.time_zones[0].label, "UTC+00:00");
        assert_eq!(view.habit_authors.len(), 2);
        assert!(!summary.signed.available);
        assert_eq!(summary.ownership, OwnershipState::NotStarted);
    }

    #[test]
    fn without_a_report_only_the_state_is_shown() {
        let view = present_dashboard(&DashboardInput {
            load: DashboardLoad::Loading,
            ..input(None)
        });
        assert_eq!(view.summary.load, DashboardLoad::Loading);
        assert_eq!(view.summary.age_days, -1);
        assert!(view.points.is_empty());
    }

    #[test]
    fn ownership_lists_owners_and_directories() {
        let measured = ownership(&[BlameRecord {
            path: "src/a.rs".to_owned(),
            authors: vec![
                (Identity::new("Ada Lovelace", "ada@x"), 30),
                (Identity::new("Bob", "bob@x"), 10),
            ],
        }]);
        let view = present_dashboard(&DashboardInput {
            ownership: OwnershipProgress {
                state: OwnershipState::Ready,
                done: 1,
                total: 1,
                result: Some(&measured),
            },
            ..input(None)
        });
        assert_eq!(view.summary.ownership, OwnershipState::Ready);
        assert_eq!(view.summary.bus_factor, 1);
        assert_eq!(view.summary.owned_lines, "40");
        assert_eq!(view.owners[0].label, "Ada Lovelace");
        assert_eq!(view.owners[0].initials, "AL");
        assert_eq!(view.owners[0].value, "75%");
        assert!((view.owners[1].fraction - 1.0 / 3.0).abs() < 1e-6);
        assert_eq!(view.directories[0].label, "src/");
        assert_eq!(view.directories[0].detail, "Ada Lovelace");
    }

    #[test]
    fn branch_rows_show_age_and_divergence() {
        let row = branch_row(&BranchInsight {
            name: "feature".to_owned(),
            age_days: 12,
            last_author: "Ada".to_owned(),
            divergence: Some(cherry_git_domain::AheadBehind {
                ahead: 2,
                behind: 5,
            }),
        });
        assert_eq!(
            (row.label.as_str(), row.number, row.ahead, row.behind),
            ("feature", 12, 2, 5)
        );
        assert!(row.has_divergence);
    }
}

#[cfg(test)]
mod working_copy_tests {
    use cherry_git_domain::{AheadBehind, Head, RepositorySnapshot, WorkingTreeStatus};

    use super::working_copy_facts;

    #[test]
    fn facts_come_from_the_snapshot() {
        assert_eq!(working_copy_facts(None), super::WorkingCopyFacts::default());
        let snapshot = RepositorySnapshot {
            root: "/repo".into(),
            head: Head::Branch("main".to_owned()),
            head_commit: Some("0123456789abcdef".to_owned()),
            upstream: Some(AheadBehind {
                ahead: 1,
                behind: 2,
            }),
            unpublished_commits: None,
            unpushed_commit_ids: Vec::new(),
            local_branches: vec![],
            remote_branches: vec![],
            tags: vec![],
            stashes: vec![],
            submodules: vec![],
            worktrees: vec![],
            commits: vec![],
            working_tree: WorkingTreeStatus {
                changed: 3,
                staged: 1,
                untracked: 2,
                conflicted: 0,
                ..WorkingTreeStatus::default()
            },
            last_fetch: None,
            remote_url: None,
            remotes: vec![],
            operation: None,
        };
        let facts = working_copy_facts(Some(&snapshot));
        assert_eq!(facts.branch, "main");
        assert_eq!(facts.head, "01234567");
        assert_eq!((facts.unstaged, facts.staged, facts.untracked), (3, 1, 2));
        assert!(facts.has_upstream);
        assert_eq!((facts.ahead, facts.behind), (1, 2));
    }
}
