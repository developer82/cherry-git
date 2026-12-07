//! Windows: undecorated window with rounded corners requested from DWM
//! (honored on Windows 11; ignored on Windows 10).

use slint::winit_030::winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
use slint::winit_030::winit::window::WindowAttributes;

use super::WindowFrameSupport;

/// Windows has no global menu bar; the title bar shows the menus.
pub(super) const NATIVE_MENU_BAR: bool = false;

/// Updates replace `cherry-git.exe`.
pub(super) const UPDATE_INSTALL_KIND: crate::updates::InstallKind =
    crate::updates::InstallKind::Executable("cherry-git.exe");

/// The operating system's name in the system report.
pub(super) const OS_NAME: &str = "Windows";

/// Log files go in `%LOCALAPPDATA%\cherry-git\logs`.
pub(super) fn log_dir() -> Option<std::path::PathBuf> {
    dirs::data_local_dir().map(|data| data.join(cherry_git_shared::constants::APP_ID).join("logs"))
}

/// Release archives exist for Windows.
pub(super) fn update_os() -> Option<cherry_git_domain::UpdateOs> {
    Some(cherry_git_domain::UpdateOs::Windows)
}

/// Unpacks a zip with the `tar.exe` (bsdtar) built into Windows 10 1803
/// and later. Its full path is used: another `tar` on `PATH` (such as Git
/// for Windows') may not read zip files.
pub(super) fn extract_archive_command(
    archive: &std::path::Path,
    destination: &std::path::Path,
) -> std::process::Command {
    let system_root = std::env::var_os("SystemRoot").map_or_else(
        || std::path::PathBuf::from(r"C:\Windows"),
        std::path::PathBuf::from,
    );
    let mut command = std::process::Command::new(system_root.join("System32").join("tar.exe"));
    command.arg("-xf").arg(archive).arg("-C").arg(destination);
    command
}

/// Starts the installed executable.
pub(super) fn relaunch_command(executable: &std::path::Path) -> std::process::Command {
    std::process::Command::new(executable)
}

pub(super) const FRAME_SUPPORT: WindowFrameSupport = WindowFrameSupport::Frameless {
    app_rounds_corners: false,
};

pub(super) fn window_attributes(attributes: WindowAttributes) -> WindowAttributes {
    attributes.with_corner_preference(CornerPreference::Round)
}

/// VS Code's default editor font on Windows, with its fallback.
pub(super) fn default_font_candidates() -> Vec<String> {
    vec!["Consolas".to_owned(), "Courier New".to_owned()]
}

/// Hides the console window a child process would otherwise open (the
/// release build has no console of its own).
pub(super) fn configure_background_command(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    /// `CREATE_NO_WINDOW` process creation flag.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// `rundll32 url.dll,FileProtocolHandler URL` (see
/// [`super::open_url_command`]): opens the URL with its registered
/// handler without a shell, so `&` and `^` in it are not interpreted.
pub(super) fn open_url_command(url: &str) -> std::process::Command {
    let mut command = std::process::Command::new("rundll32");
    command.arg("url.dll,FileProtocolHandler").arg(url);
    command
}

/// `explorer FOLDER` (see [`super::open_folder_command`]). git prints paths
/// with `/`, which Explorer does not accept, so separators become `\`.
pub(super) fn open_folder_command(folder: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new("explorer");
    command.arg(backslash_separators(folder.as_os_str()));
    command
}

/// `explorer /select, PATH`: Explorer opens the folder with `path`
/// selected (see [`super::reveal_path_command`]).
pub(super) fn reveal_path_command(path: &std::path::Path) -> std::process::Command {
    let mut command = std::process::Command::new("explorer");
    command
        .arg("/select,")
        .arg(backslash_separators(path.as_os_str()));
    command
}

/// Recreates the symbolic link `from` at `to`, pointing at the same target,
/// as a file or directory link like the original (see
/// [`super::copy_link`]). Windows allows this only with Developer Mode or
/// the symlink privilege.
pub(super) fn copy_link(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::fs::FileTypeExt;
    let target = std::fs::read_link(from)?;
    if std::fs::symlink_metadata(from)?
        .file_type()
        .is_symlink_dir()
    {
        std::os::windows::fs::symlink_dir(target, to)
    } else {
        std::os::windows::fs::symlink_file(target, to)
    }
}

/// The Recycle Bin (through the shell's file operations).
pub(super) fn trash_context() -> trash::TrashContext {
    trash::TrashContext::default()
}

/// `path` with every `/` replaced by `\` (other characters, including
/// unpaired UTF-16 surrogates, are kept).
fn backslash_separators(path: &std::ffi::OsStr) -> std::ffi::OsString {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    let wide: Vec<u16> = path
        .encode_wide()
        .map(|unit| {
            if unit == u16::from(b'/') {
                u16::from(b'\\')
            } else {
                unit
            }
        })
        .collect();
    std::ffi::OsString::from_wide(&wide)
}

/// A path printed by a command: git for Windows prints UTF-8.
pub(super) fn path_from_output(bytes: Vec<u8>) -> Option<std::path::PathBuf> {
    String::from_utf8(bytes).ok().map(Into::into)
}

/// PowerShell 7, then Windows PowerShell, then `%ComSpec%` (see
/// [`super::terminal_shell`]).
pub(super) fn terminal_shell() -> super::TerminalShell {
    let directories: Vec<_> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    for name in ["pwsh", "powershell"] {
        if let Some(program) = super::find_executable(&directories, &format!("{name}.exe")) {
            let mut command = portable_pty::CommandBuilder::new(&program);
            command.arg("-NoLogo");
            return super::TerminalShell {
                command,
                name: name.to_owned(),
                program: program.to_string_lossy().into_owned(),
            };
        }
    }
    super::default_terminal_shell()
}

/// Adds the arguments that make the shell `name` run `command_line` and
/// exit: PowerShell's `-Command` (without the profile), or `cmd /D /S /C`
/// (passed unquoted, as cmd expects).
pub(super) fn add_command_line(
    command: &mut std::process::Command,
    name: &str,
    command_line: &str,
) {
    use std::os::windows::process::CommandExt;
    if name.eq_ignore_ascii_case("pwsh") || name.eq_ignore_ascii_case("powershell") {
        command.args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            command_line,
        ]);
    } else {
        command.raw_arg(format!("/D /S /C \"{command_line}\""));
    }
}

