//! Shell integration: starts supported shells so they report their prompt
//! cycle with OSC 133 semantic prompt marks (see ADR 0012).
//!
//! - zsh: `ZDOTDIR` points at a folder of startup files that run the user's
//!   own files, then add `precmd`/`preexec` hooks.
//! - bash: `--init-file` runs the login startup files, then adds
//!   `PROMPT_COMMAND` and a `DEBUG` trap.
//! - PowerShell: the prompt function is wrapped by a script passed with
//!   `-EncodedCommand` (not a file, so the execution policy does not block
//!   it), after the user's profile has run.
//! - cmd: the `PROMPT` variable carries the marks.
//!
//! Script files are written to a per-user folder (the app cache).

use std::ffi::OsString;
use std::io;
use std::path::Path;

use cherry_git_domain::ShellKind;
use portable_pty::CommandBuilder;

use crate::platform::TerminalShell;

/// Startup file template for `.zshenv` and `.zprofile`.
const ZSH_STARTUP: &str = include_str!("shell_integration/zsh_startup.zsh");
/// `.zshrc`.
const ZSHRC: &str = include_str!("shell_integration/zshrc.zsh");
/// bash `--init-file`.
const BASHRC: &str = include_str!("shell_integration/bashrc.bash");
/// PowerShell prompt wrapper.
const POWERSHELL: &str = include_str!("shell_integration/integration.ps1");

/// Environment variable holding the user's own `ZDOTDIR`.
const USER_ZDOTDIR: &str = "CHERRY_GIT_USER_ZDOTDIR";

/// The command that starts `shell` with integration for `kind`, writing any
/// script files to `directory`. `None` when the shell is not supported.
///
/// # Errors
///
/// When the script files cannot be written.
pub(crate) fn integrated_command(
    shell: &TerminalShell,
    kind: ShellKind,
    directory: &Path,
) -> io::Result<Option<CommandBuilder>> {
    let command = match kind {
        ShellKind::Zsh => {
            let folder = directory.join("zsh");
            write_if_changed(
                &folder,
                ".zshenv",
                &ZSH_STARTUP.replace("@FILE@", ".zshenv"),
            )?;
            write_if_changed(
                &folder,
                ".zprofile",
                &ZSH_STARTUP.replace("@FILE@", ".zprofile"),
            )?;
            write_if_changed(&folder, ".zshrc", ZSHRC)?;
            let mut command = CommandBuilder::new(&shell.program);
            command.arg("-l");
            match std::env::var_os("ZDOTDIR") {
                Some(user) => command.env(USER_ZDOTDIR, user),
                None => command.env_remove(USER_ZDOTDIR),
            }
            command.env("ZDOTDIR", &folder);
            command
        }
        ShellKind::Bash => {
            let folder = directory.join("bash");
            write_if_changed(&folder, "bashrc", BASHRC)?;
            let mut command = CommandBuilder::new(&shell.program);
            command.arg("--init-file");
            command.arg(folder.join("bashrc"));
            command.arg("-i");
            command
        }
        ShellKind::Pwsh | ShellKind::WindowsPowerShell => {
            let mut command = shell.command.clone();
            command.arg("-NoExit");
            command.arg("-EncodedCommand");
            command.arg(encode_powershell_command(POWERSHELL));
            command
        }
        ShellKind::Cmd => {
            let mut command = shell.command.clone();
            let user_prompt = command
                .get_env("PROMPT")
                .map(OsString::from)
                .unwrap_or_else(|| OsString::from("$P$G"));
            command.env("PROMPT", cmd_prompt(&user_prompt));
            command
        }
        ShellKind::Other => return Ok(None),
    };
    Ok(Some(command))
}

/// cmd's `PROMPT` with marks around `user_prompt` (`$e` is ESC; `$e\` ends
/// the sequence). cmd reports no exit codes, so `D` has none.
fn cmd_prompt(user_prompt: &OsString) -> OsString {
    let mut prompt = OsString::from("$e]133;D$e\\$e]133;A$e\\");
    prompt.push(user_prompt);
    prompt.push("$e]133;B$e\\");
    prompt
}

/// `script` as PowerShell's `-EncodedCommand` expects it: Base64 of
/// UTF-16LE.
fn encode_powershell_command(script: &str) -> String {
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64(&bytes)
}

/// Standard Base64 with padding.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let first = chunk[0];
        let second = chunk.get(1).copied().unwrap_or(0);
        let third = chunk.get(2).copied().unwrap_or(0);
        let indices = [
            first >> 2,
            ((first & 0b11) << 4) | (second >> 4),
            ((second & 0b1111) << 2) | (third >> 6),
            third & 0b11_1111,
        ];
        for (position, index) in indices.into_iter().enumerate() {
            if position <= chunk.len() {
                output.push(char::from(ALPHABET[usize::from(index)]));
            } else {
                output.push('=');
            }
        }
    }
    output
}

