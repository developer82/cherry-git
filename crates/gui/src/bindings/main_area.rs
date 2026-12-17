//! Main window body (sidebar, history, inspector, agent) view
//! models → Slint data.

use std::rc::Rc;

use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};

use super::readme::styled;
use crate::presenters::{diff_columns, shown_text};
use crate::state::repository::RepositoryViews;
use crate::ui::{
    CommitDetailData, CommitRowData, DiffLineData, DiffLineKind as SlintDiffLineKind,
    FileChangeData, FileStatus as SlintFileStatus, GraphNodeStyle as SlintGraphNodeStyle,
    GraphStrokeData, HistoryBridge, HistoryFilterKind, MainWindow, MessagePartData,
    RecentRepositoryData, RefBadgeData, RefKind as SlintRefKind,
    RepositoryError as SlintRepositoryError, SidebarData, SidebarItemData,
    SidebarItemKind as SlintSidebarItemKind, SidebarSectionData,
    SidebarSectionKind as SlintSidebarSectionKind, SidebarTint as SlintSidebarTint,
    SplitDiffRowData, SyncAgeUnit as SlintSyncAgeUnit, WorkspaceItemData,
    WorkspaceKind as SlintWorkspaceKind, WorktreeBridge,
};
use crate::view_models::{
    CommitDetailViewModel, CommitRow, CommitRowKind, DiffLine, DiffLineKind, FileChange,
    FileStatus, GraphNodeStyle, HistoryFilter, HistoryViewModel, RecentRepositoryItem, RefBadge,
    RefKind, RepositoryErrorKind, SidebarItem, SidebarItemKind, SidebarSection, SidebarSectionKind,
    SidebarTint, SidebarViewModel, SplitDiffRow, SyncAge, WorkspaceItem, WorkspaceKind,
};

/// Loaded profile photo of the author with a (normalized) email address.
pub(crate) type PhotoLookup<'a> = &'a dyn Fn(&str) -> Option<Image>;

/// Which parts of the [`RepositoryViews`] the window does not show yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StaleViews {
    pub history: bool,
    pub commit_detail: bool,
}

/// Applies the repository-dependent body content (the sidebar, and the
/// history and commit details when they are `stale`: both can be long),
/// with authors' photos from `photos`.
/// Must be called on the Slint event loop thread.
pub(crate) fn apply_repository_views(
    window: &MainWindow,
    views: &RepositoryViews,
    photos: PhotoLookup<'_>,
    stale: StaleViews,
) {
    window
        .global::<WorktreeBridge>()
        .set_open_index(views.sidebar.open_worktree.map_or(-1, slint_int));
    let mut sidebar = sidebar_data(&views.sidebar);
    // Keep the shown section and item views (update their rows in place) so
    // an expand/collapse or a selection change animates instead of the views
    // being rebuilt.
    let shown = window.get_sidebar();
    sidebar.sections = update_sections_in_place(shown.sections, sidebar.sections);
    // Keep the repository menu's rows too, so a render while it is open does
    // not rebuild them (a visible flicker).
    sidebar.recent = sync_in_place(shown.recent, sidebar.recent);
    window.set_sidebar(sidebar);
    if stale.history {
        apply_history(window, &views.history, photos);
    }
    if stale.commit_detail {
        apply_commit_detail(window, &views.commit_detail, photos);
    }
    window.set_details_open(views.details_open);
}

fn apply_history(window: &MainWindow, view: &HistoryViewModel, photos: PhotoLookup<'_>) {
    // Keep the shown history rows (update them in place) so a refresh does
    // not rebuild them: a rebuilt row replays its appear animations (the
    // upstream status badge fading in), which reads as a flicker.
    window.set_commits(update_commits_in_place(
        window.get_commits(),
        commit_rows(view, photos),
    ));
    let history = window.global::<HistoryBridge>();
    history.set_filter(history_filter_kind(view.filter));
    history.set_unpushed_count(slint_int(view.unpushed_count));
    history.set_has_head_commit(view.has_head_commit);
    history.set_current_branch(view.current_branch.as_str().into());
    history.set_operation_in_progress(view.operation_in_progress);
    history.set_cherry_pick_in_progress(view.cherry_pick_in_progress);
    history.set_has_commit_links(view.has_commit_links);
}

fn apply_commit_detail(window: &MainWindow, view: &CommitDetailViewModel, photos: PhotoLookup<'_>) {
    // Keep the shown file, diff, and message rows (update them in place) so
    // reading the same details again (e.g. after a fetch) does not rebuild
    // them, which flickers.
    let shown = window.get_commit_detail();
    let mut detail = commit_detail_data(view, photos);
    detail.body_lines = sync_in_place(shown.body_lines, detail.body_lines);
    detail.files = sync_in_place(shown.files, detail.files);
    detail.diff = sync_in_place(shown.diff, detail.diff);
    detail.split_diff = sync_in_place(shown.split_diff, detail.split_diff);
    window.set_commit_detail(detail);
}

/// Scrolls the commit history so row `index` is in view. Must be called on
/// the Slint event loop thread.
pub(crate) fn reveal_commit(window: &MainWindow, index: usize) {
    if let Ok(index) = i32::try_from(index) {
        window.invoke_reveal_commit(index);
    }
}

/// Converts a list into a Slint model.
pub(super) fn model<T: Clone + 'static, U>(items: &[U], convert: impl Fn(&U) -> T) -> ModelRc<T> {
    ModelRc::from(Rc::new(VecModel::from(
        items.iter().map(convert).collect::<Vec<_>>(),
    )))
}

/// `current` with the rows of `next` when `current` is a [`VecModel`] with
/// the same number of rows (existing row views are kept and updated);
/// otherwise `next`.
pub(super) fn update_in_place<T: Clone + 'static>(
    current: ModelRc<T>,
    next: ModelRc<T>,
) -> ModelRc<T> {
    let Some(rows) = current.as_any().downcast_ref::<VecModel<T>>() else {
        return next;
    };
    if rows.row_count() != next.row_count() {
        return next;
    }
    for (index, row) in next.iter().enumerate() {
        rows.set_row_data(index, row);
    }
    current
}