/// A pseudo-terminal command running `program`: batch files (npm's `.cmd`
/// launchers) run through `%ComSpec%`, which they need.
pub(super) fn terminal_program_command(program: &std::path::Path) -> portable_pty::CommandBuilder {
    let is_batch = program.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("cmd") || extension.eq_ignore_ascii_case("bat")
    });
    if !is_batch {
        return portable_pty::CommandBuilder::new(program);
    }
    let interpreter = std::env::var_os("ComSpec").unwrap_or_else(|| "cmd.exe".into());
    let mut command = portable_pty::CommandBuilder::new(interpreter);
    command.args(["/D".as_ref(), "/C".as_ref(), program.as_os_str()]);
    command
}

/// Nothing to prepare: `taskkill /T` follows child processes.
pub(super) fn isolate_process_tree(_command: &mut std::process::Command) {}

/// Stops the child and its descendants with `taskkill /T /F`, then reaps it.
pub(super) fn kill_process_tree(child: &mut std::process::Child) {
    let mut taskkill = std::process::Command::new("taskkill");
    taskkill
        .args(["/T", "/F", "/PID", &child.id().to_string()])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    configure_background_command(&mut taskkill);
    if let Err(error) = taskkill.status() {
        tracing::debug!(%error, "could not stop the command's processes");
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Extensions tried when `PATHEXT` is not set.
const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

/// File names `name` may have on disk: `name` itself when it has an
/// extension, otherwise `name` with each `PATHEXT` extension (a file
/// without an extension cannot be started on Windows).
pub(super) fn executable_file_names(name: &str) -> Vec<std::ffi::OsString> {
    let pathext = std::env::var_os("PATHEXT");
    file_names_with_extensions(name, pathext.as_deref())
}

fn file_names_with_extensions(
    name: &str,
    pathext: Option<&std::ffi::OsStr>,
) -> Vec<std::ffi::OsString> {
    if std::path::Path::new(name).extension().is_some() {
        return vec![name.into()];
    }
    let pathext = pathext
        .and_then(std::ffi::OsStr::to_str)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(DEFAULT_PATHEXT);
    pathext
        .split(';')
        .map(str::trim)
        .filter(|extension| extension.starts_with('.') && extension.len() > 1)
        .map(|extension| format!("{name}{}", extension.to_ascii_lowercase()).into())
        .collect()
}

/// Whether `path` is a file (Windows decides executability by extension).
pub(super) fn is_executable(path: &std::path::Path) -> bool {
    path.is_file()
}

/// Where npm installs global command-line tools for the user
/// (`%APPDATA%\npm`), which may be missing from an application's `PATH`.
pub(super) fn user_program_directories() -> Vec<std::path::PathBuf> {
    dirs::data_dir()
        .map(|app_data| app_data.join("npm"))
        .into_iter()
        .collect()
}

/// Applications inherit the user's `PATH` on Windows; there is no login
/// shell to ask.
pub(super) fn login_shell_path() -> Option<std::ffi::OsString> {
    None
}

/// Windows toasts need nothing more: clicks are reported by the toast.
pub(super) fn prepare_notification(_notification: &mut notify_rust::Notification) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_gets_the_folder_with_backslashes() {
        let command = open_folder_command(std::path::Path::new("C:/Users/dev/orbit"));
        assert_eq!(command.get_program(), "explorer");
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, [std::ffi::OsStr::new(r"C:\Users\dev\orbit")]);
    }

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

    #[test]
    fn names_without_extension_try_each_pathext_extension() {
        let pathext = std::ffi::OsString::from(".EXE; .Cmd;;bad");
        assert_eq!(
            file_names_with_extensions("claude", Some(&pathext)),
            vec![
                std::ffi::OsString::from("claude.exe"),
                std::ffi::OsString::from("claude.cmd")
            ]
        );
        assert_eq!(
            file_names_with_extensions("claude", None),
            ["claude.com", "claude.exe", "claude.bat", "claude.cmd"]
                .map(std::ffi::OsString::from)
                .to_vec()
        );
    }

    #[test]
    fn names_with_extension_are_used_as_is() {
        assert_eq!(
            file_names_with_extensions("pwsh.exe", None),
            vec![std::ffi::OsString::from("pwsh.exe")]
        );
    }

    #[test]
    fn finds_npm_cmd_launchers() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("codex"), b"").unwrap();
        std::fs::write(dir.path().join("codex.cmd"), b"").unwrap();
        assert_eq!(
            super::super::find_executable(&[dir.path()], "codex"),
            Some(dir.path().join("codex.cmd"))
        );
    }
}
