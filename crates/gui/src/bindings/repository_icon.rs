//! The repository icon: view state to the `RepoIconBridge` global.

use slint::{ComponentHandle, Image};

use crate::ui::{MainWindow, RepoIconBridge};
use crate::view_models::IconEditorView;

/// Shows the saved icon (or `None`: the initials) and whether a change is
/// in progress.
pub(crate) fn apply_repo_icon(
    window: &MainWindow,
    icon: Option<&Image>,
    initials: &str,
    busy: bool,
) {
    let bridge = window.global::<RepoIconBridge>();
    bridge.set_has_icon(icon.is_some());
    bridge.set_icon(icon.cloned().unwrap_or_default());
    bridge.set_initials(initials.into());
    bridge.set_busy(busy);
}

/// Opens the icon editor on `source`, framed as `view`.
pub(crate) fn apply_icon_editor_source(window: &MainWindow, source: &Image, view: IconEditorView) {
    let bridge = window.global::<RepoIconBridge>();
    bridge.set_source(source.clone());
    apply_icon_editor_view(window, view, false);
    bridge.set_editor_open(true);
}

/// Moves the editor's image to `view`; `animate` glides it there (buttons,
/// slider, keys) instead of following the pointer.
pub(crate) fn apply_icon_editor_view(window: &MainWindow, view: IconEditorView, animate: bool) {
    let bridge = window.global::<RepoIconBridge>();
    bridge.set_animate_view(animate);
    bridge.set_view_x(view.x);
    bridge.set_view_y(view.y);
    bridge.set_view_width(view.width);
    bridge.set_view_height(view.height);
    bridge.set_max_zoom(view.max_zoom);
    bridge.set_zoom(view.zoom);
}

/// Closes the icon editor (the image stays until the next one is picked,
/// so it does not vanish while the dialog fades out).
pub(crate) fn close_icon_editor(window: &MainWindow) {
    window.global::<RepoIconBridge>().set_editor_open(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bridge_shows_the_icon_state_and_framing() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().expect("window");
        let bridge = window.global::<RepoIconBridge>();
        apply_repo_icon(&window, Some(&Image::default()), "CG", true);
        assert!(bridge.get_has_icon());
        assert_eq!(bridge.get_initials(), "CG");
        assert!(bridge.get_busy());
        apply_repo_icon(&window, None, "CG", false);
        assert!(!bridge.get_has_icon());

        let view = IconEditorView {
            x: -0.5,
            y: 0.0,
            width: 2.0,
            height: 1.0,
            zoom: 1.5,
            max_zoom: 8.0,
        };
        apply_icon_editor_source(&window, &Image::default(), view);
        assert!(bridge.get_editor_open());
        assert!(!bridge.get_animate_view());
        assert_eq!(
            (
                bridge.get_view_x(),
                bridge.get_view_width(),
                bridge.get_zoom()
            ),
            (-0.5, 2.0, 1.5)
        );
        apply_icon_editor_view(&window, IconEditorView::default(), true);
        assert!(bridge.get_animate_view());
        assert_eq!(bridge.get_view_x(), 0.0);
        close_icon_editor(&window);
        assert!(!bridge.get_editor_open());
    }
}
