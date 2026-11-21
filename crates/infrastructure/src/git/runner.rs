//! Runs the git executable.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Instant;

use cherry_git_application::{GitActivityObserver, GitCommandRecord, GitError};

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
///
/// Each command is reported to the optional activity observer.
#[derive(Clone)]
pub(crate) struct GitRunner {
    program: PathBuf,
    activity: Option<Arc<dyn GitActivityObserver>>,
}

impl std::fmt::Debug for GitRunner {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("GitRunner")
            .field("program", &self.program)
            .field("activity", &self.activity.is_some())
            .finish()
    }
}

/// Most characters of error output kept in an activity record.
const MAX_RECORDED_ERROR_CHARS: usize = 2_000;

impl GitRunner {
    pub fn new(program: PathBuf) -> Self {
        Self {
            program,
            activity: None,
        }
    }

    /// Reports every command run from now on to `observer`.
    pub fn set_activity_observer(&mut self, observer: Arc<dyn GitActivityObserver>) {
        self.activity = Some(observer);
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
        let args: Vec<S> = args.into_iter().collect();
        let started = Instant::now();
        let result = self.spawn(dir, &args);
        if let Some(activity) = &self.activity {
            let (exit_code, error_output) = match &result {
                Ok(output) => (output.code, output.stderr.clone()),
                Err(error) => (None, error.to_string()),
            };
            activity.record(GitCommandRecord {
                arguments: args
                    .iter()
                    .map(|arg| arg.as_ref().to_string_lossy().into_owned())
                    .collect(),
                exit_code,
                duration: started.elapsed(),
                error_output: error_output
                    .chars()
                    .take(MAX_RECORDED_ERROR_CHARS)
                    .collect(),
            });
        }
        result
    }

    fn spawn<S: AsRef<OsStr>>(&self, dir: &Path, args: &[S]) -> Result<GitOutput, GitError> {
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

    #[derive(Default)]
    struct Recorder(std::sync::Mutex<Vec<GitCommandRecord>>);

    impl GitActivityObserver for Recorder {
        fn record(&self, record: GitCommandRecord) {
            self.0.lock().unwrap().push(record);
        }
    }

    #[test]
    fn commands_are_reported_with_their_arguments_and_exit_code() {
        let recorder = Arc::new(Recorder::default());
        let mut runner = GitRunner::new(PathBuf::from("git"));
        runner.set_activity_observer(recorder.clone());
        let directory = tempfile::tempdir().unwrap();
        let output = runner
            .run_raw(directory.path(), ["rev-parse", "--show-toplevel"])
            .unwrap();
        let records = recorder.0.lock().unwrap();
        assert_eq!(records.len(), 1);
        // Internal options (`-C`, `-c ...`) are not part of the record.
        assert_eq!(records[0].arguments, ["rev-parse", "--show-toplevel"]);
        assert_eq!(records[0].exit_code, output.code);
        assert!(!records[0].succeeded(), "temp dir is not a repository");
        assert!(!records[0].error_output.is_empty());
    }

    #[test]
    fn failures_to_start_git_are_reported() {
        let recorder = Arc::new(Recorder::default());
        let mut runner = GitRunner::new(PathBuf::from("cherry-git-no-such-git-binary"));
        runner.set_activity_observer(recorder.clone());
        assert!(runner.run(Path::new("."), ["status"]).is_err());
        let records = recorder.0.lock().unwrap();
        assert_eq!(records[0].exit_code, None);
        assert_eq!(records[0].error_output, GitError::GitNotFound.to_string());
        assert!(format!("{runner:?}").contains("activity: true"));
    }

    #[test]
    fn subcommand_is_the_first_argument() {
        assert_eq!(subcommand(&["log", "-z"]), "log");
        assert_eq!(subcommand::<&str>(&[]), "");
    }
}
