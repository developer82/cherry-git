//! OS-specific window integration for the Slint (winit) backend.
//!
//! Each OS module provides `FRAME_SUPPORT`, `NATIVE_MENU_BAR`, a
//! `window_attributes` hook that adjusts the native window before it is
//! created, and the self-update pieces (`UPDATE_INSTALL_KIND`,
//! `update_os`, and the archive unpack and relaunch commands).

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as os;

#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as os;

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod linux;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
use linux as os;

mod window_placement;

pub use window_placement::{DisplayRequests, DisplaysListener, WindowEvents};

#[cfg(unix)]
mod unix_programs;
#[cfg(unix)]
use unix_programs as programs;
#[cfg(windows)]
use windows as programs;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use cherry_git_application::WindowActivity;

/// How the operating system frames the main window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WindowFrameSupport {
    /// A native window whose title bar is transparent and overlaid by app
    /// content, with the native window buttons hidden. The OS draws rounded
    /// corners and the shadow, and animates maximize (zoom).
    NativeOverlay {
        /// Height in logical pixels of the native title-bar strip at the top
        /// of the window. The OS handles double-clicks there itself (zoom or
        /// minimize, per the user's system setting), so the app must not.
        title_bar_height: f32,
    },
    /// An undecorated window; the app draws all chrome.
    Frameless {
        /// Whether the app must round the window corners itself (the OS
        /// does not).
        app_rounds_corners: bool,
    },
}

/// The installed windowing backend.
pub struct WindowBackend {
    /// How the OS frames the main window.
    pub frame: WindowFrameSupport,
    /// Whether the OS shows the application menus in its own menu bar
    /// (macOS) rather than in the window.
    pub native_menu_bar: bool,
    /// The connected displays, known when the event loop starts (before the
    /// main window is created).
    pub displays: DisplayRequests,
}

/// Selects the winit backend with this OS's window adjustments. `events`
/// are told about the main window's geometry and the app's exit.
///
/// Call once, before creating any window.
///
/// # Errors
///
/// Returns [`slint::PlatformError`] if the backend cannot be initialized
/// (for example, no display is available).
pub fn install_window_backend(events: WindowEvents) -> Result<WindowBackend, slint::PlatformError> {
    let displays = DisplayRequests::default();
    slint::BackendSelector::new()
        .backend_name("winit".to_owned())
        .with_winit_window_attributes_hook(os::window_attributes)
        .with_winit_custom_application_handler(window_placement::WindowPlacementHandler::new(
            displays.clone(),
            events,
        ))
        .select()?;
    Ok(WindowBackend {
        frame: os::FRAME_SUPPORT,
        native_menu_bar: os::NATIVE_MENU_BAR,
        displays,
    })
}

/// Calls `listener` whenever `window` gains or loses OS focus, becomes
/// hidden or visible again, or receives user input (pointer, wheel, touch,
/// or keyboard). Events are delivered on the UI thread. Does nothing if the
/// window is not backed by winit.
pub fn observe_window_activity(
    window: &slint::Window,
    listener: impl Fn(WindowActivity) + 'static,
) {
    use slint::winit_030::{EventResult, WinitWindowAccessor};

    window.on_winit_window_event(move |_, event| {
        if let Some(activity) = window_activity(event) {
            listener(activity);
        }
        EventResult::Propagate
    });
}

/// The activity a winit window event reports, if any.
fn window_activity(event: &slint::winit_030::winit::event::WindowEvent) -> Option<WindowActivity> {
    use slint::winit_030::winit::event::WindowEvent;

    match event {
        WindowEvent::Focused(active) => Some(WindowActivity::Focused(*active)),
        WindowEvent::Occluded(occluded) => Some(WindowActivity::Occluded(*occluded)),
        WindowEvent::CursorMoved { .. }
        | WindowEvent::MouseWheel { .. }
        | WindowEvent::MouseInput { .. }
        | WindowEvent::Touch(_)
        | WindowEvent::KeyboardInput { .. } => Some(WindowActivity::Input),
        _ => None,
    }
}

/// What an update of this application replaces (see
/// [`crate::updates::SystemUpdateInstaller`]).
pub(crate) const UPDATE_INSTALL_KIND: crate::updates::InstallKind = os::UPDATE_INSTALL_KIND;

/// The operating system release archives are published for, or `None`
/// when there are none for this one.
pub(crate) fn update_os() -> Option<cherry_git_domain::UpdateOs> {
    os::update_os()
}

