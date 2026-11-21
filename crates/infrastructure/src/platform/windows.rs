//! Windows: undecorated window with rounded corners requested from DWM
//! (honored on Windows 11; ignored on Windows 10).

use slint::winit_030::winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
use slint::winit_030::winit::window::WindowAttributes;

use super::WindowFrameSupport;

pub(super) const FRAME_SUPPORT: WindowFrameSupport = WindowFrameSupport::Frameless {
    app_rounds_corners: false,
};

pub(super) fn window_attributes(attributes: WindowAttributes) -> WindowAttributes {
    attributes.with_corner_preference(CornerPreference::Round)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_lets_the_os_round_corners() {
        assert_eq!(
            FRAME_SUPPORT,
            WindowFrameSupport::Frameless {
                app_rounds_corners: false
            }
        );
    }

    #[test]
    fn hook_keeps_window_resizable() {
        assert!(window_attributes(WindowAttributes::default()).resizable);
    }
}
