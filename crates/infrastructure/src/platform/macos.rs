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

/// The application menus go in the macOS menu bar, not the window.
pub(super) const NATIVE_MENU_BAR: bool = true;

/// Updates replace the whole `Cherry Git.app` bundle.
pub(super) const UPDATE_INSTALL_KIND: crate::updates::InstallKind =
    crate::updates::InstallKind::AppBundle;

/// The operating system's name in the system report.
pub(super) const OS_NAME: &str = "macOS";

/// Log files go in `~/Library/Logs/cherry-git`, where Console.app finds
/// them.
pub(super) fn log_dir() -> Option<std::path::PathBuf> {
    dirs::home_dir().map(|home| {
        home.join("Library")
            .join("Logs")
            .join(cherry_git_shared::constants::APP_ID)
    })
}

/// Release archives exist for macOS.
pub(super) fn update_os() -> Option<cherry_git_domain::UpdateOs> {
    Some(cherry_git_domain::UpdateOs::MacOs)
}

/// Unpacks a zipped bundle with `ditto`, which keeps permissions, links,
/// and extended attributes (code signatures).
pub(super) fn extract_archive_command(
    archive: &std::path::Path,
    destination: &std::path::Path,
) -> std::process::Command {
    let mut command = std::process::Command::new("/usr/bin/ditto");
    command.arg("-x").arg("-k").arg(archive).arg(destination);
    command
}

/// Starts a new instance of the bundle (`-n`: even while this one is
/// still quitting).
pub(super) fn relaunch_command(bundle: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new("/usr/bin/open");
    command.arg("-n").arg(bundle);
    command
}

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

/// VS Code's default editor font on macOS, with its fallback. Menlo comes
/// first: unlike Monaco it has the symbols and block elements terminal
/// programs print (`❯`, `✻`, `▐▛▜▌`).
pub(super) fn default_font_candidates() -> Vec<String> {
    vec!["Menlo".to_owned(), "Monaco".to_owned()]
}

/// Child processes need no adjustment here.
pub(super) fn configure_background_command(_command: &mut std::process::Command) {}

/// `open URL` (see [`super::open_url_command`]).
pub(super) fn open_url_command(url: &str) -> std::process::Command {
    let mut command = std::process::Command::new("open");
    command.arg(url);
    command
}

/// `open FOLDER` (see [`super::open_folder_command`]).
pub(super) fn open_folder_command(folder: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new("open");
    command.arg(folder);
    command
}

/// `open -R PATH`: Finder opens the folder with `path` selected (see
/// [`super::reveal_path_command`]).
pub(super) fn reveal_path_command(path: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new("open");
    command.arg("-R").arg(path);
    command
}

/// The Trash through `NSFileManager`: no Finder automation permission
/// prompt (Finder's "Put Back" is not offered for these items).
pub(super) fn trash_context() -> trash::TrashContext {
    use trash::macos::{DeleteMethod, TrashContextExtMacos};
    let mut context = trash::TrashContext::default();
    context.set_delete_method(DeleteMethod::NsFileManager);
    context
}

/// Recreates the symbolic link `from` at `to`, pointing at the same target
/// (see [`super::copy_link`]).
pub(super) fn copy_link(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(std::fs::read_link(from)?, to)
}

/// A path printed by a command: raw bytes on Unix.
pub(super) fn path_from_output(bytes: Vec<u8>) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Some(std::ffi::OsString::from_vec(bytes).into())
}

/// The login shell (see [`super::terminal_shell`]).
pub(super) fn terminal_shell() -> super::TerminalShell {
    super::default_terminal_shell()
}

/// Notifications come from Cherry Git's bundle when it is installed
/// (Launch Services knows it), else from Finder: macOS shows no
/// notifications for programs outside a bundle. Set once per process.
pub(super) fn prepare_notification(_notification: &mut notify_rust::Notification) {
    static APPLICATION: std::sync::Once = std::sync::Once::new();
    APPLICATION.call_once(|| {
        let bundle =
            notify_rust::get_bundle_identifier_or_default(cherry_git_shared::constants::APP_NAME);
        if let Err(error) = notify_rust::set_application(&bundle) {
            tracing::debug!(%error, "notification application not set");
        }
    });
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

    #[test]
    fn output_paths_keep_raw_bytes() {
        use std::os::unix::ffi::OsStrExt;
        let path = path_from_output(b"/tmp/caf\xe9".to_vec()).unwrap();
        assert_eq!(path.as_os_str().as_bytes(), b"/tmp/caf\xe9");
    }
}