/// The operating system's name (`macOS`, `Windows`, `Linux`).
pub(crate) const OS_NAME: &str = os::OS_NAME;

/// The folder the application writes its log files to, or `None` if the
/// OS reports no suitable directory.
///
/// - macOS: `~/Library/Logs/cherry-git`
/// - Linux: `$XDG_STATE_HOME/cherry-git/logs` (or `~/.local/state/...`)
/// - Windows: `%LOCALAPPDATA%\cherry-git\logs`
#[must_use]
pub fn log_dir() -> Option<PathBuf> {
    os::log_dir()
}

/// The command that unpacks a release archive into the existing folder
/// `destination`: `ditto` on macOS, `tar` elsewhere. Paths are separate
/// arguments; no shell is involved.
pub(crate) fn extract_archive_command(archive: &Path, destination: &Path) -> std::process::Command {
    let mut command = os::extract_archive_command(archive, destination);
    configure_background_command(&mut command);
    command
}

/// The command that starts the application installed at `location` (the
/// bundle on macOS, the executable elsewhere).
pub(crate) fn relaunch_command(location: &Path) -> std::process::Command {
    os::relaunch_command(location)
}

/// The platform's default monospace font families for code-like text, most
/// preferred first (never empty): VS Code's editor fonts. macOS: Menlo, then Monaco;
/// Windows: Consolas, then Courier New; Linux: the monospace font
/// fontconfig is configured with, then common monospace families.
///
/// On Linux this runs `fc-match`; call it off the UI thread.
#[must_use]
pub fn default_font_candidates() -> Vec<String> {
    os::default_font_candidates()
}

/// Adjusts a command for running a background tool such as git (for
/// example, so no console window appears on Windows).
pub fn configure_background_command(command: &mut std::process::Command) {
    os::configure_background_command(command);
}

/// The command that opens `url` (a checked web address) in the default
/// browser: `open` on macOS, `xdg-open` on Linux, and the URL protocol
/// handler on Windows. The URL is one argument; no shell is involved.
#[must_use]
pub fn open_url_command(url: &str) -> std::process::Command {
    let mut command = os::open_url_command(url);
    configure_background_command(&mut command);
    command
}

/// The command that shows `folder` in the system file manager: `open` (Finder)
/// on macOS, `explorer` on Windows, and `xdg-open` (the desktop's default
/// file manager) on Linux. The folder is one argument; no shell is involved.
#[must_use]
pub fn open_folder_command(folder: &Path) -> std::process::Command {
    let mut command = os::open_folder_command(folder);
    configure_background_command(&mut command);
    command
}

/// The command that shows `path` (a file or folder) selected in the system
/// file manager: `open -R` (Finder) on macOS and `explorer /select,` on
/// Windows. Linux has no common way to select an item, so `xdg-open` opens
/// the folder holding it. The path is one argument; no shell is involved.
#[must_use]
pub fn reveal_path_command(path: &Path) -> std::process::Command {
    let mut command = os::reveal_path_command(path);
    configure_background_command(&mut command);
    command
}

/// Recreates the symbolic link `from` at `to` with the same (unchanged,
/// possibly relative) target, so copying a folder copies links as links.
///
/// # Errors
///
/// The link cannot be read or created (on Windows, creating links needs
/// Developer Mode or the symlink privilege).
pub fn copy_link(from: &Path, to: &Path) -> std::io::Result<()> {
    os::copy_link(from, to)
}

/// Moves `paths` (absolute) to the system Trash: the Trash on macOS (through
/// `NSFileManager`, which needs no automation permission), the Recycle Bin
/// on Windows, and the freedesktop.org Trash on Linux. Blocks; call it off
/// the UI thread.
///
/// # Errors
///
/// The Trash refused an item (for example, a volume without a Trash).
pub fn move_to_trash(paths: &[PathBuf]) -> Result<(), trash::Error> {
    os::trash_context().delete_all(paths)
}

/// Converts a path printed by a command (without the trailing newline) to a
/// [`std::path::PathBuf`]; `None` if the bytes are not a valid path on this
/// OS.
#[must_use]
pub fn path_from_output(bytes: Vec<u8>) -> Option<std::path::PathBuf> {
    os::path_from_output(bytes)
}