/// Writes `contents` to `folder/name` unless it already holds exactly that
/// (so a running shell never reads a half-written file).
fn write_if_changed(folder: &Path, name: &str, contents: &str) -> io::Result<()> {
    let path = folder.join(name);
    if std::fs::read(&path).is_ok_and(|existing| existing == contents.as_bytes()) {
        return Ok(());
    }
    std::fs::create_dir_all(folder)?;
    let partial = folder.join(format!("{name}.partial"));
    std::fs::write(&partial, contents)?;
    std::fs::rename(&partial, &path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(program: &str) -> TerminalShell {
        TerminalShell {
            command: CommandBuilder::new(program),
            name: program.to_owned(),
            program: program.to_owned(),
        }
    }

    fn argv(command: &CommandBuilder) -> Vec<String> {
        command
            .get_argv()
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn powershell_commands_are_utf16le_base64() {
        // "dir" in UTF-16LE.
        assert_eq!(encode_powershell_command("dir"), "ZABpAHIA");
    }

    #[test]
    fn zsh_gets_a_zdotdir_of_startup_files() {
        let directory = tempfile::tempdir().unwrap();
        let command = integrated_command(&shell("/bin/zsh"), ShellKind::Zsh, directory.path())
            .unwrap()
            .unwrap();
        assert_eq!(argv(&command), ["/bin/zsh", "-l"]);
        let folder = directory.path().join("zsh");
        assert_eq!(command.get_env("ZDOTDIR"), Some(folder.as_os_str()));
        let zshenv = std::fs::read_to_string(folder.join(".zshenv")).unwrap();
        assert!(zshenv.contains("\"$ZDOTDIR/.zshenv\""));
        assert!(!zshenv.contains("@FILE@"));
        let zprofile = std::fs::read_to_string(folder.join(".zprofile")).unwrap();
        assert!(zprofile.contains("\"$ZDOTDIR/.zprofile\""));
        let zshrc = std::fs::read_to_string(folder.join(".zshrc")).unwrap();
        assert!(zshrc.contains("133;A"));
    }

    #[test]
    fn bash_gets_an_init_file() {
        let directory = tempfile::tempdir().unwrap();
        let command = integrated_command(&shell("/bin/bash"), ShellKind::Bash, directory.path())
            .unwrap()
            .unwrap();
        let init_file = directory.path().join("bash").join("bashrc");
        assert_eq!(
            argv(&command),
            [
                "/bin/bash".to_owned(),
                "--init-file".to_owned(),
                init_file.to_string_lossy().into_owned(),
                "-i".to_owned()
            ]
        );
        assert!(
            std::fs::read_to_string(init_file)
                .unwrap()
                .contains("PROMPT_COMMAND")
        );
    }

    #[test]
    fn powershell_gets_an_encoded_command_after_its_own_arguments() {
        let directory = tempfile::tempdir().unwrap();
        let mut pwsh = shell("pwsh.exe");
        pwsh.command.arg("-NoLogo");
        let command = integrated_command(&pwsh, ShellKind::Pwsh, directory.path())
            .unwrap()
            .unwrap();
        let arguments = argv(&command);
        assert_eq!(
            arguments[..4],
            ["pwsh.exe", "-NoLogo", "-NoExit", "-EncodedCommand"]
        );
        assert_eq!(arguments[4], encode_powershell_command(POWERSHELL));
        // Nothing is written for PowerShell.
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
    }

    #[test]
    fn cmd_gets_a_marked_prompt() {
        let directory = tempfile::tempdir().unwrap();
        let mut cmd = shell("cmd.exe");
        cmd.command.env("PROMPT", "$P$_$G");
        let command = integrated_command(&cmd, ShellKind::Cmd, directory.path())
            .unwrap()
            .unwrap();
        assert_eq!(
            command.get_env("PROMPT"),
            Some(std::ffi::OsStr::new(
                "$e]133;D$e\\$e]133;A$e\\$P$_$G$e]133;B$e\\"
            ))
        );
    }

    #[test]
    fn other_shells_are_not_integrated() {
        let directory = tempfile::tempdir().unwrap();
        assert!(
            integrated_command(&shell("fish"), ShellKind::Other, directory.path())
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn unchanged_files_are_not_rewritten() {
        let directory = tempfile::tempdir().unwrap();
        write_if_changed(directory.path(), "f", "one").unwrap();
        let modified = std::fs::metadata(directory.path().join("f"))
            .unwrap()
            .modified()
            .unwrap();
        write_if_changed(directory.path(), "f", "one").unwrap();
        assert_eq!(
            std::fs::metadata(directory.path().join("f"))
                .unwrap()
                .modified()
                .unwrap(),
            modified
        );
        write_if_changed(directory.path(), "f", "two").unwrap();
        assert_eq!(
            std::fs::read_to_string(directory.path().join("f")).unwrap(),
            "two"
        );
    }

    #[test]
    fn unwritable_folders_are_errors() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("file");
        std::fs::write(&file, "").unwrap();
        assert!(integrated_command(&shell("/bin/bash"), ShellKind::Bash, &file).is_err());
    }
}
