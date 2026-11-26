//! Runs command lines the user approved in the agent chat, in the
//! background, through the user's shell.
//!
//! The command gets no terminal and no input. Prompts are turned off
//! (`GIT_TERMINAL_PROMPT=0`), editors accept their file unchanged
//! (`GIT_EDITOR=true`), pagers print straight through, and git and ssh ask
//! for credentials through the app's askpass helper when one runs.
//!
//! Thread ownership: [`ShellCommandRunner::run`] blocks its caller (a
//! worker thread). Per call it starts `command-stdout` and
//! `command-stderr` reader threads, which end with the command.

use std::ffi::OsString;
use std::io::{self, Read};
use std::path::Path;
use std::process::Stdio;
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use cherry_git_application::{CancellationToken, CommandExit, CommandRunError, CommandRunner};

use crate::askpass::AskpassEnvironment;
use crate::platform;

/// Most bytes of output kept (the end is kept).
const MAX_KEPT_BYTES: usize = 64 * 1024;

/// How often a running command is checked for exit and cancellation.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Environment that keeps commands from waiting for a terminal.
const QUIET_ENVIRONMENT: [(&str, &str); 11] = [
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_EDITOR", "true"),
    ("GIT_SEQUENCE_EDITOR", "true"),
    ("GIT_MERGE_AUTOEDIT", "no"),
    ("GIT_PAGER", "cat"),
    ("PAGER", "cat"),
    ("EDITOR", "true"),
    ("VISUAL", "true"),
    ("GH_PROMPT_DISABLED", "1"),
    ("TERM", "dumb"),
    ("NO_COLOR", "1"),
];

/// Runs commands through the user's shell (see the module documentation).
#[derive(Debug, Clone, Default)]
pub struct ShellCommandRunner {
    askpass: Option<AskpassEnvironment>,
}

impl ShellCommandRunner {
    /// A runner without in-app credential prompts.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Lets git and ssh ask for credentials through `askpass`.
    #[must_use]
    pub fn with_askpass(mut self, askpass: AskpassEnvironment) -> Self {
        self.askpass = Some(askpass);
        self
    }

