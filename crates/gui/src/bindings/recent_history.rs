//! Shows the Settings dialog's History page.

use std::rc::Rc;

use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};

use super::agent::chat_age_data;
use crate::ui::{MainWindow, RecentHistoryBridge, RecentHistoryRowData};
use crate::view_models::{RecentHistoryRow, RecentHistoryView};

/// Shows `view`, with each repository's icon from `icon` (by shown path).
/// Rows are matched by path and updated in place, so a row that stays keeps
/// its view (and its animations); the row being collapsed is released.
/// Must be called on the Slint event loop thread.
pub(crate) fn apply_recent_history(
    window: &MainWindow,
    view: &RecentHistoryView,
    icon: &dyn Fn(&str) -> Option<Image>,
) {
    let bridge = window.global::<RecentHistoryBridge>();
    let rows: Vec<RecentHistoryRowData> = view
        .rows
        .iter()
        .map(|row| row_data(row, icon(&row.path)))
        .collect();
    let (pinned, recent) = rows.split_at(view.pinned_count.min(rows.len()));
    sync_by_path(
        bridge.get_pinned(),
        |model| bridge.set_pinned(model),
        pinned,
    );
    sync_by_path(
        bridge.get_recent(),
        |model| bridge.set_recent(model),
        recent,
    );
    bridge.set_loading(view.loading);
    bridge.set_busy(view.busy);
    bridge.set_leaving("".into());
}

fn row_data(row: &RecentHistoryRow, icon: Option<Image>) -> RecentHistoryRowData {
    let (age_unit, age_count) = row.last_commit.map(chat_age_data).unwrap_or_default();
    RecentHistoryRowData {
        name: row.name.as_str().into(),
        path: row.path.as_str().into(),
        initials: row.initials.as_str().into(),
        has_icon: icon.is_some(),
        icon: icon.unwrap_or_default(),
        pinned: row.pinned,
        current: row.current,
        checked: row.available.is_some(),
        available: row.available.unwrap_or(true),
        has_age: row.last_commit.is_some(),
        age_unit,
        age_count,
    }
}

/// Updates `current` to list `next`: rows whose repository left are
/// removed, new ones inserted where they belong, and rows at a position
/// that changed are replaced in place. A model that is not a [`VecModel`]
/// is replaced.
fn sync_by_path(
    current: ModelRc<RecentHistoryRowData>,
    replace: impl FnOnce(ModelRc<RecentHistoryRowData>),
    next: &[RecentHistoryRowData],
) {
    let Some(rows) = current
        .as_any()
        .downcast_ref::<VecModel<RecentHistoryRowData>>()
    else {
        replace(ModelRc::from(Rc::new(VecModel::from(next.to_vec()))));
        return;
    };
    let listed = |path: &slint::SharedString| next.iter().any(|row| row.path == *path);
    let mut index = 0;
    while index < rows.row_count() {
        match rows.row_data(index) {
            Some(shown) if !listed(&shown.path) => {
                rows.remove(index);
            }
            _ => index += 1,
        }
    }
    // Repositories already listed: moved ones reuse a row view, new ones
    // get their own (and animate in).
    let before: Vec<slint::SharedString> = rows.iter().map(|row| row.path).collect();
    for (index, row) in next.iter().enumerate() {
        match rows.row_data(index) {
            Some(shown) if shown == *row => {}
            Some(shown) if shown.path == row.path || before.contains(&row.path) => {
                rows.set_row_data(index, row.clone());
            }
            _ => rows.insert(index, row.clone()),
        }
    }
    while rows.row_count() > next.len() {
        rows.remove(rows.row_count() - 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view_models::ChatAge;

    fn window() -> MainWindow {
        i_slint_backend_testing::init_no_event_loop();
        MainWindow::new().unwrap()
    }

    fn row(path: &str, pinned: bool) -> RecentHistoryRow {
        RecentHistoryRow {
            name: path.trim_start_matches('/').to_owned(),
            path: path.to_owned(),
            initials: "R".to_owned(),
            pinned,
            ..RecentHistoryRow::default()
        }
    }

    fn view(pinned: &[&str], recent: &[&str]) -> RecentHistoryView {
        RecentHistoryView {
            rows: pinned
                .iter()
                .map(|path| row(path, true))
                .chain(recent.iter().map(|path| row(path, false)))
                .collect(),
            pinned_count: pinned.len(),
            ..RecentHistoryView::default()
        }
    }

    fn paths(model: &ModelRc<RecentHistoryRowData>) -> Vec<String> {
        model.iter().map(|row| row.path.to_string()).collect()
    }

    #[test]
    fn rows_are_split_into_pinned_and_recent_with_their_details() {
        let window = window();
        let mut shown = view(&["/p"], &["/a", "/b"]);
        shown.rows[1].available = Some(false);
        shown.rows[2].available = Some(true);
        shown.rows[2].last_commit = Some(ChatAge::Days(3));
        shown.rows[2].current = true;
        shown.loading = true;
        let bridge = window.global::<RecentHistoryBridge>();
        bridge.set_leaving("/p".into());
        apply_recent_history(&window, &shown, &|path| (path == "/p").then(Image::default));
        assert_eq!(paths(&bridge.get_pinned()), ["/p"]);
        assert_eq!(paths(&bridge.get_recent()), ["/a", "/b"]);
        let pinned = bridge.get_pinned().row_data(0).unwrap();
        assert!(pinned.has_icon);
        assert!(pinned.pinned);
        assert!(!pinned.checked);
        let missing = bridge.get_recent().row_data(0).unwrap();
        assert!(missing.checked);
        assert!(!missing.available);
        assert!(!missing.has_age);
        assert!(!missing.has_icon);
        let dated = bridge.get_recent().row_data(1).unwrap();
        assert!(dated.has_age);
        assert_eq!(dated.age_count, 3);
        assert!(dated.current);
        assert!(bridge.get_loading());
        assert!(!bridge.get_busy());
        assert_eq!(bridge.get_leaving(), "");
    }

    #[test]
    fn rows_are_updated_in_place_by_path() {
        let window = window();
        let bridge = window.global::<RecentHistoryBridge>();
        let none = |_: &str| None;
        apply_recent_history(&window, &view(&["/p1", "/p2"], &["/a", "/b", "/c"]), &none);
        let pinned = bridge.get_pinned();
        let recent = bridge.get_recent();
        // Reorder, remove, and insert.
        apply_recent_history(
            &window,
            &view(&["/p2", "/p1", "/b"], &["/d", "/a", "/c"]),
            &none,
        );
        assert_eq!(paths(&bridge.get_pinned()), ["/p2", "/p1", "/b"]);
        assert_eq!(paths(&bridge.get_recent()), ["/d", "/a", "/c"]);
        // The models shown before were updated (their row views are kept).
        assert_eq!(paths(&pinned), ["/p2", "/p1", "/b"]);
        assert_eq!(paths(&recent), ["/d", "/a", "/c"]);
        apply_recent_history(&window, &view(&[], &[]), &none);
        assert_eq!(pinned.row_count(), 0);
        assert_eq!(recent.row_count(), 0);
    }
}
