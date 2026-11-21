//! Runs the git executable.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use cherry_git_application::GitError;

use crate::platform;

/// Output of a finished git process.
#[derive(Debug)]
pub(crate) struct GitOutput {
    /// Exit code; `None` if the process was killed by a signal.
    pub code: Option<i32>,
    /// Standard output.
    pub stdout: Vec<u8>,
    /// Standard error, decoded and trimmed.
    pub stderr: String,
}

impl GitOutput {
    /// Whether git exited successfully.
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    /// Standard output as text (invalid UTF-8 is replaced).
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// Starts git processes for one executable.
///
/// Arguments are passed directly to the process (never through a shell).
/// Every command runs non-interactively: no credential prompts, no optional
/// index locks (so reading never blocks the user's own git commands), and
/// literal pathspecs (file names are never treated as patterns).
#[derive(Debug, Clone)]
pub(crate) struct GitRunner {
    program: PathBuf,
}

impl GitRunner {
    pub fn new(program: PathBuf) -> Self {
        Self { program }
    }

    /// Runs `git <args>` in `dir` and returns its output, whatever the exit
    /// code.
    ///
    /// # Errors
    ///
    /// [`GitError::GitNotFound`] if the executable does not exist, or
    /// [`GitError::Io`] if it cannot be started.
    pub fn run_raw<I, S>(&self, dir: &Path, args: I) -> Result<GitOutput, GitError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut command = Command::new(&self.program);
        command
            .arg("-C")
            .arg(dir)
            .args([
                "--literal-pathspecs",
                "-c",
                "core.quotepath=off",
                "-c",
                "color.ui=never",
                "-c",
                "log.showSignature=false",
                "-c",
                "diff.external=",
            ])
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .stdin(Stdio::null());
        platform::configure_background_command(&mut command);
        let output = command.output().map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => GitError::GitNotFound,
            _ => GitError::Io(error),
        })?;
        Ok(GitOutput {
            code: output.status.code(),
            stdout: output.stdout,
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        })
    }

    /// Runs `git <args>` in `dir` and returns its standard output.
    ///
    /// # Errors
    ///
    /// As [`Self::run_raw`], plus [`GitError::CommandFailed`] if git exits
    /// with an error.
    pub fn run<I, S>(&self, dir: &Path, args: I) -> Result<GitOutput, GitError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<S> = args.into_iter().collect();
        let output = self.run_raw(dir, &args)?;
        if output.success() {
            Ok(output)
        } else {
            Err(GitError::CommandFailed {
                command: subcommand(&args),
                message: output.stderr,
            })
        }
    }
}

/// The git subcommand of `args` (the first argument), for error messages.
pub(crate) fn subcommand<S: AsRef<OsStr>>(args: &[S]) -> String {
    args.first()
        .map(|arg| arg.as_ref().to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_executable_is_reported_as_git_not_found() {
        let runner = GitRunner::new(PathBuf::from("cherry-git-no-such-git-binary"));
        let error = runner.run(Path::new("."), ["status"]).unwrap_err();
        assert!(matches!(error, GitError::GitNotFound));
    }

    #[test]
    fn subcommand_is_the_first_argument() {
        assert_eq!(subcommand(&["log", "-z"]), "log");
        assert_eq!(subcommand::<&str>(&[]), "");
    }
}