/// `current` updated to the rows of `next` when `current` is a
/// [`VecModel`]: rows at the same position are replaced only when they
/// changed, and rows are added or removed at the end, so existing row views
/// are kept. Otherwise `next`.
pub(super) fn sync_in_place<T: Clone + PartialEq + 'static>(
    current: ModelRc<T>,
    next: ModelRc<T>,
) -> ModelRc<T> {
    let Some(rows) = current.as_any().downcast_ref::<VecModel<T>>() else {
        return next;
    };
    for (index, row) in next.iter().enumerate() {
        match rows.row_data(index) {
            Some(shown) if shown == row => {}
            Some(_) => rows.set_row_data(index, row),
            None => rows.push(row),
        }
    }
    while rows.row_count() > next.row_count() {
        rows.remove(rows.row_count() - 1);
    }
    current
}

/// [`sync_in_place`] for history rows, also keeping the nested models
/// (references, message pieces, graph strokes) of each row that stays at
/// the same position.
fn update_commits_in_place(
    current: ModelRc<CommitRowData>,
    next: ModelRc<CommitRowData>,
) -> ModelRc<CommitRowData> {
    let next: Vec<_> = next
        .iter()
        .enumerate()
        .map(|(index, mut row)| {
            if let Some(shown) = current.row_data(index) {
                row.refs = sync_in_place(shown.refs, row.refs);
                row.message_parts = sync_in_place(shown.message_parts, row.message_parts);
                row.strokes = sync_in_place(shown.strokes, row.strokes);
            }
            row
        })
        .collect();
    sync_in_place(current, ModelRc::from(Rc::new(VecModel::from(next))))
}

/// [`update_in_place`] for sidebar sections, also keeping the item rows of
/// each section that stays at the same position.
fn update_sections_in_place(
    current: ModelRc<SidebarSectionData>,
    next: ModelRc<SidebarSectionData>,
) -> ModelRc<SidebarSectionData> {
    let next: Vec<_> = next
        .iter()
        .enumerate()
        .map(|(index, mut section)| {
            if let Some(shown) = current.row_data(index)
                && shown.kind == section.kind
            {
                section.items = update_in_place(shown.items, section.items);
            }
            section
        })
        .collect();
    update_in_place(current, ModelRc::from(Rc::new(VecModel::from(next))))
}

/// Converts a count or index to Slint's `int`, saturating at `i32::MAX`.
pub(super) fn slint_int(value: impl TryInto<i32>) -> i32 {
    value.try_into().unwrap_or(i32::MAX)
}

/// Text for an optional number; empty when absent.
fn optional_number(value: Option<u32>) -> SharedString {
    value
        .map(|value| value.to_string())
        .unwrap_or_default()
        .into()
}

pub(crate) fn sidebar_data(view_model: &SidebarViewModel) -> SidebarData {
    let (sync_unit, sync_amount) = age_data(view_model.sync);
    let (error, error_path) = match &view_model.error {
        None => (SlintRepositoryError::None, SharedString::new()),
        Some(error) => (
            match error.kind {
                RepositoryErrorKind::GitNotFound => SlintRepositoryError::GitNotFound,
                RepositoryErrorKind::MissingDirectory => SlintRepositoryError::MissingDirectory,
                RepositoryErrorKind::NotARepository => SlintRepositoryError::NotARepository,
                RepositoryErrorKind::Failed => SlintRepositoryError::Failed,
            },
            error.path.as_str().into(),
        ),
    };
    SidebarData {
        has_repository: view_model.has_repository,
        show_files: view_model.files,
        loading: view_model.loading,
        repo_name: view_model.repo_name.as_str().into(),
        repo_path: view_model.repo_path.as_str().into(),
        repo_initials: view_model.repo_initials.as_str().into(),
        recent: model(&view_model.recent, recent_repository),
        error,
        error_path,
        workspace: model(&view_model.workspace, workspace_item),
        sections: model(&view_model.sections, sidebar_section),
        sync_unit,
        sync_amount,
        folder_targets: model(&view_model.folder_targets, |label| label.as_str().into()),
        current_branch: view_model.current_branch.as_str().into(),
    }
}

fn recent_repository(item: &RecentRepositoryItem) -> RecentRepositoryData {
    RecentRepositoryData {
        name: item.name.as_str().into(),
        path: item.path.as_str().into(),
        branch: item.branch.as_str().into(),
        current: item.current,
        pinned: item.pinned,
        agent: super::agent_state_data(item.agent),
    }
}

fn workspace_item(item: &WorkspaceItem) -> WorkspaceItemData {
    WorkspaceItemData {
        kind: match item.kind {
            WorkspaceKind::Dashboard => SlintWorkspaceKind::Dashboard,
            WorkspaceKind::Readme => SlintWorkspaceKind::Readme,
            WorkspaceKind::Changes => SlintWorkspaceKind::Changes,
            // The Welcome screen is never a sidebar entry.
            WorkspaceKind::History | WorkspaceKind::Welcome => SlintWorkspaceKind::History,
        },
        count: optional_number(item.count),
        selected: item.selected,
    }
}

fn sidebar_section(section: &SidebarSection) -> SidebarSectionData {
    SidebarSectionData {
        kind: match section.kind {
            SidebarSectionKind::Branches => SlintSidebarSectionKind::Branches,
            SidebarSectionKind::Remotes => SlintSidebarSectionKind::Remotes,
            SidebarSectionKind::PullRequests => SlintSidebarSectionKind::PullRequests,
            SidebarSectionKind::Tags => SlintSidebarSectionKind::Tags,
            SidebarSectionKind::Stashes => SlintSidebarSectionKind::Stashes,
            SidebarSectionKind::Submodules => SlintSidebarSectionKind::Submodules,
            SidebarSectionKind::Worktrees => SlintSidebarSectionKind::Worktrees,
            SidebarSectionKind::Bookmarks => SlintSidebarSectionKind::Bookmarks,
        },
        expanded: section.expanded,
        items: model(&section.items, sidebar_item),
        shown: slint_int(section.items.iter().filter(|item| !item.hidden).count()),
        count: slint_int(section.object_count()),
        no_remotes: section.no_remotes,
    }
}

