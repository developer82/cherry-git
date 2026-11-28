//! Dashboard view model → `DashboardBridge` properties.
//!
//! Lists are updated in place when their length is unchanged, so rows keep
//! their views (and animate to new values) across refreshes.

use cherry_git_domain::InsightRange;
use slint::{ComponentHandle, ModelRc, SharedString};

use super::main_area::{model, update_in_place};
use super::storage::size_unit_to_slint;
use crate::ui::{
    ChartBucketKind, ChartPointData, DashboardBridge, DashboardData, DashboardLoad as SlintLoad,
    DashboardTexts, DropdownItem, GaugeData, HeatCellData, InsightRangeChoice, InsightRowData,
    KpiData, MainWindow, MonthMarkData, OwnershipStateKind, SegmentData, SizeUnit as SlintSizeUnit,
    TrendKind,
};
use crate::view_models::{
    ChartBucket, ChartPoint, DashboardLoad, DashboardSummary, DashboardViewModel, Gauge, HeatCell,
    InsightRow, Kpi, MonthMark, OwnershipState, Segment, Trend,
};

/// Shows `view` on the Dashboard screen. Must be called on the Slint event
/// loop thread.
pub(crate) fn apply_dashboard(window: &MainWindow, view: &DashboardViewModel) {
    let bridge = window.global::<DashboardBridge>();
    bridge.set_data(summary_data(&view.summary));

    macro_rules! list {
        ($get:ident, $set:ident, $rows:expr, $convert:expr) => {
            bridge.$set(update_in_place(bridge.$get(), model($rows, $convert)));
        };
    }
    list!(get_points, set_points, &view.points, point_data);
    list!(get_heatmap, set_heatmap, &view.heatmap, heat_data);
    list!(
        get_heatmap_months,
        set_heatmap_months,
        &view.heatmap_months,
        month_data
    );
    list!(get_punch_card, set_punch_card, &view.punch_card, row_data);
    list!(
        get_contributors,
        set_contributors,
        &view.contributors,
        row_data
    );
    list!(get_ai_agents, set_ai_agents, &view.ai_agents, row_data);
    list!(get_languages, set_languages, &view.languages, segment_data);
    list!(get_hotspots, set_hotspots, &view.hotspots, row_data);
    list!(get_churn, set_churn, &view.churn, row_data);
    list!(
        get_largest_files,
        set_largest_files,
        &view.largest_files,
        row_data
    );
    list!(
        get_largest_blobs,
        set_largest_blobs,
        &view.largest_blobs,
        row_data
    );
    list!(
        get_large_binaries,
        set_large_binaries,
        &view.large_binaries,
        row_data
    );
    list!(get_coupling, set_coupling, &view.coupling, row_data);
    list!(
        get_recent_branches,
        set_recent_branches,
        &view.recent_branches,
        row_data
    );
    list!(
        get_stale_branches,
        set_stale_branches,
        &view.stale_branches,
        row_data
    );
    list!(
        get_merged_branches,
        set_merged_branches,
        &view.merged_branches,
        row_data
    );
    list!(
        get_gone_branches,
        set_gone_branches,
        &view.gone_branches,
        row_data
    );
    list!(
        get_unpublished_branches,
        set_unpublished_branches,
        &view.unpublished_branches,
        row_data
    );
    list!(
        get_tag_timeline,
        set_tag_timeline,
        &view.tag_timeline,
        row_data
    );
    list!(
        get_commit_types,
        set_commit_types,
        &view.commit_types,
        segment_data
    );
    list!(
        get_commit_sizes,
        set_commit_sizes,
        &view.commit_sizes,
        row_data
    );
    list!(
        get_large_commits,
        set_large_commits,
        &view.large_commits,
        row_data
    );
    list!(get_hours, set_hours, &view.hours, row_data);
    list!(get_time_zones, set_time_zones, &view.time_zones, row_data);
    list!(get_owners, set_owners, &view.owners, row_data);
    list!(
        get_directories,
        set_directories,
        &view.directories,
        row_data
    );
    let everyone = window.global::<DashboardTexts>().get_everyone();
    bridge.set_habit_authors(habit_authors(
        bridge.get_habit_authors(),
        everyone,
        &view.habit_authors,
    ));
}