    fn environment(&self) -> Vec<(&'static str, OsString)> {
        let mut environment: Vec<(&'static str, OsString)> = QUIET_ENVIRONMENT
            .iter()
            .map(|(key, value)| (*key, OsString::from(value)))
            .collect();
        if let Some(askpass) = &self.askpass {
            environment.extend(askpass.variables());
        }
        environment
    }
}

impl CommandRunner for ShellCommandRunner {
    fn run(
        &self,
        command_line: &str,
        directory: &Path,
        cancel: &CancellationToken,
        output: &dyn Fn(&str),
    ) -> Result<CommandExit, CommandRunError> {
        let mut command = platform::background_shell_command(command_line);
        command
            .current_dir(directory)
            .envs(self.environment())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        platform::isolate_process_tree(&mut command);
        let mut child = command.spawn().map_err(CommandRunError::Io)?;
        let (sender, chunks) = mpsc::channel::<String>();
        let readers: Vec<JoinHandle<()>> = [
            child
                .stdout
                .take()
                .map(|pipe| forward("command-stdout", pipe, sender.clone())),
            child
                .stderr
                .take()
                .map(|pipe| forward("command-stderr", pipe, sender.clone())),
        ]
        .into_iter()
        .flatten()
        .collect();
        drop(sender);

        let mut kept = String::new();
        let mut take = |chunk: String| {
            output(&chunk);
            kept.push_str(&chunk);
            trim_front(&mut kept, MAX_KEPT_BYTES);
        };
        let (status, stopped) = loop {
            for chunk in chunks.try_iter() {
                take(chunk);
            }
            match child.try_wait().map_err(CommandRunError::Io)? {
                Some(status) => break (Some(status), false),
                None if cancel.is_cancelled() => {
                    platform::kill_process_tree(&mut child);
                    break (None, true);
                }
                None => thread::sleep(POLL_INTERVAL),
            }
        };
        for reader in readers {
            let _ = reader.join();
        }
        for chunk in chunks.try_iter() {
            take(chunk);
        }
        Ok(CommandExit {
            exit_code: status.and_then(|status| status.code()),
            output: strip_control(&kept),
            stopped,
        })
    }
}

/// Reads `pipe` on a thread, sending its text in pieces.
fn forward(
    name: &str,
    mut pipe: impl Read + Send + 'static,
    sender: mpsc::Sender<String>,
) -> JoinHandle<()> {
    let reader = move || {
        let mut buffer = [0u8; 8192];
        // Bytes of a character split between reads.
        let mut pending: Vec<u8> = Vec::new();
        loop {
            match pipe.read(&mut buffer) {
                Ok(0) => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
                Ok(read) => {
                    pending.extend_from_slice(&buffer[..read]);
                    let valid = match std::str::from_utf8(&pending) {
                        Ok(_) => pending.len(),
                        Err(error) if error.error_len().is_none() => error.valid_up_to(),
                        Err(_) => pending.len(),
                    };
                    let bytes: Vec<u8> = pending.drain(..valid).collect();
                    if sender
                        .send(String::from_utf8_lossy(&bytes).into_owned())
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
        if !pending.is_empty() {
            let _ = sender.send(String::from_utf8_lossy(&pending).into_owned());
        }
    };
    match thread::Builder::new().name(name.into()).spawn(reader) {
        Ok(handle) => handle,
        Err(error) => {
            tracing::warn!(%error, "could not start a command output thread");
            thread::spawn(|| {})
        }
    }
}

/// Drops the start of `text` so at most `limit` bytes remain (on a
/// character boundary).
fn trim_front(text: &mut String, limit: usize) {
    if text.len() <= limit {
        return;
    }
    let mut start = text.len() - limit;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text.drain(..start);
}

/// `text` without terminal escape sequences and carriage-return redraws
/// (progress lines keep their last state).
fn strip_control(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        let last = line.rsplit('\r').next().unwrap_or(line);
        lines.push(strip_escapes(last));
    }
    lines.join("\n")
}

fn strip_escapes(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '\u{1b}' {
            output.push(character);
            continue;
        }
        match chars.next() {
            Some('[') => {
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            Some(']') => {
                while let Some(next) = chars.next() {
                    if next == '\u{7}' {
                        break;
                    }
                    if next == '\u{1b}' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_is_cleaned() {
        assert_eq!(
            strip_control("\u{1b}[32mok\u{1b}[0m\r\n10%\r50%\r100%\ndone\u{1b}]0;t\u{7}"),
            "ok\n100%\ndone"
        );
        assert_eq!(strip_escapes("a\u{1b}]8;;x\u{1b}\\b\u{1b}x"), "ab");
    }

    #[test]
    fn long_output_keeps_its_end() {
        let mut text = "é".repeat(10);
        trim_front(&mut text, 5);
        assert_eq!(text, "éé");
        let mut short = "abc".to_owned();
        trim_front(&mut short, 5);
        assert_eq!(short, "abc");
    }

    #[test]
    fn environment_quiets_prompts_and_adds_askpass() {
        let plain = ShellCommandRunner::new().environment();
        assert!(plain.contains(&("GIT_TERMINAL_PROMPT", "0".into())));
        assert!(plain.contains(&("GIT_EDITOR", "true".into())));
        let with_askpass = ShellCommandRunner::new()
            .with_askpass(AskpassEnvironment {
                program: "/app".into(),
                endpoint: "127.0.0.1:1".into(),
                token: "t".into(),
            })
            .environment();
        assert!(with_askpass.iter().any(|(key, _)| *key == "GIT_ASKPASS"));
    }

    #[cfg(unix)]
    mod processes {
        use std::sync::Mutex;
        use std::time::Instant;

        use super::*;

        fn run(command: &str, cancel: &CancellationToken) -> (CommandExit, String) {
            let directory = tempfile::tempdir().unwrap();
            let streamed = Mutex::new(String::new());
            let exit = ShellCommandRunner::new()
                .run(command, directory.path(), cancel, &|text| {
                    streamed.lock().unwrap().push_str(text);
                })
                .unwrap();
            (exit, streamed.into_inner().unwrap())
        }

        #[test]
        fn output_and_exit_code_are_reported() {
            let (exit, streamed) = run(
                "echo out; echo err >&2; echo \"editor=$GIT_EDITOR\"; exit 3",
                &CancellationToken::new(),
            );
            assert_eq!(exit.exit_code, Some(3));
            assert!(!exit.stopped);
            // Standard output and error interleave in any order.
            for line in ["out", "err", "editor=true"] {
                assert!(
                    exit.output.lines().any(|text| text == line),
                    "{}",
                    exit.output
                );
            }
            assert!(streamed.contains("out"));
        }

        #[test]
        fn commands_run_in_the_directory() {
            let directory = tempfile::tempdir().unwrap();
            let exit = ShellCommandRunner::new()
                .run("pwd", directory.path(), &CancellationToken::new(), &|_| {})
                .unwrap();
            let canonical = directory.path().canonicalize().unwrap();
            assert_eq!(exit.output.trim(), canonical.display().to_string());
            assert_eq!(exit.exit_code, Some(0));
        }

        #[test]
        fn cancelled_commands_are_stopped_with_their_children() {
            let directory = tempfile::tempdir().unwrap();
            let cancel = CancellationToken::new();
            let trigger = cancel.clone();
            let started = Instant::now();
            // Cancel as soon as the command has started.
            let exit = ShellCommandRunner::new()
                .run(
                    "echo started; sleep 30; echo never",
                    directory.path(),
                    &cancel,
                    &|_| trigger.cancel(),
                )
                .unwrap();
            assert!(exit.stopped);
            assert_eq!(exit.exit_code, None);
            assert!(started.elapsed() < Duration::from_secs(10));
            assert!(!exit.output.contains("never"));
        }
    }
}