/// The view-model section kind of a Slint section kind (from a UI event).
pub(crate) fn section_kind_from_slint(kind: SlintSidebarSectionKind) -> SidebarSectionKind {
    match kind {
        SlintSidebarSectionKind::Branches => SidebarSectionKind::Branches,
        SlintSidebarSectionKind::Remotes => SidebarSectionKind::Remotes,
        SlintSidebarSectionKind::PullRequests => SidebarSectionKind::PullRequests,
        SlintSidebarSectionKind::Tags => SidebarSectionKind::Tags,
        SlintSidebarSectionKind::Stashes => SidebarSectionKind::Stashes,
        SlintSidebarSectionKind::Submodules => SidebarSectionKind::Submodules,
        SlintSidebarSectionKind::Worktrees => SidebarSectionKind::Worktrees,
        SlintSidebarSectionKind::Bookmarks => SidebarSectionKind::Bookmarks,
    }
}

fn sidebar_item(item: &SidebarItem) -> SidebarItemData {
    let (age_unit, age_amount) = age_data(item.age);
    let (tint, lane) = match item.tint {
        SidebarTint::Lane(lane) => (SlintSidebarTint::Lane, slint_int(lane)),
        SidebarTint::Muted => (SlintSidebarTint::Muted, 0),
        SidebarTint::Green => (SlintSidebarTint::Green, 0),
        SidebarTint::Amber => (SlintSidebarTint::Amber, 0),
    };
    SidebarItemData {
        kind: match item.kind {
            SidebarItemKind::Head => SlintSidebarItemKind::Head,
            SidebarItemKind::Branch => SlintSidebarItemKind::Branch,
            SidebarItemKind::Remote => SlintSidebarItemKind::Remote,
            SidebarItemKind::PullRequest => SlintSidebarItemKind::PullRequest,
            SidebarItemKind::Tag => SlintSidebarItemKind::Tag,
            SidebarItemKind::Stash => SlintSidebarItemKind::Stash,
            SidebarItemKind::Submodule => SlintSidebarItemKind::Submodule,
            SidebarItemKind::Worktree => SlintSidebarItemKind::Worktree,
            SidebarItemKind::Bookmark => SlintSidebarItemKind::Bookmark,
            SidebarItemKind::Folder => SlintSidebarItemKind::Folder,
        },
        tint,
        lane,
        label: item.label.as_str().into(),
        meta: item.meta.as_str().into(),
        selected: item.selected,
        depth: slint_int(item.depth),
        expandable: item.expanded.is_some(),
        expanded: item.expanded.unwrap_or(false),
        hidden: item.hidden,
        age_unit,
        age_amount,
        ahead: slint_int(item.upstream.ahead),
        behind: slint_int(item.upstream.behind),
        changed_files: item
            .working_changes
            .map_or(0, |changes| slint_int(changes.files)),
        added_lines: item
            .working_changes
            .map_or(0, |changes| slint_int(changes.added)),
        deleted_lines: item
            .working_changes
            .map_or(0, |changes| slint_int(changes.deleted)),
    }
}

/// A sidebar age as its Slint unit and amount.
fn age_data(age: SyncAge) -> (SlintSyncAgeUnit, i32) {
    match age {
        SyncAge::Never => (SlintSyncAgeUnit::None, 0),
        SyncAge::Minutes(amount) => (SlintSyncAgeUnit::Minutes, slint_int(amount)),
        SyncAge::Hours(amount) => (SlintSyncAgeUnit::Hours, slint_int(amount)),
        SyncAge::Days(amount) => (SlintSyncAgeUnit::Days, slint_int(amount)),
    }
}

/// Shows `photo` for the author with `email` in the shown history rows
/// and commit details, updating them in place so the photo fades in.
/// `row_emails` are the authors of the shown rows, in order. Must be called
/// on the Slint event loop thread.
pub(crate) fn apply_author_photo(
    window: &MainWindow,
    email: &str,
    photo: &Image,
    row_emails: &[String],
    detail_email: &str,
) {
    let rows = window.get_commits();
    for (index, row_email) in row_emails.iter().enumerate() {
        if row_email != email {
            continue;
        }
        if let Some(mut row) = rows.row_data(index) {
            row.photo = photo.clone();
            row.has_photo = true;
            rows.set_row_data(index, row);
        }
    }
    if !email.is_empty() && detail_email == email {
        let mut detail = window.get_commit_detail();
        detail.photo = photo.clone();
        detail.has_photo = true;
        window.set_commit_detail(detail);
    }
}

/// The Slint counterpart of `filter`.
fn history_filter_kind(filter: HistoryFilter) -> HistoryFilterKind {
    match filter {
        HistoryFilter::All => HistoryFilterKind::All,
        HistoryFilter::Unpushed => HistoryFilterKind::Unpushed,
        HistoryFilter::CurrentBranch => HistoryFilterKind::CurrentBranch,
    }
}

/// The history filter chosen with Slint's `kind`.
pub(crate) fn history_filter(kind: HistoryFilterKind) -> HistoryFilter {
    match kind {
        HistoryFilterKind::All => HistoryFilter::All,
        HistoryFilterKind::Unpushed => HistoryFilter::Unpushed,
        HistoryFilterKind::CurrentBranch => HistoryFilter::CurrentBranch,
    }
}

pub(crate) fn commit_rows(
    view_model: &HistoryViewModel,
    photos: PhotoLookup<'_>,
) -> ModelRc<CommitRowData> {
    model(&view_model.rows, |row| commit_row(row, photos))
}

fn commit_row(row: &CommitRow, photos: PhotoLookup<'_>) -> CommitRowData {
    let photo = photos(&row.author_email);
    let (working_tree, changed_files) = match row.kind {
        CommitRowKind::Commit => (false, 0),
        CommitRowKind::WorkingTree { changed_files } => (true, slint_int(changed_files)),
    };
    CommitRowData {
        working_tree,
        changed_files,
        sha: row.sha.as_str().into(),
        message: row.message.as_str().into(),
        message_parts: model(&row.message_parts, |part| MessagePartData {
            text: part.text.as_str().into(),
            url: part.url.as_deref().unwrap_or_default().into(),
        }),
        refs: model(&row.refs, ref_badge),
        has_branch_label: row.branch_label.is_some(),
        branch_label: row
            .branch_label
            .as_ref()
            .map(|label| ref_badge(&label.badge))
            .unwrap_or_default(),
        branch_label_extra: row
            .branch_label
            .as_ref()
            .map_or(0, |label| slint_int(label.extra)),
        branch_label_names: row
            .branch_label
            .as_ref()
            .map(|label| label.names.as_str().into())
            .unwrap_or_default(),
        author: row.author.as_str().into(),
        initials: row.initials.as_str().into(),
        avatar: slint_int(row.avatar),
        has_photo: photo.is_some(),
        photo: photo.unwrap_or_default(),
        date: row.date.as_str().into(),
        selected: row.selected,
        marked: row.marked,
        unpushed: row.unpushed,
        has_upstream_status: row.upstream_status.is_some(),
        upstream_ahead: slint_int(row.upstream_status.map_or(0, |counts| counts.ahead)),
        upstream_behind: slint_int(row.upstream_status.map_or(0, |counts| counts.behind)),
        strokes: model(&row.graph.strokes, |stroke| GraphStrokeData {
            commands: stroke.commands.as_str().into(),
            lane: slint_int(stroke.lane),
        }),
        node_x: row.graph.node_x,
        node_lane: slint_int(row.graph.node_lane),
        node_style: match row.graph.node_style {
            GraphNodeStyle::Filled => SlintGraphNodeStyle::Filled,
            GraphNodeStyle::Hollow => SlintGraphNodeStyle::Hollow,
        },
    }
}

