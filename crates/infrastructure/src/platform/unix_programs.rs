//! Finding command-line programs on macOS, Linux, and other Unix systems.
//!
//! Applications started from the desktop (Finder, Dock, a launcher) do not
//! inherit the `PATH` the user's shell profile sets up, so the login
//! shell's `PATH` is read as well.

use std::ffi::OsString;
use std::io::Read;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// Longest wait for the login shell to report its environment.
const LOGIN_SHELL_TIMEOUT: Duration = Duration::from_secs(5);

/// Line printed before the environment, so text that shell startup files
/// print first is skipped.
const ENV_MARKER: &str = "__CHERRY_GIT_ENV__";

/// Adds the arguments that make the shell `name` run `command_line` and
/// exit: `-l -c` (a login shell, so the profile's `PATH` applies).
pub(super) fn add_command_line(command: &mut Command, _name: &str, command_line: &str) {
    command.args(["-l", "-c", command_line]);
}

/// Starts the command in a new process group, so [`kill_process_tree`]
/// reaches the programs it starts.
pub(super) fn isolate_process_tree(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

/// Sends `SIGTERM` to the child's process group (with the `kill` program:
/// no `unsafe` signal calls), then kills and reaps the child.
pub(super) fn kill_process_tree(child: &mut std::process::Child) {
    let group = format!("-{}", child.id());
    let stopped = Command::new("kill")
        .args(["-TERM", "--", &group])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    if let Err(error) = stopped {
        tracing::debug!(%error, "could not stop the command's process group");
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// File names `name` may have on disk: just `name` on Unix.
pub(super) fn executable_file_names(name: &str) -> Vec<OsString> {
    vec![name.into()]
}

/// Whether `path` is a file (or a link to one) that may be executed.
pub(super) fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

/// Directories users commonly install command-line tools into that may be
/// missing from an application's `PATH`.
pub(super) fn user_program_directories() -> Vec<PathBuf> {
    let mut directories: Vec<PathBuf> = dirs::home_dir()
        .map(|home| {
            [
                ".local/bin",
                ".claude/local",
                ".npm-global/bin",
                ".bun/bin",
                ".volta/bin",
                ".opencode/bin",
            ]
            .into_iter()
            .map(|relative| home.join(relative))
            .collect()
        })
        .unwrap_or_default();
    directories.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    directories
}

/// The `PATH` of the user's interactive login shell, or `None` if it cannot
/// be read in time. Blocks for up to [`LOGIN_SHELL_TIMEOUT`].
pub(super) fn login_shell_path() -> Option<OsString> {
    let shell = portable_pty::CommandBuilder::new_default_prog().get_shell();
    login_shell_path_from(Path::new(&shell), LOGIN_SHELL_TIMEOUT)
}

/// Runs `shell` as an interactive login shell (so both profile and rc files
/// apply) and reads `PATH` from the environment it prints.
fn login_shell_path_from(shell: &Path, timeout: Duration) -> Option<OsString> {
    let mut child = Command::new(shell)
        .args(["-i", "-l", "-c", &format!("echo {ENV_MARKER}; env")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .inspect_err(|error| tracing::debug!(%error, "could not start the login shell"))
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (sender, receiver) = mpsc::channel();
    // Reads on its own thread so a shell that never exits cannot block the
    // caller past the timeout.
    let reader = thread::Builder::new()
        .name("login-shell-env".to_owned())
        .spawn(move || {
            let mut output = Vec::new();
            let result = stdout.read_to_end(&mut output).map(|_| output);
            let _ = sender.send(result);
        });
    if reader.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    let output = receiver.recv_timeout(timeout);
    if output.is_err() {
        tracing::debug!("login shell did not report its environment in time");
        let _ = child.kill();
    }
    let _ = child.wait();
    parse_env_path(&output.ok()?.ok()?)
}

/// `PATH` from `env` output that follows the [`ENV_MARKER`] line.
fn parse_env_path(output: &[u8]) -> Option<OsString> {
    let mut lines = output.split(|byte| *byte == b'\n');
    lines.find(|line| *line == ENV_MARKER.as_bytes())?;
    lines
        .find_map(|line| line.strip_prefix(b"PATH="))
        .filter(|path| !path.is_empty())
        .map(|path| OsString::from_vec(path.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_path_is_read_after_the_marker() {
        let output = b"PATH=/noise\nwelcome!\n__CHERRY_GIT_ENV__\nHOME=/h\nPATH=/a:/b\nX=1\n";
        assert_eq!(parse_env_path(output), Some("/a:/b".into()));
    }

    #[test]
    fn env_without_marker_or_path_gives_nothing() {
        assert_eq!(parse_env_path(b"PATH=/a\n"), None);
        assert_eq!(parse_env_path(b"__CHERRY_GIT_ENV__\nHOME=/h\n"), None);
        assert_eq!(parse_env_path(b"__CHERRY_GIT_ENV__\nPATH=\n"), None);
        assert_eq!(parse_env_path(b""), None);
    }

    #[test]
    fn reads_path_from_a_real_shell() {
        let path = login_shell_path_from(Path::new("/bin/sh"), LOGIN_SHELL_TIMEOUT);
        assert!(path.is_some_and(|path| !path.is_empty()));
    }

    #[test]
    fn missing_shell_gives_nothing() {
        let path = login_shell_path_from(Path::new("/nonexistent/shell"), LOGIN_SHELL_TIMEOUT);
        assert_eq!(path, None);
    }

    #[test]
    fn shell_that_never_finishes_times_out() {
        let dir = tempfile::tempdir().unwrap();
        let shell = dir.path().join("slow-shell");
        std::fs::write(&shell, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            login_shell_path_from(&shell, Duration::from_millis(50)),
            None
        );
    }

    #[test]
    fn only_executable_files_count() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("tool");
        std::fs::write(&program, b"").unwrap();
        assert!(!is_executable(&program));
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(is_executable(&program));
        assert!(!is_executable(dir.path()));
        assert!(!is_executable(&dir.path().join("missing")));
    }

    #[test]
    fn programs_have_no_file_extension() {
        assert_eq!(
            executable_file_names("claude"),
            vec![OsString::from("claude")]
        );
    }

    #[test]
    fn user_directories_include_system_wide_locations() {
        let directories = user_program_directories();
        assert!(directories.contains(&PathBuf::from("/usr/local/bin")));
    }
}
