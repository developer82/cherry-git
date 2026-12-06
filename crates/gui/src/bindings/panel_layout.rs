//! Moves the user's panel sizes between [`PanelSizes`] and the Slint
//! `PanelLayout` global.

use cherry_git_domain::{PANEL_SHARE_SCALE, PanelSizes};
use slint::ComponentHandle;

use crate::ui::{MainWindow, PanelLayout};

/// One panel size as the global holds it: whether it was resized, and the
/// size in logical pixels (meaningful only when resized).
fn to_slint(size: Option<u32>) -> (bool, f32) {
    // Panel sizes are at most `MAX_PANEL_SIZE`, exactly representable.
    size.map_or((false, 0.0), |size| (true, size as f32))
}

/// One panel size read back from the global; `None` when not resized or
/// out of range.
fn from_slint(resized: bool, size: f32) -> Option<u32> {
    if !resized || !size.is_finite() || size < 0.5 {
        return None;
    }
    let rounded = size.round();
    if rounded > u32::MAX as f32 {
        return None;
    }
    // Finite, whole, and within `u32`: the cast is exact.
    PanelSizes::size(rounded as u32)
}

/// One share as the global holds it: whether it was resized, and the
/// ratio (0 to 1).
fn share_to_slint(share: Option<u16>) -> (bool, f32) {
    share.map_or((false, 0.0), |share| {
        (true, f32::from(share) / f32::from(PANEL_SHARE_SCALE))
    })
}

/// One share read back from the global; `None` when not resized or out of
/// range.
fn share_from_slint(resized: bool, ratio: f32) -> Option<u16> {
    if !resized || !ratio.is_finite() || !(0.0..=1.0).contains(&ratio) {
        return None;
    }
    // Within 0..=1, so the scaled value fits in `u16`: the cast is exact.
    PanelSizes::share((ratio * f32::from(PANEL_SHARE_SCALE)).round() as u16)
}

/// Shows `sizes` in the window's panels.
pub(crate) fn apply_panel_sizes(window: &MainWindow, sizes: &PanelSizes) {
    let layout = window.global::<PanelLayout>();
    let (resized, width) = to_slint(sizes.sidebar_width);
    layout.set_sidebar_resized(resized);
    layout.set_sidebar_width(width);
    let (resized, width) = to_slint(sizes.inspector_width);
    layout.set_inspector_resized(resized);
    layout.set_inspector_width(width);
    let (resized, height) = to_slint(sizes.bottom_panel_height);
    layout.set_bottom_panel_resized(resized);
    layout.set_bottom_panel_height(height);
    let (resized, width) = to_slint(sizes.changes_list_width);
    layout.set_changes_list_resized(resized);
    layout.set_changes_list_width(width);
    let (resized, ratio) = share_to_slint(sizes.stacked_agent_share);
    layout.set_stacked_agent_resized(resized);
    layout.set_stacked_agent_ratio(ratio);
}

/// The panel sizes the window shows now.
pub(crate) fn panel_sizes(window: &MainWindow) -> PanelSizes {
    let layout = window.global::<PanelLayout>();
    PanelSizes {
        sidebar_width: from_slint(layout.get_sidebar_resized(), layout.get_sidebar_width()),
        inspector_width: from_slint(layout.get_inspector_resized(), layout.get_inspector_width()),
        bottom_panel_height: from_slint(
            layout.get_bottom_panel_resized(),
            layout.get_bottom_panel_height(),
        ),
        changes_list_width: from_slint(
            layout.get_changes_list_resized(),
            layout.get_changes_list_width(),
        ),
        stacked_agent_share: share_from_slint(
            layout.get_stacked_agent_resized(),
            layout.get_stacked_agent_ratio(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::MAX_PANEL_SIZE;

    use super::*;

    #[test]
    fn sizes_round_trip_through_the_global() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        assert_eq!(panel_sizes(&window), PanelSizes::default());
        let sizes = PanelSizes {
            sidebar_width: Some(300),
            inspector_width: None,
            bottom_panel_height: Some(260),
            changes_list_width: Some(410),
            stacked_agent_share: Some(375),
        };
        apply_panel_sizes(&window, &sizes);
        assert!(window.global::<PanelLayout>().get_sidebar_resized());
        assert!(!window.global::<PanelLayout>().get_inspector_resized());
        assert_eq!(panel_sizes(&window), sizes);
        apply_panel_sizes(&window, &PanelSizes::default());
        assert_eq!(panel_sizes(&window), PanelSizes::default());
    }

    #[test]
    fn sizes_are_rounded_and_out_of_range_sizes_are_dropped() {
        assert_eq!(from_slint(true, 299.6), Some(300));
        assert_eq!(from_slint(false, 300.0), None);
        assert_eq!(from_slint(true, 0.2), None);
        assert_eq!(from_slint(true, -10.0), None);
        assert_eq!(from_slint(true, f32::NAN), None);
        assert_eq!(from_slint(true, f32::INFINITY), None);
        assert_eq!(from_slint(true, 1e12), None);
        assert_eq!(from_slint(true, MAX_PANEL_SIZE as f32 + 1.0), None);
    }

    #[test]
    fn shares_are_rounded_to_thousandths_and_out_of_range_shares_are_dropped() {
        assert_eq!(share_to_slint(Some(500)), (true, 0.5));
        assert_eq!(share_to_slint(None), (false, 0.0));
        assert_eq!(share_from_slint(true, 0.4316), Some(432));
        assert_eq!(share_from_slint(false, 0.5), None);
        assert_eq!(share_from_slint(true, 0.0), None);
        assert_eq!(share_from_slint(true, 1.0), None);
        assert_eq!(share_from_slint(true, 1.5), None);
        assert_eq!(share_from_slint(true, -0.1), None);
        assert_eq!(share_from_slint(true, f32::NAN), None);
    }
}