fn ref_badge(badge: &RefBadge) -> RefBadgeData {
    RefBadgeData {
        name: badge.name.as_str().into(),
        kind: match badge.kind {
            RefKind::Head => SlintRefKind::Head,
            RefKind::Branch => SlintRefKind::Branch,
            RefKind::Remote => SlintRefKind::Remote,
            RefKind::Tag => SlintRefKind::Tag,
        },
        lane: slint_int(badge.lane),
    }
}

pub(crate) fn commit_detail_data(
    view_model: &CommitDetailViewModel,
    photos: PhotoLookup<'_>,
) -> CommitDetailData {
    let photo = photos(&view_model.author_email);
    CommitDetailData {
        working_tree: view_model.working_tree,
        title: view_model.title.as_str().into(),
        title_text: styled(&view_model.title_markdown, &view_model.title),
        body: view_model.body.as_str().into(),
        body_lines: model(&view_model.body_lines, |line| styled(line, line)),
        author: view_model.author.as_str().into(),
        initials: view_model.initials.as_str().into(),
        avatar: slint_int(view_model.avatar),
        has_photo: photo.is_some(),
        photo: photo.unwrap_or_default(),
        date: view_model.date.as_str().into(),
        sha: view_model.sha.as_str().into(),
        merge: view_model.is_merge,
        stash: view_model.stash,
        comparison: view_model.comparison,
        files: model(&view_model.files, file_change),
        additions: slint_int(view_model.additions),
        deletions: slint_int(view_model.deletions),
        diff_path: view_model.diff_path.as_str().into(),
        diff: model(&view_model.diff, |line| diff_line(line, -1)),
        split_diff: model(&view_model.split_diff, |row| split_diff_row(row, 0)),
        diff_columns: slint_int(diff_columns(&view_model.diff)),
        guide_column: view_model.editor.guide_column.map_or(0, i32::from),
        line_ending_mismatch: view_model.editor.line_ending_mismatch,
        missing_final_newline: view_model.editor.missing_final_newline,
        charset_mismatch: view_model.editor.charset_mismatch,
    }
}

pub(super) fn file_change(file: &FileChange) -> FileChangeData {
    FileChangeData {
        status: match file.status {
            FileStatus::Modified => SlintFileStatus::Modified,
            FileStatus::Added => SlintFileStatus::Added,
            FileStatus::Deleted => SlintFileStatus::Deleted,
        },
        dir: file.dir.as_str().into(),
        name: file.name.as_str().into(),
        additions: slint_int(file.additions),
        deletions: slint_int(file.deletions),
        selected: file.selected,
    }
}

fn slint_line_kind(kind: DiffLineKind) -> SlintDiffLineKind {
    match kind {
        DiffLineKind::Hunk => SlintDiffLineKind::Hunk,
        DiffLineKind::Context => SlintDiffLineKind::Context,
        DiffLineKind::Added => SlintDiffLineKind::Added,
        DiffLineKind::Deleted => SlintDiffLineKind::Deleted,
    }
}

/// A side-by-side diff row for Slint. Hunk headers counted below
/// `hunk_count` get their hunk's index for its buttons (later ones, cut
/// off by the line limit, and all with `hunk_count` 0 get none).
pub(super) fn split_diff_row(row: &SplitDiffRow, hunk_count: usize) -> SplitDiffRowData {
    match row {
        SplitDiffRow::Hunk { text, ordinal } => SplitDiffRowData {
            hunk: true,
            hunk_text: shown_text(text).as_ref().into(),
            hunk_index: if *ordinal < hunk_count {
                slint_int(*ordinal)
            } else {
                -1
            },
            ..SplitDiffRowData::default()
        },
        SplitDiffRow::Lines { old, new } => {
            let mut data = SplitDiffRowData {
                hunk_index: -1,
                ..SplitDiffRowData::default()
            };
            if let Some(old) = old {
                data.has_old = true;
                data.old_kind = slint_line_kind(old.kind);
                data.old_line = optional_number(old.line);
                data.old_text = shown_text(&old.text).as_ref().into();
            }
            if let Some(new) = new {
                data.has_new = true;
                data.new_kind = slint_line_kind(new.kind);
                data.new_line = optional_number(new.line);
                data.new_text = shown_text(&new.text).as_ref().into();
                data.new_trailing_whitespace = new.trailing_whitespace;
            }
            data
        }
    }
}

/// A diff line for Slint; `hunk_index` names the hunk of a header row
/// that has hunk buttons (-1: none).
pub(super) fn diff_line(line: &DiffLine, hunk_index: i32) -> DiffLineData {
    DiffLineData {
        kind: slint_line_kind(line.kind),
        old_line: optional_number(line.old_line),
        new_line: optional_number(line.new_line),
        text: shown_text(&line.text).as_ref().into(),
        trailing_whitespace: line.trailing_whitespace,
        hunk_index,
    }
}

#[cfg(test)]
mod tests {
    use slint::Model;

    use super::*;
    use crate::view_models::{BranchLabel, GraphCell, GraphStroke};

