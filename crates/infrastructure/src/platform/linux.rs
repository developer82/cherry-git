//! Linux and other Unix systems: undecorated window. The app clips its own
//! rounded corners on a transparent window (needs a compositing window
//! manager; without one, corners show the window background).

use slint::winit_030::winit::window::WindowAttributes;

use super::WindowFrameSupport;

pub(super) const FRAME_SUPPORT: WindowFrameSupport = WindowFrameSupport::Frameless {
    app_rounds_corners: true,
};

pub(super) fn window_attributes(attributes: WindowAttributes) -> WindowAttributes {
    attributes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_app_rounds_its_own_corners() {
        assert_eq!(
            FRAME_SUPPORT,
            WindowFrameSupport::Frameless {
                app_rounds_corners: true
            }
        );
    }

    #[test]
    fn hook_leaves_attributes_unchanged() {
        let attributes = window_attributes(WindowAttributes::default());
        assert!(attributes.resizable);
        assert!(attributes.decorations);
    }
}
