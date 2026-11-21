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

/// Child processes need no adjustment here.
pub(super) fn configure_background_command(_command: &mut std::process::Command) {}

/// A path printed by a command: raw bytes on Unix.
pub(super) fn path_from_output(bytes: Vec<u8>) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Some(std::ffi::OsString::from_vec(bytes).into())
}

/// The login shell (see [`super::terminal_shell`]).
pub(super) fn terminal_shell() -> super::TerminalShell {
    super::default_terminal_shell()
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

    #[test]
    fn output_paths_keep_raw_bytes() {
        use std::os::unix::ffi::OsStrExt;
        let path = path_from_output(b"/tmp/caf\xe9".to_vec()).unwrap();
        assert_eq!(path.as_os_str().as_bytes(), b"/tmp/caf\xe9");
    }
}
