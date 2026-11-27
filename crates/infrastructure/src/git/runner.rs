//! Runs the git executable.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cherry_git_application::{CancellationToken, GitActivityObserver, GitCommandRecord, GitError};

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

/// How often a cancellable command checks its token.
const CANCEL_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Extra settings for one command.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct RunOptions<'a> {
    /// Environment variables added for this command.
    pub env: &'a [(&'a str, OsString)],
    /// Stops git when cancelled.
    pub cancel: Option<&'a CancellationToken>,
    /// Written to git's standard input (which is otherwise empty).
    pub input: Option<&'a [u8]>,
}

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
        self.run_raw_with(dir, args, RunOptions::default())
    }

    /// As [`Self::run_raw`], with extra environment variables and optional
    /// cancellation ([`GitError::Cancelled`] once git was stopped).
    pub fn run_raw_with<I, S>(
        &self,
        dir: &Path,
        args: I,
        options: RunOptions<'_>,
    ) -> Result<GitOutput, GitError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<S> = args.into_iter().collect();
        let started = Instant::now();
        let result = self.spawn(dir, &args, options);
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

    fn spawn<S: AsRef<OsStr>>(
        &self,
        dir: &Path,
        args: &[S],
        options: RunOptions<'_>,
    ) -> Result<GitOutput, GitError> {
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
            .stdin(if options.input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            });
        for (key, value) in options.env {
            command.env(key, value);
        }
        platform::configure_background_command(&mut command);
        let start_error = |error: io::Error| match error.kind() {
            io::ErrorKind::NotFound => GitError::GitNotFound,
            _ => GitError::Io(error),
        };
        let Some(cancel) = options.cancel else {
            let output = match options.input {
                None => command.output().map_err(start_error)?,
                Some(input) => {
                    let mut child = command
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped())
                        .spawn()
                        .map_err(start_error)?;
                    let writer = write_input(&mut child, input);
                    let output = child.wait_with_output().map_err(GitError::Io)?;
                    join_input(writer)?;
                    output
                }
            };
            return Ok(GitOutput {
                code: output.status.code(),
                stdout: output.stdout,
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            });
        };
        let child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(start_error)?;
        let mut child = child;
        let writer = options.input.map(|input| write_input(&mut child, input));
        let output = wait_cancellable(child, cancel)?;
        if let Some(writer) = writer {
            join_input(writer)?;
        }
        Ok(output)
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
        self.run_with(dir, args, RunOptions::default())
    }

    /// As [`Self::run`], with [`RunOptions`].
    pub fn run_with<I, S>(
        &self,
        dir: &Path,
        args: I,
        options: RunOptions<'_>,
    ) -> Result<GitOutput, GitError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<S> = args.into_iter().collect();
        let output = self.run_raw_with(dir, &args, options)?;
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

/// Writes `input` to the standard input of `child` on a helper thread (so
/// a large input never blocks while git's output fills its pipe), then
/// closes it so git sees the end.
fn write_input(child: &mut Child, input: &[u8]) -> std::thread::JoinHandle<io::Result<()>> {
    let stdin = child.stdin.take();
    let input = input.to_vec();
    std::thread::spawn(move || {
        use std::io::Write;
        match stdin {
            Some(mut stdin) => match stdin.write_all(&input) {
                // git may exit without reading everything (e.g. on a bad
                // argument); its exit code reports that.
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
                result => result,
            },
            None => Ok(()),
        }
    })
}

fn join_input(writer: std::thread::JoinHandle<io::Result<()>>) -> Result<(), GitError> {
    match writer.join() {
        Ok(result) => result.map_err(GitError::Io),
        Err(_) => Err(GitError::Io(io::Error::other("input writer panicked"))),
    }
}

