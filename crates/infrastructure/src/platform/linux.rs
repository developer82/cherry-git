//! Linux and other Unix systems: undecorated window. The app clips its own
//! rounded corners on a transparent window (needs a compositing window
//! manager; without one, corners show the window background).

use slint::winit_030::winit::window::WindowAttributes;

use super::WindowFrameSupport;

/// The title bar shows the menus (no global menu bar is assumed).
pub(super) const NATIVE_MENU_BAR: bool = false;

/// Updates replace the `cherry-git` executable.
pub(super) const UPDATE_INSTALL_KIND: crate::updates::InstallKind =
    crate::updates::InstallKind::Executable("cherry-git");

/// The operating system's name in the system report.
pub(super) const OS_NAME: &str = if cfg!(target_os = "linux") {
    "Linux"
} else {
    std::env::consts::OS
};

/// Log files go in `$XDG_STATE_HOME/cherry-git/logs` (or
/// `~/.local/state/...`), the XDG location for logs; other Unix systems
/// without a state directory use the local data directory.
pub(super) fn log_dir() -> Option<std::path::PathBuf> {
    dirs::state_dir()
        .or_else(dirs::data_local_dir)
        .map(|state| {
            state
                .join(cherry_git_shared::constants::APP_ID)
                .join("logs")
        })
}

/// Release archives exist for Linux only (not the BSDs this module also
/// serves).
pub(super) fn update_os() -> Option<cherry_git_domain::UpdateOs> {
    cfg!(target_os = "linux").then_some(cherry_git_domain::UpdateOs::Linux)
}

/// Unpacks a gzipped tarball with `tar`.
pub(super) fn extract_archive_command(
    archive: &std::path::Path,
    destination: &std::path::Path,
) -> std::process::Command {
    let mut command = std::process::Command::new("tar");
    command.arg("-xzf").arg(archive).arg("-C").arg(destination);
    command
}

/// Starts the installed executable.
pub(super) fn relaunch_command(executable: &std::path::Path) -> std::process::Command {
    std::process::Command::new(executable)
}

pub(super) const FRAME_SUPPORT: WindowFrameSupport = WindowFrameSupport::Frameless {
    app_rounds_corners: true,
};

pub(super) fn window_attributes(attributes: WindowAttributes) -> WindowAttributes {
    attributes
}

/// Monospace families tried after fontconfig's own choice.
const FALLBACK_MONOSPACE_FONTS: [&str; 3] =
    ["DejaVu Sans Mono", "Liberation Mono", "Noto Sans Mono"];

/// The monospace font fontconfig is configured with (as `fc-match
/// monospace` reports it), then common monospace families. VS Code's
/// default Linux editor font is the generic `monospace` alias, which Slint
/// does not resolve, so the alias is looked up here.
pub(super) fn default_font_candidates() -> Vec<String> {
    let mut command = std::process::Command::new("fc-match");
    command
        .args(["-f", "%{family[0]}", "monospace"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let configured = match command.output() {
        Ok(output) if output.status.success() => fontconfig_family(&output.stdout),
        Ok(_) => None,
        Err(error) => {
            tracing::debug!(%error, "could not ask fontconfig for the monospace font");
            None
        }
    };
    monospace_candidates(configured)
}

/// The family name `fc-match -f '%{family[0]}'` printed; `None` when empty.
fn fontconfig_family(stdout: &[u8]) -> Option<String> {
    let family = String::from_utf8_lossy(stdout).trim().to_owned();
    (!family.is_empty()).then_some(family)
}

/// `configured` (if any), then the fallbacks, without duplicates.
fn monospace_candidates(configured: Option<String>) -> Vec<String> {
    let mut candidates: Vec<String> = configured.into_iter().collect();
    for fallback in FALLBACK_MONOSPACE_FONTS {
        if !candidates
            .iter()
            .any(|known| known.eq_ignore_ascii_case(fallback))
        {
            candidates.push(fallback.to_owned());
        }
    }
    candidates
}

/// Child processes need no adjustment here.
pub(super) fn configure_background_command(_command: &mut std::process::Command) {}

/// `xdg-open URL` (see [`super::open_url_command`]).
pub(super) fn open_url_command(url: &str) -> std::process::Command {
    let mut command = std::process::Command::new("xdg-open");
    command.arg(url);
    command
}

/// `xdg-open FOLDER` (see [`super::open_folder_command`]).
pub(super) fn open_folder_command(folder: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new("xdg-open");
    command.arg(folder);
    command
}

/// `xdg-open PARENT`: there is no file-manager-neutral command that
/// selects an item, so the folder holding `path` opens (see
/// [`super::reveal_path_command`]).
pub(super) fn reveal_path_command(path: &std::path::Path) -> std::process::Command {
    open_folder_command(path.parent().unwrap_or(path))
}

/// The freedesktop.org Trash (the desktop's own trash folder).
pub(super) fn trash_context() -> trash::TrashContext {
    trash::TrashContext::default()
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

/// The freedesktop notification service reports a click on the
/// notification's body as its "default" action, if it has one.
pub(super) fn prepare_notification(notification: &mut notify_rust::Notification) {
    notification.action("default", "default");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fontconfig_family_trims_and_rejects_empty_output() {
        assert_eq!(fontconfig_family(b"Hack\n"), Some("Hack".to_owned()));
        assert_eq!(fontconfig_family(b"  "), None);
    }

    #[test]
    fn configured_font_comes_first_without_duplicating_fallbacks() {
        assert_eq!(
            monospace_candidates(Some("DejaVu Sans Mono".to_owned())),
            vec!["DejaVu Sans Mono", "Liberation Mono", "Noto Sans Mono"]
        );
        assert_eq!(monospace_candidates(Some("Hack".to_owned()))[0], "Hack");
        assert_eq!(monospace_candidates(None).len(), 3);
    }

    #[test]
    fn default_font_candidates_are_never_empty() {
        assert!(!default_font_candidates().is_empty());
    }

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