/// `everyone` (the translated first choice) followed by the authors;
/// unchanged choices keep the model.
fn habit_authors(
    current: ModelRc<DropdownItem>,
    everyone: SharedString,
    authors: &[String],
) -> ModelRc<DropdownItem> {
    let everyone = DropdownItem {
        label: everyone,
        enabled: true,
    };
    let next = model(
        &std::iter::once(everyone)
            .chain(authors.iter().map(|name| DropdownItem {
                label: name.as_str().into(),
                enabled: true,
            }))
            .collect::<Vec<_>>(),
        Clone::clone,
    );
    update_in_place(current, next)
}

/// The range a Slint choice names.
pub(crate) fn range_from_slint(range: InsightRangeChoice) -> InsightRange {
    match range {
        InsightRangeChoice::Days30 => InsightRange::Days30,
        InsightRangeChoice::Days90 => InsightRange::Days90,
        InsightRangeChoice::Year => InsightRange::Year,
        InsightRangeChoice::All => InsightRange::All,
    }
}

fn range_to_slint(range: InsightRange) -> InsightRangeChoice {
    match range {
        InsightRange::Days30 => InsightRangeChoice::Days30,
        InsightRange::Days90 => InsightRangeChoice::Days90,
        InsightRange::Year => InsightRangeChoice::Year,
        InsightRange::All => InsightRangeChoice::All,
    }
}

fn text(value: &str) -> SharedString {
    value.into()
}

fn kpi_data(kpi: &Kpi) -> KpiData {
    KpiData {
        value: text(&kpi.value),
        delta: text(&kpi.delta),
        trend: match kpi.trend {
            Trend::None => TrendKind::None,
            Trend::Up => TrendKind::Up,
            Trend::Down => TrendKind::Down,
            Trend::Flat => TrendKind::Flat,
        },
        spark: text(&kpi.spark),
    }
}

fn gauge_data(gauge: &Gauge) -> GaugeData {
    GaugeData {
        fraction: gauge.fraction,
        value: text(&gauge.value),
        available: gauge.available,
    }
}

fn point_data(point: &ChartPoint) -> ChartPointData {
    ChartPointData {
        year: point.year,
        month: point.month,
        day: point.day,
        commits: point.commits,
        lines_added: text(&point.lines_added),
        lines_deleted: text(&point.lines_deleted),
        commits_fraction: point.commits_fraction,
        added_fraction: point.added_fraction,
        deleted_fraction: point.deleted_fraction,
    }
}

fn heat_data(cell: &HeatCell) -> HeatCellData {
    HeatCellData {
        level: cell.level,
        count: cell.count,
        year: cell.year,
        month: cell.month,
        day: cell.day,
        future: cell.future,
    }
}

fn month_data(mark: &MonthMark) -> MonthMarkData {
    MonthMarkData {
        column: mark.column,
        month: mark.month,
    }
}

fn segment_data(segment: &Segment) -> SegmentData {
    SegmentData {
        label: text(&segment.label),
        value: text(&segment.value),
        start: segment.start,
        end: segment.end,
        tint: segment.tint,
    }
}

fn row_data(row: &InsightRow) -> InsightRowData {
    InsightRowData {
        label: text(&row.label),
        detail: text(&row.detail),
        value: text(&row.value),
        fraction: row.fraction,
        tint: row.tint,
        avatar: row.avatar,
        initials: text(&row.initials),
        number: row.number,
        ahead: row.ahead,
        behind: row.behind,
        has_divergence: row.has_divergence,
        has_size: row.size_unit.is_some(),
        size_unit: row
            .size_unit
            .map_or(SlintSizeUnit::Bytes, size_unit_to_slint),
    }
}

