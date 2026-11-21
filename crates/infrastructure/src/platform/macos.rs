//! macOS: native window with a transparent, full-size title bar.
//!
//! Keeping a titled window gives native rounded corners, the shadow, edge
//! resizing, and the animated zoom; the app's title bar is drawn over the
//! transparent native one, whose buttons and title are hidden.

use slint::winit_030::winit::platform::macos::WindowAttributesExtMacOS;
use slint::winit_030::winit::window::WindowAttributes;

use super::WindowFrameSupport;

/// Height of the standard AppKit title bar (macOS 11 and later).
const NATIVE_TITLE_BAR_HEIGHT: f32 = 28.0;

pub(super) const FRAME_SUPPORT: WindowFrameSupport = WindowFrameSupport::NativeOverlay {
    title_bar_height: NATIVE_TITLE_BAR_HEIGHT,
};

pub(super) fn window_attributes(attributes: WindowAttributes) -> WindowAttributes {
    attributes
        .with_titlebar_transparent(true)
        .with_fullsize_content_view(true)
        .with_title_hidden(true)
        .with_titlebar_buttons_hidden(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_uses_native_overlay_frame() {
        assert_eq!(
            FRAME_SUPPORT,
            WindowFrameSupport::NativeOverlay {
                title_bar_height: 28.0
            }
        );
    }

    #[test]
    fn hook_keeps_window_decorated_and_resizable() {
        let attributes = window_attributes(WindowAttributes::default());
        assert!(attributes.decorations);
        assert!(attributes.resizable);
    }
}