    fn items<T: Clone + 'static>(model: &ModelRc<T>) -> Vec<T> {
        model.iter().collect()
    }

    #[test]
    fn very_long_lines_are_cut_in_both_layouts() {
        let long = "x".repeat(crate::presenters::MAX_SHOWN_CHARS * 2);
        let line = DiffLine {
            kind: DiffLineKind::Added,
            old_line: None,
            new_line: Some(1),
            text: long,
            trailing_whitespace: false,
        };
        let limit = crate::presenters::MAX_SHOWN_CHARS + 1;
        assert_eq!(diff_line(&line, -1).text.chars().count(), limit);
        let rows = crate::presenters::side_by_side(&[line]);
        let row = split_diff_row(&rows[0], 0);
        assert_eq!(row.new_text.chars().count(), limit);
    }

    #[test]
    fn sidebar_maps_kinds_counts_and_tints() {
        let view_model = SidebarViewModel {
            has_repository: true,
            files: true,
            loading: false,
            open_worktree: None,
            recent: vec![RecentRepositoryItem {
                name: "repo".to_owned(),
                path: "/code/repo".to_owned(),
                branch: "main".to_owned(),
                current: true,
                pinned: true,
                agent: crate::view_models::AgentTabStateView::Working,
            }],
            error: None,
            repo_name: "repo".to_owned(),
            repo_path: "~/repo".to_owned(),
            repo_initials: "R".to_owned(),
            workspace: vec![
                WorkspaceItem {
                    kind: WorkspaceKind::Changes,
                    count: Some(4),
                    selected: false,
                },
                WorkspaceItem {
                    kind: WorkspaceKind::History,
                    count: None,
                    selected: true,
                },
            ],
            sections: vec![SidebarSection {
                kind: SidebarSectionKind::PullRequests,
                expanded: true,
                items: vec![
                    SidebarItem {
                        kind: SidebarItemKind::PullRequest,
                        tint: SidebarTint::Lane(3),
                        label: "PR".to_owned(),
                        meta: "#1".to_owned(),
                        selected: false,
                        depth: 0,
                        expanded: None,
                        hidden: false,
                        age: SyncAge::Never,
                        upstream: cherry_git_domain::AheadBehind::default(),
                        working_changes: None,
                    },
                    SidebarItem {
                        kind: SidebarItemKind::Tag,
                        tint: SidebarTint::Amber,
                        label: "v1".to_owned(),
                        meta: String::new(),
                        selected: true,
                        depth: 0,
                        expanded: None,
                        hidden: false,
                        age: SyncAge::Never,
                        upstream: cherry_git_domain::AheadBehind::default(),
                        working_changes: None,
                    },
                ],
                no_remotes: false,
            }],
            sync: SyncAge::Minutes(7),
            folder_targets: vec!["A".to_owned()],
            current_branch: "main".to_owned(),
        };
        let data = sidebar_data(&view_model);
        assert_eq!(data.current_branch, "main");
        assert!(data.has_repository);
        assert!(data.show_files);
        assert!(!data.loading);
        assert_eq!(data.repo_name, "repo");
        assert_eq!(data.repo_path, "~/repo");
        assert_eq!(data.repo_initials, "R");
        assert_eq!(data.sync_unit, SlintSyncAgeUnit::Minutes);
        assert_eq!(data.sync_amount, 7);
        assert_eq!(data.error, SlintRepositoryError::None);
        let recent = items(&data.recent);
        assert_eq!(recent[0].name, "repo");
        assert_eq!(recent[0].path, "/code/repo");
        assert_eq!(recent[0].branch, "main");
        assert!(recent[0].current);
        assert!(recent[0].pinned);
        assert_eq!(recent[0].agent, crate::ui::AgentTabState::Working);

        let workspace = items(&data.workspace);
        assert_eq!(workspace[0].kind, SlintWorkspaceKind::Changes);
        assert_eq!(workspace[0].count, "4");
        assert_eq!(workspace[1].kind, SlintWorkspaceKind::History);
        assert_eq!(workspace[1].count, "");
        assert!(workspace[1].selected);

        let sections = items(&data.sections);
        assert_eq!(sections[0].kind, SlintSidebarSectionKind::PullRequests);
        assert!(sections[0].expanded);
        let section_items = items(&sections[0].items);
        assert_eq!(section_items[0].kind, SlintSidebarItemKind::PullRequest);
        assert_eq!(section_items[0].tint, SlintSidebarTint::Lane);
        assert_eq!(section_items[0].lane, 3);
        assert_eq!(section_items[0].meta, "#1");
        assert_eq!(section_items[1].tint, SlintSidebarTint::Amber);
        assert!(section_items[1].selected);
    }

    #[test]
    fn sidebar_sync_ages_and_errors_map() {
        use crate::view_models::RepositoryErrorView;
        let ages = [
            (SyncAge::Never, SlintSyncAgeUnit::None, 0),
            (SyncAge::Hours(2), SlintSyncAgeUnit::Hours, 2),
            (SyncAge::Days(9), SlintSyncAgeUnit::Days, 9),
        ];
        for (sync, unit, amount) in ages {
            let data = sidebar_data(&SidebarViewModel {
                sync,
                ..SidebarViewModel::default()
            });
            assert_eq!((data.sync_unit, data.sync_amount), (unit, amount));
        }
        let errors = [
            (
                RepositoryErrorKind::GitNotFound,
                SlintRepositoryError::GitNotFound,
            ),
            (
                RepositoryErrorKind::MissingDirectory,
                SlintRepositoryError::MissingDirectory,
            ),
            (
                RepositoryErrorKind::NotARepository,
                SlintRepositoryError::NotARepository,
            ),
            (RepositoryErrorKind::Failed, SlintRepositoryError::Failed),
        ];
        for (kind, expected) in errors {
            let data = sidebar_data(&SidebarViewModel {
                error: Some(RepositoryErrorView {
                    kind,
                    path: "/p".to_owned(),
                }),
                ..SidebarViewModel::default()
            });
            assert_eq!(data.error, expected);
            assert_eq!(data.error_path, "/p");
        }
    }
    #[test]
    fn sidebar_item_age_maps_to_unit_and_amount() {
        let item = |age| SidebarItem {
            kind: SidebarItemKind::Stash,
            tint: SidebarTint::Muted,
            label: String::new(),
            meta: String::new(),
            selected: false,
            depth: 0,
            expanded: None,
            hidden: false,
            age,
            upstream: cherry_git_domain::AheadBehind::default(),
            working_changes: None,
        };
        let data = sidebar_item(&item(SyncAge::Days(3)));
        assert_eq!(
            (data.age_unit, data.age_amount),
            (SlintSyncAgeUnit::Days, 3)
        );
        let data = sidebar_item(&item(SyncAge::Never));
        assert_eq!(
            (data.age_unit, data.age_amount),
            (SlintSyncAgeUnit::None, 0)
        );
    }

    #[test]
    fn every_sidebar_kind_maps() {
        use SidebarItemKind as K;
        use SidebarSectionKind as S;
        let item = |kind| SidebarItem {
            kind,
            tint: SidebarTint::Muted,
            label: String::new(),
            meta: String::new(),
            selected: false,
            depth: 0,
            expanded: None,
            hidden: false,
            age: SyncAge::Never,
            upstream: cherry_git_domain::AheadBehind::default(),
            working_changes: None,
        };
        let kinds = [
            (K::Head, SlintSidebarItemKind::Head),
            (K::Branch, SlintSidebarItemKind::Branch),
            (K::Remote, SlintSidebarItemKind::Remote),
            (K::PullRequest, SlintSidebarItemKind::PullRequest),
            (K::Tag, SlintSidebarItemKind::Tag),
            (K::Stash, SlintSidebarItemKind::Stash),
            (K::Submodule, SlintSidebarItemKind::Submodule),
            (K::Worktree, SlintSidebarItemKind::Worktree),
            (K::Folder, SlintSidebarItemKind::Folder),
            (K::Bookmark, SlintSidebarItemKind::Bookmark),
        ];
        for (kind, expected) in kinds {
            assert_eq!(sidebar_item(&item(kind)).kind, expected);
        }
        assert_eq!(
            sidebar_item(&SidebarItem {
                tint: SidebarTint::Green,
                ..item(K::Head)
            })
            .tint,
            SlintSidebarTint::Green
        );
        assert_eq!(sidebar_item(&item(K::Head)).tint, SlintSidebarTint::Muted);

        let sections = [
            (S::Branches, SlintSidebarSectionKind::Branches),
            (S::Remotes, SlintSidebarSectionKind::Remotes),
            (S::PullRequests, SlintSidebarSectionKind::PullRequests),
            (S::Tags, SlintSidebarSectionKind::Tags),
            (S::Stashes, SlintSidebarSectionKind::Stashes),
            (S::Submodules, SlintSidebarSectionKind::Submodules),
            (S::Worktrees, SlintSidebarSectionKind::Worktrees),
            (S::Bookmarks, SlintSidebarSectionKind::Bookmarks),
        ];
        for (kind, expected) in sections {
            let section = SidebarSection {
                kind,
                expanded: false,
                items: Vec::new(),
                no_remotes: false,
            };
            assert_eq!(sidebar_section(&section).kind, expected);
        }
    }

    fn commit_row_view_model(kind: CommitRowKind, style: GraphNodeStyle) -> CommitRow {
        CommitRow {
            kind,
            sha: "abc1234".to_owned(),
            message: "Fix it".to_owned(),
            message_parts: vec![
                crate::view_models::MessagePart {
                    text: "Fix ".to_owned(),
                    url: None,
                },
                crate::view_models::MessagePart {
                    text: "AB-1".to_owned(),
                    url: Some("https://j.example.com/AB-1".to_owned()),
                },
            ],
            refs: vec![
                RefBadge {
                    name: "main".to_owned(),
                    kind: RefKind::Head,
                    lane: 1,
                },
                RefBadge {
                    name: "origin/main".to_owned(),
                    kind: RefKind::Remote,
                    lane: 1,
                },
                RefBadge {
                    name: "dev".to_owned(),
                    kind: RefKind::Branch,
                    lane: 1,
                },
                RefBadge {
                    name: "v1".to_owned(),
                    kind: RefKind::Tag,
                    lane: 1,
                },
            ],
            branch_label: (kind == CommitRowKind::Commit).then(|| BranchLabel {
                badge: RefBadge {
                    name: "main".to_owned(),
                    kind: RefKind::Head,
                    lane: 3,
                },
                extra: 2,
                names: "main, origin/main, v1".to_owned(),
            }),
            author: "Ann Lee".to_owned(),
            author_email: "ann@x.io".to_owned(),
            initials: "AL".to_owned(),
            avatar: 2,
            date: "Today".to_owned(),
            graph: GraphCell {
                strokes: vec![GraphStroke {
                    commands: "M12 0 L12 16".to_owned(),
                    lane: 1,
                }],
                node_x: 26.0,
                node_lane: 1,
                node_style: style,
                top_edges: Vec::new(),
                bottom_edges: Vec::new(),
            },
            selected: true,
            marked: true,
            unpushed: true,
            upstream_status: None,
        }
    }

    #[test]
    fn commit_rows_map_graph_refs_and_kind() {
        let history = HistoryViewModel {
            rows: vec![
                commit_row_view_model(
                    CommitRowKind::WorkingTree { changed_files: 3 },
                    GraphNodeStyle::Hollow,
                ),
                commit_row_view_model(CommitRowKind::Commit, GraphNodeStyle::Filled),
            ],
            ..HistoryViewModel::default()
        };
        let rows = items(&commit_rows(&history, &|_| None));
        assert!(rows[0].working_tree);
        assert_eq!(rows[0].changed_files, 3);
        assert_eq!(rows[0].node_style, SlintGraphNodeStyle::Hollow);
        assert!(!rows[1].working_tree);
        assert_eq!(rows[1].changed_files, 0);
        assert_eq!(rows[1].node_style, SlintGraphNodeStyle::Filled);

        let row = &rows[1];
        assert_eq!(row.sha, "abc1234");
        assert_eq!(row.message, "Fix it");
        assert_eq!(row.message_parts.row_count(), 2);
        let link = row.message_parts.row_data(1).expect("link");
        assert_eq!(link.text, "AB-1");
        assert_eq!(link.url, "https://j.example.com/AB-1");
        assert_eq!(row.message_parts.row_data(0).expect("plain").url, "");
        assert_eq!(row.author, "Ann Lee");
        assert_eq!(row.initials, "AL");
        assert_eq!(row.avatar, 2);
        assert!(!row.has_photo);
        assert_eq!(row.date, "Today");
        assert!(row.selected);
        assert!(row.unpushed);
        assert!((row.node_x - 26.0).abs() < f32::EPSILON);
        assert_eq!(row.node_lane, 1);
        let strokes = items(&row.strokes);
        assert_eq!(strokes[0].commands, "M12 0 L12 16");
        assert_eq!(strokes[0].lane, 1);
        assert!(!rows[0].has_branch_label);
        assert_eq!(rows[0].branch_label_extra, 0);
        assert!(row.has_branch_label);
        assert_eq!(row.branch_label.name, "main");
        assert_eq!(row.branch_label.kind, SlintRefKind::Head);
        assert_eq!(row.branch_label.lane, 3);
        assert_eq!(row.branch_label_extra, 2);
        assert_eq!(row.branch_label_names, "main, origin/main, v1");
        let refs: Vec<_> = items(&row.refs).iter().map(|badge| badge.kind).collect();
        assert_eq!(
            refs,
            [
                SlintRefKind::Head,
                SlintRefKind::Remote,
                SlintRefKind::Branch,
                SlintRefKind::Tag
            ]
        );
    }

    #[test]
    fn rows_and_details_show_their_author_photo() {
        let photo = crate::avatar_loader::photo_image(
            &cherry_git_domain::AvatarPhoto::new(1, 1, vec![9; 4]).unwrap(),
        );
        let lookup = |email: &str| (email == "ann@x.io").then(|| photo.clone());
        let mut other = commit_row_view_model(CommitRowKind::Commit, GraphNodeStyle::Filled);
        other.author_email = "bo@x.io".to_owned();
        let history = HistoryViewModel {
            rows: vec![
                commit_row_view_model(CommitRowKind::Commit, GraphNodeStyle::Filled),
                other,
            ],
            ..HistoryViewModel::default()
        };
        let rows = items(&commit_rows(&history, &lookup));
        assert!(rows[0].has_photo);
        assert_eq!(rows[0].photo.size().width, 1);
        assert!(!rows[1].has_photo);

        let detail = CommitDetailViewModel {
            author_email: "ann@x.io".to_owned(),
            ..CommitDetailViewModel::default()
        };
        assert!(commit_detail_data(&detail, &lookup).has_photo);
    }

    #[test]
    fn commit_detail_maps_files_and_diff() {
        let detail = CommitDetailViewModel {
            working_tree: false,
            title: "Title".to_owned(),
            title_markdown: "**Title**".to_owned(),
            body: "Body AB-1".to_owned(),
            body_lines: vec![
                "Body [AB\\-1](<https://j.example.com/AB-1>)".to_owned(),
                String::new(),
            ],
            author: "Ann Lee".to_owned(),
            author_email: "ann@x.io".to_owned(),
            initials: "AL".to_owned(),
            avatar: 1,
            date: "Today".to_owned(),
            sha: "abc1234".to_owned(),
            is_merge: true,
            stash: true,
            comparison: true,
            files: vec![
                FileChange {
                    status: FileStatus::Added,
                    dir: "src/".to_owned(),
                    name: "a.rs".to_owned(),
                    additions: 5,
                    deletions: 0,
                    selected: true,
                },
                FileChange {
                    status: FileStatus::Modified,
                    dir: String::new(),
                    name: "b.rs".to_owned(),
                    additions: 1,
                    deletions: 1,
                    selected: false,
                },
                FileChange {
                    status: FileStatus::Deleted,
                    dir: String::new(),
                    name: "c.rs".to_owned(),
                    additions: 0,
                    deletions: 9,
                    selected: false,
                },
            ],
            additions: 6,
            deletions: 10,
            diff_path: "src/a.rs".to_owned(),
            diff: vec![
                DiffLine {
                    kind: DiffLineKind::Hunk,
                    old_line: None,
                    new_line: None,
                    text: "@@".to_owned(),
                    trailing_whitespace: false,
                },
                DiffLine {
                    kind: DiffLineKind::Context,
                    old_line: Some(1),
                    new_line: Some(1),
                    text: "a".to_owned(),
                    trailing_whitespace: false,
                },
                DiffLine {
                    kind: DiffLineKind::Added,
                    old_line: None,
                    new_line: Some(2),
                    text: "b".to_owned(),
                    trailing_whitespace: true,
                },
                DiffLine {
                    kind: DiffLineKind::Deleted,
                    old_line: Some(2),
                    new_line: None,
                    text: "c".to_owned(),
                    trailing_whitespace: false,
                },
            ],
            editor: crate::view_models::DiffEditorNotes {
                guide_column: Some(80),
                line_ending_mismatch: true,
                missing_final_newline: false,
                charset_mismatch: true,
            },
            split_diff: Vec::new(),
        };
        let data = commit_detail_data(&detail, &|_| None);
        assert_eq!(data.split_diff.row_count(), 0, "unified");
        assert_eq!(data.guide_column, 80);
        assert!(data.line_ending_mismatch);
        assert!(!data.missing_final_newline);
        assert!(data.charset_mismatch);
        assert!(data.diff.row_data(2).expect("line").trailing_whitespace);
        assert!(!data.has_photo);
        assert_eq!(data.title, "Title");
        assert_eq!(data.body, "Body AB-1");
        assert_eq!(data.body_lines.row_count(), 2);
        assert_eq!(data.author, "Ann Lee");
        assert_eq!(data.initials, "AL");
        assert_eq!(data.avatar, 1);
        assert_eq!(data.date, "Today");
        assert_eq!(data.sha, "abc1234");
        assert!(data.merge);
        assert!(data.stash);
        assert!(data.comparison);
        assert_eq!(data.additions, 6);
        assert_eq!(data.deletions, 10);
        assert_eq!(data.diff_path, "src/a.rs");

        let files = items(&data.files);
        let statuses: Vec<_> = files.iter().map(|file| file.status).collect();
        assert_eq!(
            statuses,
            [
                SlintFileStatus::Added,
                SlintFileStatus::Modified,
                SlintFileStatus::Deleted
            ]
        );
        assert_eq!(files[0].dir, "src/");
        assert_eq!(files[0].name, "a.rs");
        assert_eq!(files[0].additions, 5);
        assert!(files[0].selected);

        let diff = items(&data.diff);
        let kinds: Vec<_> = diff.iter().map(|line| line.kind).collect();
        assert_eq!(
            kinds,
            [
                SlintDiffLineKind::Hunk,
                SlintDiffLineKind::Context,
                SlintDiffLineKind::Added,
                SlintDiffLineKind::Deleted
            ]
        );
        assert_eq!(diff[0].old_line, "");
        assert_eq!(diff[1].old_line, "1");
        assert_eq!(diff[2].new_line, "2");
        assert_eq!(diff[3].text, "c");
    }

    #[test]
    fn oversized_values_saturate() {
        assert_eq!(slint_int(u32::MAX), i32::MAX);
        assert_eq!(slint_int(usize::MAX), i32::MAX);
        assert_eq!(slint_int(5_u32), 5);
    }

    #[test]
    fn slint_section_kinds_map_back_to_view_model_kinds() {
        let kinds = [
            SidebarSectionKind::Branches,
            SidebarSectionKind::Remotes,
            SidebarSectionKind::PullRequests,
            SidebarSectionKind::Tags,
            SidebarSectionKind::Stashes,
            SidebarSectionKind::Submodules,
            SidebarSectionKind::Worktrees,
            SidebarSectionKind::Bookmarks,
        ];
        for kind in kinds {
            let data = sidebar_section(&SidebarSection {
                kind,
                expanded: false,
                items: Vec::new(),
                no_remotes: kind == SidebarSectionKind::Remotes,
            });
            assert_eq!(data.no_remotes, kind == SidebarSectionKind::Remotes);
            assert_eq!(section_kind_from_slint(data.kind), kind);
        }
    }

    #[test]
    fn section_header_counts_objects_but_not_folders() {
        use crate::view_models::{SidebarItem, SidebarItemKind, SidebarTint};
        let row = |kind, hidden| SidebarItem {
            kind,
            tint: SidebarTint::Muted,
            label: String::new(),
            meta: String::new(),
            selected: false,
            depth: 0,
            expanded: None,
            hidden,
            age: SyncAge::Never,
            upstream: cherry_git_domain::AheadBehind::default(),
            working_changes: None,
        };
        let data = sidebar_section(&SidebarSection {
            kind: SidebarSectionKind::Branches,
            expanded: true,
            items: vec![
                row(SidebarItemKind::Folder, false),
                row(SidebarItemKind::Branch, true),
                row(SidebarItemKind::Head, false),
            ],
            no_remotes: false,
        });
        assert_eq!(data.count, 2);
        assert_eq!(data.shown, 2);
    }

    #[test]
    fn split_rows_map_both_sides_and_number_only_complete_hunks() {
        use crate::view_models::SplitDiffCell;
        let cell = |kind, line, text: &str| SplitDiffCell {
            kind,
            line: Some(line),
            text: text.to_owned(),
            trailing_whitespace: true,
        };
        let header = |ordinal| SplitDiffRow::Hunk {
            text: "@@".to_owned(),
            ordinal,
        };
        assert_eq!(split_diff_row(&header(0), 1).hunk_index, 0);
        assert_eq!(split_diff_row(&header(1), 1).hunk_index, -1, "cut off");
        assert!(split_diff_row(&header(0), 0).hunk);

        let replaced = split_diff_row(
            &SplitDiffRow::Lines {
                old: Some(cell(DiffLineKind::Deleted, 3, "old")),
                new: Some(cell(DiffLineKind::Added, 4, "new ")),
            },
            1,
        );
        assert!(!replaced.hunk && replaced.has_old && replaced.has_new);
        assert_eq!(replaced.hunk_index, -1);
        assert_eq!(
            (
                replaced.old_kind,
                replaced.old_line.as_str(),
                replaced.old_text.as_str()
            ),
            (SlintDiffLineKind::Deleted, "3", "old")
        );
        assert_eq!(
            (
                replaced.new_kind,
                replaced.new_line.as_str(),
                replaced.new_text.as_str()
            ),
            (SlintDiffLineKind::Added, "4", "new ")
        );
        assert!(replaced.new_trailing_whitespace);

        let only_added = split_diff_row(
            &SplitDiffRow::Lines {
                old: None,
                new: Some(cell(DiffLineKind::Added, 1, "x")),
            },
            0,
        );
        assert!(!only_added.has_old && only_added.old_text.is_empty());
    }

    #[test]
    fn sync_in_place_keeps_the_model_and_resizes_it_at_the_end() {
        let rows = |values: &[i32]| ModelRc::from(Rc::new(VecModel::from(values.to_vec())));
        let current = rows(&[1, 2]);
        let kept = sync_in_place(current.clone(), rows(&[1, 3, 4]));
        assert_eq!(kept, current);
        assert_eq!(kept.iter().collect::<Vec<_>>(), [1, 3, 4]);

        let kept = sync_in_place(current.clone(), rows(&[5]));
        assert_eq!(kept, current);
        assert_eq!(kept.iter().collect::<Vec<_>>(), [5]);

        let next = rows(&[6]);
        assert_eq!(sync_in_place(ModelRc::default(), next.clone()), next);
    }

    #[test]
    fn update_commits_in_place_keeps_row_and_nested_models() {
        let history = |message: &str| HistoryViewModel {
            rows: vec![CommitRow {
                message: message.into(),
                ..commit_row_view_model(CommitRowKind::Commit, GraphNodeStyle::Filled)
            }],
            ..HistoryViewModel::default()
        };
        let shown = commit_rows(&history("Fix it"), &|_| None);
        let shown_row = shown.row_data(0).expect("row");

        let kept =
            update_commits_in_place(shown.clone(), commit_rows(&history("Fix it"), &|_| None));
        assert_eq!(kept, shown);
        let row = kept.row_data(0).expect("row");
        assert_eq!(row.refs, shown_row.refs);
        assert_eq!(row.message_parts, shown_row.message_parts);
        assert_eq!(row.strokes, shown_row.strokes);

        let kept =
            update_commits_in_place(shown.clone(), commit_rows(&history("Other"), &|_| None));
        assert_eq!(kept, shown);
        let row = kept.row_data(0).expect("row");
        assert_eq!(row.message, "Other");
        assert_eq!(row.refs, shown_row.refs);
    }

    #[test]
    fn update_in_place_keeps_a_model_with_the_same_row_count() {
        let rows = |values: &[i32]| ModelRc::from(Rc::new(VecModel::from(values.to_vec())));
        let current = rows(&[1, 2]);
        let kept = update_in_place(current.clone(), rows(&[3, 4]));
        assert_eq!(kept, current);
        assert_eq!(kept.iter().collect::<Vec<_>>(), [3, 4]);

        let next = rows(&[5]);
        assert_eq!(update_in_place(current, next.clone()), next);

        let next = rows(&[6]);
        assert_eq!(update_in_place(ModelRc::default(), next.clone()), next);
    }
}
