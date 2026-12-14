//! Window frame mode and menu bar placement → Slint properties.

use crate::ui::{MainWindow, WindowControlsStyle};
use crate::view_models::{MenuBarPlacement, WindowFrame};

/// Slint property values derived from a [`WindowFrame`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct WindowFrameProperties {
    pub native_frame: bool,
    pub round_corners: bool,
    /// Logical pixels; 0 when the app handles the whole title bar.
    pub native_title_bar_height: f32,
    /// macOS traffic lights over the native frame; Windows-style caption
    /// buttons when the app draws the whole frame (Windows and Linux).
    pub window_controls: WindowControlsStyle,
}

impl From<WindowFrame> for WindowFrameProperties {
    fn from(frame: WindowFrame) -> Self {
        match frame {
            WindowFrame::NativeOverlay {
                native_title_bar_height,
            } => Self {
                native_frame: true,
                round_corners: false,
                native_title_bar_height,
                window_controls: WindowControlsStyle::TrafficLights,
            },
            WindowFrame::Frameless { round_corners } => Self {
                native_frame: false,
                round_corners,
                native_title_bar_height: 0.0,
                window_controls: WindowControlsStyle::CaptionButtons,
            },
        }
    }
}

/// Applies the frame mode. Call before the window is first shown, so the
/// native window is created with the right decorations.
pub(crate) fn apply_window_frame(window: &MainWindow, frame: WindowFrame) {
    let properties = WindowFrameProperties::from(frame);
    window.set_native_frame(properties.native_frame);
    window.set_round_corners(properties.round_corners);
    window.set_native_title_bar_height(properties.native_title_bar_height);
    window.set_window_controls(properties.window_controls);
}

/// Shows the application menus in the OS menu bar or in the title bar.
pub(crate) fn apply_menu_bar_placement(window: &MainWindow, placement: MenuBarPlacement) {
    window.set_native_menu_bar(placement == MenuBarPlacement::Native);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_bar_placement_sets_native_menu_bar() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        assert!(!window.get_native_menu_bar());
        apply_menu_bar_placement(&window, MenuBarPlacement::Native);
        assert!(window.get_native_menu_bar());
        apply_menu_bar_placement(&window, MenuBarPlacement::InWindow);
        assert!(!window.get_native_menu_bar());
    }

    #[test]
    fn native_menu_bar_removes_title_bar_menus() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let menu_labels = |window: &MainWindow| {
            i_slint_backend_testing::ElementHandle::find_by_element_type_name(window, "MenuLabel")
                .count()
        };
        apply_menu_bar_placement(&window, MenuBarPlacement::InWindow);
        assert_eq!(menu_labels(&window), 6);
        apply_menu_bar_placement(&window, MenuBarPlacement::Native);
        assert_eq!(menu_labels(&window), 0);
    }

    #[test]
    fn menus_default_to_the_title_bar() {
        assert_eq!(MenuBarPlacement::default(), MenuBarPlacement::InWindow);
    }

    #[test]
    fn native_overlay_keeps_native_frame_without_app_corners() {
        assert_eq!(
            WindowFrameProperties::from(WindowFrame::NativeOverlay {
                native_title_bar_height: 28.0
            }),
            WindowFrameProperties {
                native_frame: true,
                round_corners: false,
                native_title_bar_height: 28.0,
                window_controls: WindowControlsStyle::TrafficLights,
            }
        );
    }

    #[test]
    fn apply_sets_window_properties() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        apply_window_frame(
            &window,
            WindowFrame::Frameless {
                round_corners: true,
            },
        );
        assert!(!window.get_native_frame());
        assert!(window.get_round_corners());
        assert_eq!(
            window.get_window_controls(),
            WindowControlsStyle::CaptionButtons
        );
        apply_window_frame(
            &window,
            WindowFrame::NativeOverlay {
                native_title_bar_height: 28.0,
            },
        );
        assert!(window.get_native_frame());
        assert!(!window.get_round_corners());
        assert!((window.get_native_title_bar_height() - 28.0).abs() < f32::EPSILON);
        assert_eq!(
            window.get_window_controls(),
            WindowControlsStyle::TrafficLights
        );
    }

    #[test]
    fn frameless_passes_corner_rounding_through() {
        for round_corners in [true, false] {
            assert_eq!(
                WindowFrameProperties::from(WindowFrame::Frameless { round_corners }),
                WindowFrameProperties {
                    native_frame: false,
                    round_corners,
                    native_title_bar_height: 0.0,
                    window_controls: WindowControlsStyle::CaptionButtons,
                }
            );
        }
    }
}
