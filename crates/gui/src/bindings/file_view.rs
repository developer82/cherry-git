//! File view view model → the Slint `FileViewBridge` global.

use cherry_git_domain::{ChangeKind, FileHistoryView, TimelineRange};
use slint::{ComponentHandle, Model, ModelRc};

use super::main_area::{diff_line, file_change, model, slint_int, split_diff_row, sync_in_place};
use crate::presenters::{diff_columns, shown_text};
use crate::ui::{
    BlameLineData, FileHistoryChange, FileHistoryRowData, FileHistoryViewChoice,
    FilePickerItemData, FilePickerKind, FilePickerSection, FileSideKind, FileViewBridge,
    FileViewLineData, FileViewLoad as SlintLoad, FileViewMode as SlintMode,
    FileViewProblem as SlintProblem, MainWindow, TimelineLaneData, TimelinePointData,
    TimelineRangeChoice, TimelineTickData,
};
use crate::view_models::{
    BlameRowView, FileViewLoad, FileViewMode, FileViewProblem, FileViewViewModel, HistoryRowView,
    PickerItemView, PickerKind, PickerSection, SideKind,
};

/// Shows `view` in the file view. Lists are updated in place, so rows that
/// stay keep their views (and their hover animations). Must be called on
/// the Slint event loop thread.
pub(crate) fn apply_file_view(window: &MainWindow, view: &FileViewViewModel) {
    let bridge = window.global::<FileViewBridge>();
    bridge.set_open(view.open);
    bridge.set_mode(match view.mode {
        FileViewMode::Compare => SlintMode::Compare,
        FileViewMode::History => SlintMode::History,
        FileViewMode::Timeline => SlintMode::Timeline,
    });
    bridge.set_path(view.path.as_str().into());
    bridge.set_folder(view.folder);
    bridge.set_load(load(view.load));
    bridge.set_problem(problem(view.problem));
    bridge.set_left_kind(side_kind(view.left.kind));
    bridge.set_left_title(view.left.title.as_str().into());
    bridge.set_left_detail(view.left.detail.as_str().into());
    bridge.set_right_kind(side_kind(view.right.kind));
    bridge.set_right_title(view.right.title.as_str().into());
    bridge.set_right_detail(view.right.detail.as_str().into());
    bridge.set_can_swap(view.can_swap);
    bridge.set_diff(sync_in_place(
        bridge.get_diff(),
        model(&view.diff, |line| diff_line(line, -1)),
    ));
    bridge.set_split_diff(sync_in_place(
        bridge.get_split_diff(),
        model(&view.split_diff, |row| split_diff_row(row, 0)),
    ));
    bridge.set_diff_columns(slint_int(diff_columns(&view.diff)));
    bridge.set_history(sync_in_place(
        bridge.get_history(),
        model(&view.history, history_row),
    ));
    bridge.set_history_selected(view.history_selected.map_or(-1, slint_int));
    bridge.set_has_more(view.has_more);
    bridge.set_loading_more(view.loading_more);
    bridge.set_history_view(match view.history_view {
        FileHistoryView::Diff => FileHistoryViewChoice::Diff,
        FileHistoryView::File => FileHistoryViewChoice::File,
        FileHistoryView::Blame => FileHistoryViewChoice::Blame,
    });
    bridge.set_detail_load(load(view.detail_load));
    bridge.set_detail_problem(problem(view.detail_problem));
    bridge.set_folder_files(sync_in_place(
        bridge.get_folder_files(),
        model(&view.folder_files, file_change),
    ));
    bridge.set_file_lines(sync_in_place(
        bridge.get_file_lines(),
        model(&view.file_lines, |(number, text)| FileViewLineData {
            number: number.to_string().into(),
            text: shown_text(text).as_ref().into(),
        }),
    ));
    bridge.set_blame_lines(sync_in_place(
        bridge.get_blame_lines(),
        model(&view.blame, blame_line),
    ));
    bridge.set_timeline_range(match view.timeline_range {
        TimelineRange::Month => TimelineRangeChoice::Month,
        TimelineRange::HalfYear => TimelineRangeChoice::HalfYear,
        TimelineRange::Year => TimelineRangeChoice::Year,
        TimelineRange::All => TimelineRangeChoice::All,
    });
    bridge.set_lanes(model(&view.lanes, |lane| TimelineLaneData {
        author: lane.author.as_str().into(),
        commits: slint_int(lane.commits),
        others: lane.others,
    }));
    bridge.set_points(sync_in_place(
        bridge.get_points(),
        model(&view.points, |point| TimelinePointData {
            x: point.x,
            lane: slint_int(point.lane),
            size: point.size,
            added: point.added,
            deleted: point.deleted,
            short_id: point.short_id.as_str().into(),
            subject: point.subject.as_str().into(),
            author: point.author.as_str().into(),
            date: point.date.as_str().into(),
            additions: slint_int(point.additions),
            deletions: slint_int(point.deletions),
            row: slint_int(point.row),
        }),
    ));
    bridge.set_ticks(model(&view.ticks, |tick| TimelineTickData {
        x: tick.x,
        label: tick.label.as_str().into(),
    }));
    bridge.set_timeline_dirty(view.timeline_dirty);
    match &view.picker {
        Some(picker) => {
            bridge.set_picker_kind(match picker.kind {
                PickerKind::Commits => FilePickerKind::Commits,
                PickerKind::Refs => FilePickerKind::Refs,
                PickerKind::Remote => FilePickerKind::Remote,
            });
            bridge.set_picker_loading(picker.loading);
            let items: Vec<FilePickerItemData> = picker.items.iter().map(picker_item).collect();
            let shown: Vec<FilePickerItemData> = bridge.get_picker_items().iter().collect();
            // The pick moves in Slint (clicks, arrow keys); it is reset only
            // when the list changes.
            if !bridge.get_picker_open() || shown != items {
                bridge.set_picker_items(ModelRc::from(std::rc::Rc::new(slint::VecModel::from(
                    items,
                ))));
                bridge.set_picker_selected(picker.selected.map_or(-1, slint_int));
            }
            bridge.set_picker_open(true);
        }
        None => bridge.set_picker_open(false),
    }
}