/// The first program called `name` in `directories`, in order. On Windows
/// a `name` without an extension is tried with each `PATHEXT` extension
/// (so npm's `.cmd` launchers are found); on Unix the file must be
/// executable.
#[must_use]
pub fn find_executable<P: AsRef<Path>>(directories: &[P], name: &str) -> Option<PathBuf> {
    let file_names = programs::executable_file_names(name);
    directories
        .iter()
        .flat_map(|directory| {
            file_names
                .iter()
                .map(move |file_name| directory.as_ref().join(file_name))
        })
        .find(|candidate| programs::is_executable(candidate))
}

/// Directories to search for command-line programs the user installed, in
/// order and without duplicates: this process's `PATH`, then the `PATH` of
/// the user's login shell (macOS and Linux; desktop-launched apps do not
/// inherit it), then common per-user install directories.
///
/// The first call may start the login shell and block for a few seconds;
/// call it off the UI thread. The login shell's `PATH` is read once per
/// process.
#[must_use]
pub fn program_search_directories() -> Vec<PathBuf> {
    static LOGIN_SHELL_PATH: OnceLock<Option<OsString>> = OnceLock::new();
    let login_path = LOGIN_SHELL_PATH.get_or_init(programs::login_shell_path);
    search_directories(
        std::env::var_os("PATH").as_deref(),
        login_path.as_deref(),
        programs::user_program_directories(),
    )
}

/// Joins the directories of `process_path`, `login_path` (both `PATH`
/// values), and `extra`, keeping the first of each duplicate and skipping
/// empty entries.
fn search_directories(
    process_path: Option<&std::ffi::OsStr>,
    login_path: Option<&std::ffi::OsStr>,
    extra: Vec<PathBuf>,
) -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = Vec::new();
    let from_paths = [process_path, login_path]
        .into_iter()
        .flatten()
        .flat_map(std::env::split_paths);
    for directory in from_paths.chain(extra) {
        if !directory.as_os_str().is_empty() && !directories.contains(&directory) {
            directories.push(directory);
        }
    }
    directories
}

/// The shell run in terminal sessions.
pub struct TerminalShell {
    /// How to start it (arguments, environment; the caller sets the working
    /// directory).
    pub command: portable_pty::CommandBuilder,
    /// Short name for display, e.g. `zsh` or `pwsh`.
    pub name: String,
    /// Path (or name) of the shell program.
    pub program: String,
}

/// A pseudo-terminal command that runs the program at `program` (on
/// Windows, batch files run through `cmd`). The caller adds arguments,
/// the environment, and the working directory.
#[must_use]
pub fn terminal_program_command(program: &Path) -> portable_pty::CommandBuilder {
    programs::terminal_program_command(program)
}

/// Prepares a desktop notification for this OS: on macOS, which
/// application it comes from (Cherry Git's bundle, else Finder for builds
/// that are not bundled); on Linux, a default action so clicking it is
/// reported.
pub(crate) fn prepare_notification(notification: &mut notify_rust::Notification) {
    os::prepare_notification(notification);
}

/// Brings `window` to the front and gives it keyboard focus (e.g. after a
/// notification was clicked). Does nothing if the window is not backed by
/// winit.
pub fn bring_window_to_front(window: &slint::Window) {
    use slint::winit_030::WinitWindowAccessor;

    window.with_winit_window(|window| {
        window.set_minimized(false);
        window.focus_window();
    });
}

/// The user's shell for terminal sessions on this OS: on macOS and Linux
/// the login shell from `$SHELL` (or the account database), started as a
/// login shell so the user's `PATH` and profile apply; on Windows,
/// PowerShell 7 (`pwsh`), then Windows PowerShell, then `%ComSpec%`
/// (`cmd`).
#[must_use]
pub fn terminal_shell() -> TerminalShell {
    os::terminal_shell()
}

/// A command that runs `command_line` through the user's shell (the one
/// [`terminal_shell`] starts), without a terminal: on macOS and Linux as
/// `<shell> -l -c <line>` (so the profile's `PATH` applies), on Windows
/// with PowerShell's `-Command` or `cmd /C`. The caller sets the working
/// directory, environment, and pipes.
#[must_use]
pub fn background_shell_command(command_line: &str) -> std::process::Command {
    let shell = terminal_shell();
    let mut command = std::process::Command::new(&shell.program);
    programs::add_command_line(&mut command, &shell.name, command_line);
    configure_background_command(&mut command);
    command
}