/// Waits for `child`, reading its output on helper threads (so a full pipe
/// never blocks it), and kills it when `cancel` is cancelled.
fn wait_cancellable(mut child: Child, cancel: &CancellationToken) -> Result<GitOutput, GitError> {
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut buffer = Vec::new();
            if let Some(mut pipe) = pipe {
                // A read error leaves what was read so far.
                let _ = pipe.read_to_end(&mut buffer);
            }
            buffer
        })
    };
    let stdout = reader(
        child
            .stdout
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    );
    let stderr = reader(
        child
            .stderr
            .take()
            .map(|pipe| Box::new(pipe) as Box<dyn Read + Send>),
    );
    let status = loop {
        if cancel.is_cancelled() {
            // Killing fails only if git already exited; wait reaps it.
            let _ = child.kill();
            let _ = child.wait();
            let _ = (stdout.join(), stderr.join());
            return Err(GitError::Cancelled);
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(CANCEL_POLL_INTERVAL),
            Err(error) => {
                let _ = child.kill();
                return Err(GitError::Io(error));
            }
        }
    };
    let stdout = stdout.join().unwrap_or_default();
    let stderr = stderr.join().unwrap_or_default();
    Ok(GitOutput {
        code: status.code(),
        stdout,
        stderr: String::from_utf8_lossy(&stderr).trim().to_owned(),
    })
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
    fn extra_environment_reaches_git() {
        let runner = GitRunner::new(PathBuf::from("git"));
        let env = [("GIT_CONFIG_PARAMETERS", OsString::from("'cherry.test=yes'"))];
        let options = RunOptions {
            env: &env,
            ..RunOptions::default()
        };
        let output = runner
            .run_with(Path::new("."), ["config", "--get", "cherry.test"], options)
            .unwrap();
        assert_eq!(output.text().trim(), "yes");
    }

    #[test]
    fn cancellable_commands_return_their_output() {
        let runner = GitRunner::new(PathBuf::from("git"));
        let token = CancellationToken::new();
        let options = RunOptions {
            env: &[],
            cancel: Some(&token),
            ..RunOptions::default()
        };
        let output = runner
            .run_raw_with(Path::new("."), ["--version"], options)
            .unwrap();
        assert!(output.success());
        assert!(output.text().starts_with("git version"));
    }

    #[test]
    fn cancelled_commands_are_stopped() {
        let runner = GitRunner::new(PathBuf::from("git"));
        let token = CancellationToken::new();
        token.cancel();
        let options = RunOptions {
            env: &[],
            cancel: Some(&token),
            ..RunOptions::default()
        };
        // `git var GIT_EDITOR` would finish quickly; the token is checked
        // before waiting, so git is killed right away either way.
        let error = runner
            .run_raw_with(Path::new("."), ["--version"], options)
            .unwrap_err();
        assert!(matches!(error, GitError::Cancelled));
    }

    #[cfg(unix)]
    #[test]
    fn cancelling_stops_a_running_command() {
        let directory = tempfile::tempdir().unwrap();
        // A "git" that never finishes on its own.
        let script = directory.path().join("slow-git");
        std::fs::write(&script, "#!/bin/sh\nexec sleep 30\n").unwrap();
        let mut permissions = std::fs::metadata(&script).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(&script, permissions).unwrap();
        let runner = GitRunner::new(script);
        let token = CancellationToken::new();
        let canceller = token.clone();
        let started = Instant::now();
        let thread = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            canceller.cancel();
        });
        let options = RunOptions {
            env: &[],
            cancel: Some(&token),
            ..RunOptions::default()
        };
        let error = runner
            .run_raw_with(directory.path(), ["fetch"], options)
            .unwrap_err();
        thread.join().unwrap();
        assert!(matches!(error, GitError::Cancelled));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn input_is_written_to_standard_input() {
        let runner = GitRunner::new(PathBuf::from("git"));
        let input = b"hello\n".repeat(20_000);
        let plain = RunOptions {
            input: Some(&input),
            ..RunOptions::default()
        };
        let output = runner
            .run_with(Path::new("."), ["hash-object", "--stdin"], plain)
            .unwrap();
        let token = CancellationToken::new();
        let cancellable = RunOptions {
            input: Some(&input),
            cancel: Some(&token),
            ..RunOptions::default()
        };
        let again = runner
            .run_with(Path::new("."), ["hash-object", "--stdin"], cancellable)
            .unwrap();
        assert_eq!(output.text().trim().len(), 40);
        assert_eq!(output.text(), again.text());
    }

    #[test]
    fn subcommand_is_the_first_argument() {
        assert_eq!(subcommand(&["log", "-z"]), "log");
        assert_eq!(subcommand::<&str>(&[]), "");
    }
}