/// The Rust history view for the one picked in Slint.
pub(crate) fn history_view_from_slint(choice: FileHistoryViewChoice) -> FileHistoryView {
    match choice {
        FileHistoryViewChoice::Diff => FileHistoryView::Diff,
        FileHistoryViewChoice::File => FileHistoryView::File,
        FileHistoryViewChoice::Blame => FileHistoryView::Blame,
    }
}

/// The timeline range for the one picked in Slint.
pub(crate) fn timeline_range_from_slint(choice: TimelineRangeChoice) -> TimelineRange {
    match choice {
        TimelineRangeChoice::Month => TimelineRange::Month,
        TimelineRangeChoice::HalfYear => TimelineRange::HalfYear,
        TimelineRangeChoice::Year => TimelineRange::Year,
        TimelineRangeChoice::All => TimelineRange::All,
    }
}

fn load(load: FileViewLoad) -> SlintLoad {
    match load {
        FileViewLoad::Idle => SlintLoad::Idle,
        FileViewLoad::Loading => SlintLoad::Loading,
        FileViewLoad::Ready => SlintLoad::Ready,
        FileViewLoad::Empty => SlintLoad::Empty,
        FileViewLoad::Failed => SlintLoad::Failed,
    }
}

fn problem(problem: FileViewProblem) -> SlintProblem {
    match problem {
        FileViewProblem::None => SlintProblem::None,
        FileViewProblem::NotText => SlintProblem::NotText,
        FileViewProblem::Missing => SlintProblem::Missing,
        FileViewProblem::Failed => SlintProblem::Failed,
    }
}

fn side_kind(kind: SideKind) -> FileSideKind {
    match kind {
        SideKind::None => FileSideKind::None,
        SideKind::Working => FileSideKind::Working,
        SideKind::Commit => FileSideKind::Commit,
        SideKind::Reference => FileSideKind::Reference,
    }
}

fn history_row(row: &HistoryRowView) -> FileHistoryRowData {
    FileHistoryRowData {
        uncommitted: row.uncommitted,
        short_id: row.short_id.as_str().into(),
        subject: row.subject.as_str().into(),
        author: row.author.as_str().into(),
        date: row.date.as_str().into(),
        change: match row.change {
            ChangeKind::Added => FileHistoryChange::Added,
            ChangeKind::Deleted => FileHistoryChange::Deleted,
            ChangeKind::Renamed => FileHistoryChange::Renamed,
            ChangeKind::Modified => FileHistoryChange::Modified,
        },
        additions: slint_int(row.additions),
        deletions: slint_int(row.deletions),
        renamed_from: row.renamed_from.as_str().into(),
        selected: row.selected,
    }
}

fn blame_line(line: &BlameRowView) -> BlameLineData {
    BlameLineData {
        number: line.number.to_string().into(),
        text: shown_text(&line.text).as_ref().into(),
        first: line.first,
        short_id: line.short_id.as_str().into(),
        author: line.author.as_str().into(),
        date: line.date.as_str().into(),
        summary: line.summary.as_str().into(),
        age: i32::from(line.age),
        uncommitted: line.uncommitted,
        row: line.row.map_or(-1, slint_int),
    }
}

fn picker_item(item: &PickerItemView) -> FilePickerItemData {
    FilePickerItemData {
        heading: item.heading.is_some(),
        section: match item.heading {
            None => FilePickerSection::None,
            Some(PickerSection::Branches) => FilePickerSection::Branches,
            Some(PickerSection::RemoteBranches) => FilePickerSection::RemoteBranches,
            Some(PickerSection::Tags) => FilePickerSection::Tags,
        },
        label: item.label.as_str().into(),
        detail: item.detail.as_str().into(),
        item: slint_int(item.item),
    }
}
