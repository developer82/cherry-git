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

/// Hides the console window a child process would otherwise open (the
/// release build has no console of its own).
pub(super) fn configure_background_command(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    /// `CREATE_NO_WINDOW` process creation flag.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// A path printed by a command: git for Windows prints UTF-8.
pub(super) fn path_from_output(bytes: Vec<u8>) -> Option<std::path::PathBuf> {
    String::from_utf8(bytes).ok().map(Into::into)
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

    #[test]
    fn output_paths_must_be_utf8() {
        assert_eq!(
            path_from_output(b"C:/repo".to_vec()),
            Some(std::path::PathBuf::from("C:/repo"))
        );
        assert_eq!(path_from_output(vec![0xff]), None);
    }
}