fn summary_data(summary: &DashboardSummary) -> DashboardData {
    let copy = &summary.working_copy;
    DashboardData {
        load: match summary.load {
            DashboardLoad::Idle => SlintLoad::Idle,
            DashboardLoad::Loading => SlintLoad::Loading,
            DashboardLoad::Ready => SlintLoad::Ready,
            DashboardLoad::Failed => SlintLoad::Failed,
        },
        range: range_to_slint(summary.range),
        truncated: summary.truncated,
        loaded_commits: text(&summary.loaded_commits),
        bucket: match summary.bucket {
            ChartBucket::Day => ChartBucketKind::Day,
            ChartBucket::Week => ChartBucketKind::Week,
            ChartBucket::Month => ChartBucketKind::Month,
        },
        branch: text(&copy.branch),
        head: text(&copy.head),
        staged: copy.staged,
        changed: copy.unstaged,
        untracked: copy.untracked,
        conflicted: copy.conflicted,
        has_upstream: copy.has_upstream,
        ahead: copy.ahead,
        behind: copy.behind,
        stashes: copy.stashes,
        total_commits: text(&summary.total_commits),
        age_days: summary.age_days,
        first_commit: text(&summary.first_commit),
        last_commit_days: summary.last_commit_days,
        contributors_all_time: text(&summary.contributors_all_time),
        local_branches: text(&summary.local_branches),
        remote_branches: text(&summary.remote_branches),
        tags: text(&summary.tags),
        files: text(&summary.files),
        tracked_size: text(&summary.tracked_size.value),
        tracked_size_unit: size_unit_to_slint(summary.tracked_size.unit),
        objects_size: text(&summary.objects_size.value),
        objects_size_unit: size_unit_to_slint(summary.objects_size.unit),
        kpi_commits: kpi_data(&summary.kpi_commits),
        kpi_lines: kpi_data(&summary.kpi_lines),
        kpi_authors: kpi_data(&summary.kpi_authors),
        kpi_active_days: kpi_data(&summary.kpi_active_days),
        activity_line: text(&summary.activity_line),
        activity_area: text(&summary.activity_area),
        activity_peak: text(&summary.activity_peak),
        lines_added: text(&summary.lines_added),
        lines_deleted: text(&summary.lines_deleted),
        heatmap_total: text(&summary.heatmap_total),
        longest_streak: summary.longest_streak,
        current_streak: summary.current_streak,
        newcomers: summary.newcomers,
        committed_by_others: summary.committed_by_others,
        ai_share: gauge_data(&summary.ai_share),
        stale_files: summary.stale_files,
        lfs_files: summary.lfs_files,
        default_branch: text(&summary.default_branch),
        stale_branches: summary.stale_branches,
        merged_branches: summary.merged_branches,
        tags_in_range: summary.tags_in_range,
        release_cadence_days: summary.release_cadence_days,
        latest_tag: text(&summary.latest_tag),
        commits_since_tag: summary.commits_since_tag,
        conventional: gauge_data(&summary.conventional),
        fix_ratio: gauge_data(&summary.fix_ratio),
        merge_ratio: gauge_data(&summary.merge_ratio),
        signed: gauge_data(&summary.signed),
        median_lines: text(&summary.median_lines),
        long_subjects: summary.long_subjects,
        reverts: summary.reverts,
        unfinished: summary.unfinished,
        peak_hour: summary.peak_hour,
        weekend: gauge_data(&summary.weekend),
        habits_author_index: summary.habits_author_index,
        ownership: match summary.ownership {
            OwnershipState::NotStarted => OwnershipStateKind::NotStarted,
            OwnershipState::Running => OwnershipStateKind::Running,
            OwnershipState::Ready => OwnershipStateKind::Ready,
            OwnershipState::Failed => OwnershipStateKind::Failed,
        },
        ownership_done: summary.ownership_done,
        ownership_total: summary.ownership_total,
        bus_factor: summary.bus_factor,
        owned_lines: text(&summary.owned_lines),
    }
}

/// Number of habits filter choices shown (for tests).
#[cfg(test)]
pub(crate) fn habit_choice_count(window: &MainWindow) -> usize {
    use slint::Model;
    window
        .global::<DashboardBridge>()
        .get_habit_authors()
        .row_count()
}