/// Stops `child` and the programs it started (the shell's children), then
/// waits for it.
pub fn kill_process_tree(child: &mut std::process::Child) {
    programs::kill_process_tree(child);
}

/// Prepares `command` so [`kill_process_tree`] can stop everything it
/// starts (its own process group on Unix).
pub fn isolate_process_tree(command: &mut std::process::Command) {
    programs::isolate_process_tree(command);
}

/// The user's default (login) shell as `portable-pty` starts it.
fn default_terminal_shell() -> TerminalShell {
    let command = portable_pty::CommandBuilder::new_default_prog();
    let program = command.get_shell();
    let name = shell_name(&program);
    TerminalShell {
        command,
        name,
        program,
    }
}

/// Display name of the shell at `path`: its file name without extension.
fn shell_name(path: &str) -> String {
    // Split on both separators: Windows paths may use either.
    let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = file
        .rsplit_once('.')
        .map_or(file, |(stem, _extension)| stem);
    if stem.is_empty() {
        "shell".to_owned()
    } else {
        stem.to_owned()
    }
}

#[cfg(test)]
mod program_tests {
    use super::*;

    /// Creates an executable program file called `file_name` in `directory`.
    fn install(directory: &Path, file_name: &str) -> PathBuf {
        let path = directory.join(file_name);
        std::fs::write(&path, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        path
    }

    /// File name of program `name` as installed on this OS.
    fn program_file(name: &str) -> String {
        if cfg!(windows) {
            format!("{name}.exe")
        } else {
            name.to_owned()
        }
    }

    #[test]
    fn find_executable_searches_directories_in_order() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let third = tempfile::tempdir().unwrap();
        let expected = install(second.path(), &program_file("tool"));
        install(third.path(), &program_file("tool"));
        let directories = [first.path(), second.path(), third.path()];
        assert_eq!(find_executable(&directories, "tool"), Some(expected));
        assert_eq!(find_executable(&directories, "missing"), None);
        assert_eq!(find_executable::<&Path>(&[], "tool"), None);
    }

    #[test]
    fn search_directories_merge_paths_in_order_without_duplicates() {
        let process = std::env::join_paths(["/a", "/b"]).unwrap();
        let login = std::env::join_paths(["/b", "/c"]).unwrap();
        let directories = search_directories(
            Some(&process),
            Some(&login),
            vec![PathBuf::from("/a"), PathBuf::from("/d"), PathBuf::new()],
        );
        assert_eq!(
            directories,
            ["/a", "/b", "/c", "/d"].map(PathBuf::from).to_vec()
        );
        assert!(search_directories(None, None, Vec::new()).is_empty());
    }

    #[test]
    fn program_search_directories_include_common_install_locations() {
        let directories = program_search_directories();
        for directory in programs::user_program_directories() {
            assert!(directories.contains(&directory), "{directory:?}");
        }
    }
}

#[cfg(test)]
mod terminal_shell_tests {
    use super::*;

    #[test]
    fn shell_name_is_the_file_stem() {
        assert_eq!(shell_name("/bin/zsh"), "zsh");
        assert_eq!(shell_name(r"C:\Windows\System32\cmd.exe"), "cmd");
        assert_eq!(shell_name("pwsh.exe"), "pwsh");
        assert_eq!(shell_name("/usr/local/bin/"), "shell");
        assert_eq!(shell_name(""), "shell");
    }

    #[test]
    fn terminal_shell_has_a_name() {
        assert!(!terminal_shell().name.is_empty());
    }
}

#[cfg(test)]
mod window_activity_tests {
    use super::*;
    use slint::winit_030::winit::event::WindowEvent;

    #[test]
    fn focus_and_occlusion_events_are_reported() {
        assert_eq!(
            window_activity(&WindowEvent::Focused(true)),
            Some(WindowActivity::Focused(true))
        );
        assert_eq!(
            window_activity(&WindowEvent::Focused(false)),
            Some(WindowActivity::Focused(false))
        );
        assert_eq!(
            window_activity(&WindowEvent::Occluded(true)),
            Some(WindowActivity::Occluded(true))
        );
    }

    #[test]
    fn other_window_events_are_not_activity() {
        assert_eq!(window_activity(&WindowEvent::CloseRequested), None);
        assert_eq!(window_activity(&WindowEvent::RedrawRequested), None);
    }
}
