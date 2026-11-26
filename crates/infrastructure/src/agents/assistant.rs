//! Runs AI agent command-line tools non-interactively to answer terminal
//! assist requests (see ADR 0012).
//!
//! Safety rules:
//! - The prompt goes to the agent on standard input whenever the agent
//!   reads it there. Agents that only take it as an argument get it as one
//!   argument through `std::process::Command`, which quotes it (and refuses
//!   arguments it cannot pass safely to Windows `.cmd`/`.bat` launchers);
//!   it never goes through a shell.
//! - Without file access the agent runs in a new, empty folder, so it
//!   cannot see the repository even if its tools cannot be turned off.
//! - Agents whose tools can be limited get only read-only tools (or none).
//!
//! Thread ownership: [`CliTerminalAssistant::ask`] blocks its caller (a
//! worker thread). Per call it starts `agent-stdin`, `agent-stdout`, and
//! `agent-stderr` threads, which end when the agent exits or is killed.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cherry_git_application::{
    AgentActivity, AgentError, AgentQuestion, AgentSandbox, CancellationToken, TerminalAssistant,
    ToolAccess,
};
use cherry_git_domain::AiAgent;

use super::program_name;
use super::stream;
use crate::platform;

/// Most bytes of an agent's output kept.
const MAX_OUTPUT_BYTES: usize = 256 * 1024;

/// How often a running agent is checked for exit, cancellation, and the
/// time limit.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Longest error summary shown to the user.
const MAX_ERROR_CHARS: usize = 200;

/// Short instruction given as the argument of agents that read the main
/// prompt from standard input but need a non-empty prompt argument.
const STDIN_POINTER: &str = "Follow the instructions given on standard input.";

/// Read-only git commands Claude may run with [`ToolAccess::ReadOnlyGit`]
/// (as `Bash(<prefix>:*)` permission rules).
const READ_ONLY_GIT_COMMANDS: [&str; 13] = [
    "git log",
    "git show",
    "git diff",
    "git status",
    "git branch",
    "git blame",
    "git rev-parse",
    "git ls-files",
    "git rev-list",
    "git shortlog",
    "git describe",
    "git merge-base",
    "git cat-file",
];

/// How an agent reports its answer on standard output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    /// The answer as text.
    Text,
    /// Claude's JSON event stream.
    ClaudeStream,
    /// Codex's JSON event stream (the answer goes to the answer file).
    CodexStream,
}

/// How an agent is started for one question.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Invocation {
    /// Arguments after the program name.
    arguments: Vec<OsString>,
    /// Whether the prompt is written to standard input.
    prompt_on_stdin: bool,
    /// File the agent writes its final answer to, instead of standard
    /// output.
    answer_file: Option<PathBuf>,
    /// What standard output holds.
    format: OutputFormat,
}

/// How far each agent's tools can be restricted headless.
fn agent_sandbox(agent: AiAgent) -> AgentSandbox {
    match agent {
        AiAgent::Claude | AiAgent::Codex | AiAgent::Gemini | AiAgent::Qwen | AiAgent::Copilot => {
            AgentSandbox::ReadOnly
        }
        AiAgent::OpenCode
        | AiAgent::Amp
        | AiAgent::Crush
        | AiAgent::Hermes
        | AiAgent::Kimi
        | AiAgent::Cline => AgentSandbox::Unrestricted,
    }
}

/// The arguments that ask `agent` `prompt` headless with `access`.
/// `scratch` is a private folder for files the agent writes. With `stream`,
/// agents that can report their progress as JSON events do.
fn invocation(
    agent: AiAgent,
    access: ToolAccess,
    prompt: &str,
    scratch: &Path,
    stream: bool,
) -> Invocation {
    let mut arguments: Vec<OsString> = Vec::new();
    let mut prompt_on_stdin = true;
    let mut answer_file = None;
    let mut format = OutputFormat::Text;
    match agent {
        AiAgent::Claude => {
            // `-p` reads the prompt from standard input when none is given.
            push(&mut arguments, "-p");
            push(&mut arguments, "--output-format");
            if stream {
                push(&mut arguments, "stream-json");
                push(&mut arguments, "--verbose");
                format = OutputFormat::ClaudeStream;
            } else {
                push(&mut arguments, "text");
            }
            for argument in ["--no-session-persistence", "--strict-mcp-config", "--tools"] {
                push(&mut arguments, argument);
            }
            push(
                &mut arguments,
                match access {
                    ToolAccess::None => "",
                    ToolAccess::ReadOnly => "Read,Grep,Glob",
                    ToolAccess::ReadOnlyGit => "Read,Grep,Glob,Bash",
                },
            );
            if access == ToolAccess::ReadOnlyGit {
                // Shell commands outside the allowed read-only git
                // commands are refused without asking, whatever the
                // user's own permission settings say.
                push(&mut arguments, "--permission-mode");
                push(&mut arguments, "dontAsk");
                push(&mut arguments, "--allowedTools");
                for command in READ_ONLY_GIT_COMMANDS {
                    arguments.push(format!("Bash({command}:*)").into());
                }
            }
        }
        AiAgent::Codex => {
            let file = scratch.join("answer.txt");
            for argument in [
                "exec",
                "--sandbox",
                "read-only",
                "--skip-git-repo-check",
                "--ephemeral",
                "--color",
                "never",
                "--output-last-message",
            ] {
                push(&mut arguments, argument);
            }
            if stream {
                push(&mut arguments, "--json");
                format = OutputFormat::CodexStream;
            }
            arguments.push(file.clone().into_os_string());
            // `-` reads the prompt from standard input.
            arguments.push("-".into());
            answer_file = Some(file);
        }
        AiAgent::Gemini | AiAgent::Qwen => {
            // The `-p` text is appended to the prompt read from standard
            // input; plan mode is read-only.
            for argument in ["--approval-mode", "plan", "-p", STDIN_POINTER] {
                push(&mut arguments, argument);
            }
        }
        AiAgent::Copilot => {
            for argument in [
                "--silent",
                "--no-custom-instructions",
                "--deny-tool=shell",
                "--deny-tool=write",
                "-p",
            ] {
                push(&mut arguments, argument);
            }
            arguments.push(prompt.into());
            prompt_on_stdin = false;
        }
        AiAgent::OpenCode => {
            push(&mut arguments, "run");
            arguments.push(prompt.into());
            prompt_on_stdin = false;
        }
        AiAgent::Amp => push(&mut arguments, "-x"),
        AiAgent::Crush => push(&mut arguments, "run"),
        AiAgent::Hermes => {
            push(&mut arguments, "chat");
            push(&mut arguments, "-q");
            arguments.push(prompt.into());
            prompt_on_stdin = false;
        }
        AiAgent::Kimi => {
            for argument in ["--output-format", "text", "-p"] {
                push(&mut arguments, argument);
            }
            arguments.push(prompt.into());
            prompt_on_stdin = false;
        }
        AiAgent::Cline => {
            // Plan mode, headless (standard input is a pipe).
            push(&mut arguments, "--plan");
            arguments.push(prompt.into());
            prompt_on_stdin = false;
        }
    }
    Invocation {
        arguments,
        prompt_on_stdin,
        answer_file,
        format,
    }
}

fn push(arguments: &mut Vec<OsString>, argument: &str) {
    arguments.push(OsString::from(argument));
}

/// Answers terminal assist requests with the agent's command-line program,
/// found like [`super::CliAgentDetector`] finds it.
#[derive(Debug, Clone, Default)]
pub struct CliTerminalAssistant {
    /// Fixed program directories (tests); `None`: the system's.
    directories: Option<Vec<PathBuf>>,
}

impl CliTerminalAssistant {
    /// Looks for agents in the user's program directories (see
    /// [`platform::program_search_directories`]).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Looks for agents only in `directories`.
    #[must_use]
    pub fn with_directories(directories: Vec<PathBuf>) -> Self {
        Self {
            directories: Some(directories),
        }
    }

    fn directories(&self) -> Vec<PathBuf> {
        self.directories
            .clone()
            .unwrap_or_else(platform::program_search_directories)
    }
}

impl TerminalAssistant for CliTerminalAssistant {
    fn sandbox(&self, agent: AiAgent) -> AgentSandbox {
        agent_sandbox(agent)
    }

    fn ask(
        &self,
        question: &AgentQuestion<'_>,
        cancel: &CancellationToken,
    ) -> Result<String, AgentError> {
        self.ask_agent(question, cancel, None)
    }

    fn ask_with_progress(
        &self,
        question: &AgentQuestion<'_>,
        cancel: &CancellationToken,
        progress: &dyn Fn(AgentActivity),
    ) -> Result<String, AgentError> {
        self.ask_agent(question, cancel, Some(progress))
    }
}

impl CliTerminalAssistant {
    fn ask_agent(
        &self,
        question: &AgentQuestion<'_>,
        cancel: &CancellationToken,
        progress: Option<&dyn Fn(AgentActivity)>,
    ) -> Result<String, AgentError> {
        let directories = self.directories();
        let program = platform::find_executable(&directories, program_name(question.agent))
            .ok_or(AgentError::NotInstalled)?;
        let scratch = ScratchFolder::create().map_err(AgentError::Io)?;
        // Read access may only be used by agents that can be limited to it.
        let access = match agent_sandbox(question.agent) {
            AgentSandbox::ReadOnly => question.access,
            AgentSandbox::Unrestricted => ToolAccess::None,
        };
        let working_directory = if access.reads_repository() {
            question.working_directory.to_owned()
        } else {
            scratch.workspace()
        };
        let invocation = invocation(
            question.agent,
            access,
            question.prompt,
            scratch.path(),
            progress.is_some(),
        );
        let mut command = Command::new(&program);
        command
            .args(&invocation.arguments)
            .current_dir(&working_directory)
            .env("NO_COLOR", "1")
            .env("TERM", "dumb");
        // Agents built on Node.js need `node` on the PATH, which apps
        // started from the desktop do not have.
        if let Ok(path) = std::env::join_paths(&directories) {
            command.env("PATH", path);
        }
        let stdin = invocation.prompt_on_stdin.then_some(question.prompt);
        tracing::info!(agent = ?question.agent, ?access, "asking the AI agent");
        let on_line = |line: &str| {
            let activity = match invocation.format {
                OutputFormat::Text => None,
                OutputFormat::ClaudeStream => stream::claude_activity(line),
                OutputFormat::CodexStream => stream::codex_activity(line),
            };
            if let (Some(activity), Some(progress)) = (activity, progress) {
                progress(activity);
            }
        };
        let follow = (invocation.format != OutputFormat::Text).then_some(&on_line as &dyn Fn(&str));
        let output = run(command, stdin, question.timeout, cancel, follow)?;
        if !output.status.success() {
            let summary = error_summary(&output.stderr, &output.stdout);
            tracing::warn!(agent = ?question.agent, status = %output.status, %summary, "AI agent failed");
            return Err(AgentError::Failed(summary));
        }
        let answer = match &invocation.answer_file {
            Some(file) => std::fs::read(file).unwrap_or(output.stdout),
            None => output.stdout,
        };
        let answer = String::from_utf8_lossy(&answer);
        let answer = match invocation.format {
            OutputFormat::ClaudeStream => stream::claude_answer(&answer).unwrap_or_default(),
            OutputFormat::Text | OutputFormat::CodexStream => answer.into_owned(),
        };
        Ok(strip_ansi(&answer))
    }
}

/// A new, private, empty folder in the temporary directory, deleted when
/// dropped. Holds `workspace/` (the agent's working directory without file
/// access) and files the agent writes.
struct ScratchFolder(PathBuf);

impl ScratchFolder {
    fn create() -> io::Result<Self> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let base = std::env::temp_dir();
        loop {
            let mut suffix = [0u8; 8];
            getrandom::fill(&mut suffix).map_err(|error| io::Error::other(error.to_string()))?;
            let name = format!(
                "cherry-git-assist-{}-{}-{:016x}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed),
                u64::from_le_bytes(suffix)
            );
            let path = base.join(name);
            // `create_dir` fails if the path exists, so it is ours alone.
            match std::fs::create_dir(&path) {
                Ok(()) => {
                    std::fs::create_dir(path.join("workspace"))?;
                    return Ok(Self(path));
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn workspace(&self) -> PathBuf {
        self.0.join("workspace")
    }
}

impl Drop for ScratchFolder {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            tracing::debug!(%error, "could not remove the agent's scratch folder");
        }
    }
}

/// What a finished agent printed.
struct Output {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Runs `command`, writing `stdin` (then closing it), until it exits,
/// `timeout` passes, or `cancel` is triggered (then it is killed). With
/// `follow`, each line of standard output is passed to it (on this thread)
/// as it arrives.
fn run(
    mut command: Command,
    stdin: Option<&str>,
    timeout: Duration,
    cancel: &CancellationToken,
    follow: Option<&dyn Fn(&str)>,
) -> Result<Output, AgentError> {
    command
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => AgentError::NotInstalled,
        _ => AgentError::Io(error),
    })?;
    let writer = match (stdin, child.stdin.take()) {
        (Some(text), Some(mut pipe)) => {
            let text = text.to_owned();
            Some(spawn_named("agent-stdin", move || {
                // An agent that exits without reading closes the pipe.
                let _ = pipe.write_all(text.as_bytes());
            }))
        }
        _ => None,
    };
    let (line_sender, lines) = if follow.is_some() {
        let (sender, receiver) = mpsc::channel();
        (Some(sender), Some(receiver))
    } else {
        (None, None)
    };
    let stdout = child
        .stdout
        .take()
        .map(|pipe| read_capped("agent-stdout", pipe, line_sender));
    let stderr = child
        .stderr
        .take()
        .map(|pipe| read_capped("agent-stderr", pipe, None));
    let deliver = |lines: &Option<Receiver<String>>| {
        if let (Some(lines), Some(follow)) = (lines, follow) {
            for line in lines.try_iter() {
                follow(&line);
            }
        }
    };

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait().map_err(AgentError::Io)? {
            Some(status) => break status,
            None if cancel.is_cancelled() => {
                stop(&mut child);
                return Err(AgentError::Cancelled);
            }
            None if Instant::now() >= deadline => {
                stop(&mut child);
                return Err(AgentError::TimedOut);
            }
            None => {
                deliver(&lines);
                thread::sleep(POLL_INTERVAL);
            }
        }
    };
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    let stdout = join_output(stdout);
    deliver(&lines);
    Ok(Output {
        status,
        stdout,
        stderr: join_output(stderr),
    })
}

fn stop(child: &mut Child) {
    if let Err(error) = child.kill() {
        tracing::debug!(%error, "could not stop the AI agent");
    }
    let _ = child.wait();
}

fn spawn_named(name: &str, work: impl FnOnce() + Send + 'static) -> JoinHandle<()> {
    match thread::Builder::new().name(name.into()).spawn(work) {
        Ok(handle) => handle,
        Err(error) => {
            tracing::warn!(%error, "could not start an agent I/O thread");
            // A finished thread stands in; the pipe is dropped unread.
            thread::spawn(|| {})
        }
    }
}

/// Reads `pipe` to the end on a thread, keeping at most
/// [`MAX_OUTPUT_BYTES`]. With `lines`, each complete line is also sent
/// there as it arrives.
fn read_capped(
    name: &str,
    mut pipe: impl Read + Send + 'static,
    lines: Option<Sender<String>>,
) -> JoinHandle<Vec<u8>> {
    let reader = move || {
        let mut kept = Vec::new();
        let mut pending: Vec<u8> = Vec::new();
        let mut buffer = [0u8; 8192];
        loop {
            match pipe.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(read) => {
                    let room = MAX_OUTPUT_BYTES.saturating_sub(kept.len());
                    kept.extend_from_slice(&buffer[..read.min(room)]);
                    if let Some(lines) = &lines {
                        pending.extend_from_slice(&buffer[..read]);
                        while let Some(end) = pending.iter().position(|&byte| byte == b'\n') {
                            let line: Vec<u8> = pending.drain(..=end).collect();
                            let _ =
                                lines.send(String::from_utf8_lossy(&line).trim_end().to_owned());
                        }
                    }
                }
            }
        }
        if let Some(lines) = &lines
            && !pending.is_empty()
        {
            let _ = lines.send(String::from_utf8_lossy(&pending).trim_end().to_owned());
        }
        kept
    };
    match thread::Builder::new().name(name.into()).spawn(reader) {
        Ok(handle) => handle,
        Err(error) => {
            tracing::warn!(%error, "could not start an agent output thread");
            thread::spawn(Vec::new)
        }
    }
}

fn join_output(handle: Option<JoinHandle<Vec<u8>>>) -> Vec<u8> {
    handle
        .and_then(|handle| handle.join().ok())
        .unwrap_or_default()
}

/// The last non-blank line of `stderr` (or `stdout`), shortened.
fn error_summary(stderr: &[u8], stdout: &[u8]) -> String {
    let pick = |bytes: &[u8]| {
        strip_ansi(&String::from_utf8_lossy(bytes))
            .lines()
            .rev()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(str::to_owned)
    };
    let line = pick(stderr).or_else(|| pick(stdout)).unwrap_or_default();
    let mut summary: String = line.chars().take(MAX_ERROR_CHARS).collect();
    if line.chars().count() > MAX_ERROR_CHARS {
        summary.push('…');
    }
    summary
}

/// `text` without ANSI escape sequences (colors, cursor movement).
fn strip_ansi(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        if character != '\u{1b}' {
            output.push(character);
            continue;
        }
        match chars.next() {
            // CSI: parameters then a final byte in @..~.
            Some('[') => {
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            // OSC: up to BEL or ESC \.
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

/// The program arguments as text (for tests and logs).
#[cfg(test)]
fn argument_strings(arguments: &[OsString]) -> Vec<String> {
    arguments
        .iter()
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROMPT: &str = "Request: list branches";

    fn arguments(agent: AiAgent, access: ToolAccess) -> (Vec<String>, bool) {
        let invocation = invocation(agent, access, PROMPT, Path::new("/scratch"), false);
        (
            argument_strings(&invocation.arguments),
            invocation.prompt_on_stdin,
        )
    }

    #[test]
    fn claude_gets_the_prompt_on_stdin_with_limited_tools() {
        let (none, on_stdin) = arguments(AiAgent::Claude, ToolAccess::None);
        assert!(on_stdin);
        assert_eq!(none[0], "-p");
        assert_eq!(none.last().unwrap(), "");
        assert!(none.contains(&"--strict-mcp-config".to_owned()));
        let (read, _) = arguments(AiAgent::Claude, ToolAccess::ReadOnly);
        assert_eq!(read.last().unwrap(), "Read,Grep,Glob");
        assert!(!none.iter().any(|argument| argument.contains(PROMPT)));
    }

    #[test]
    fn claude_reads_git_only_through_allowed_commands() {
        let (git, _) = arguments(AiAgent::Claude, ToolAccess::ReadOnlyGit);
        let tools = git
            .iter()
            .position(|argument| argument == "--tools")
            .unwrap();
        assert_eq!(git[tools + 1], "Read,Grep,Glob,Bash");
        let mode = git
            .iter()
            .position(|argument| argument == "--permission-mode")
            .unwrap();
        assert_eq!(git[mode + 1], "dontAsk");
        assert!(git.contains(&"Bash(git log:*)".to_owned()));
        assert!(git.contains(&"Bash(git show:*)".to_owned()));
        assert!(!git.iter().any(|argument| argument.contains("Bash(rm")));
        let (read, _) = arguments(AiAgent::Claude, ToolAccess::ReadOnly);
        assert!(!read.contains(&"--allowedTools".to_owned()));
    }

    #[test]
    fn streaming_changes_only_the_output_format() {
        let claude = invocation(
            AiAgent::Claude,
            ToolAccess::None,
            PROMPT,
            Path::new("/scratch"),
            true,
        );
        let arguments = argument_strings(&claude.arguments);
        assert_eq!(
            arguments[..4],
            ["-p", "--output-format", "stream-json", "--verbose"]
        );
        assert_eq!(claude.format, OutputFormat::ClaudeStream);
        let codex = invocation(
            AiAgent::Codex,
            ToolAccess::ReadOnlyGit,
            PROMPT,
            Path::new("/scratch"),
            true,
        );
        assert!(argument_strings(&codex.arguments).contains(&"--json".to_owned()));
        assert_eq!(codex.format, OutputFormat::CodexStream);
        let gemini = invocation(
            AiAgent::Gemini,
            ToolAccess::ReadOnlyGit,
            PROMPT,
            Path::new("/scratch"),
            true,
        );
        assert_eq!(gemini.format, OutputFormat::Text);
    }

    #[test]
    fn codex_runs_read_only_and_writes_its_answer_to_a_file() {
        let invocation = invocation(
            AiAgent::Codex,
            ToolAccess::ReadOnly,
            PROMPT,
            Path::new("/scratch"),
            false,
        );
        let arguments = argument_strings(&invocation.arguments);
        assert_eq!(arguments[..3], ["exec", "--sandbox", "read-only"]);
        assert_eq!(arguments.last().unwrap(), "-");
        assert_eq!(
            invocation.answer_file,
            Some(Path::new("/scratch").join("answer.txt"))
        );
        assert!(invocation.prompt_on_stdin);
    }

    #[test]
    fn gemini_and_qwen_use_plan_mode_with_the_prompt_on_stdin() {
        for agent in [AiAgent::Gemini, AiAgent::Qwen] {
            let (arguments, on_stdin) = arguments(agent, ToolAccess::None);
            assert!(on_stdin);
            assert_eq!(arguments, ["--approval-mode", "plan", "-p", STDIN_POINTER]);
        }
    }

    #[test]
    fn argument_prompt_agents_get_the_prompt_as_one_argument() {
        for agent in [
            AiAgent::Copilot,
            AiAgent::OpenCode,
            AiAgent::Hermes,
            AiAgent::Kimi,
            AiAgent::Cline,
        ] {
            let (arguments, on_stdin) = arguments(agent, ToolAccess::None);
            assert!(!on_stdin, "{agent:?}");
            assert_eq!(arguments.last().unwrap(), PROMPT, "{agent:?}");
        }
        let (copilot, _) = arguments(AiAgent::Copilot, ToolAccess::ReadOnly);
        assert!(copilot.contains(&"--deny-tool=shell".to_owned()));
        assert!(copilot.contains(&"--deny-tool=write".to_owned()));
    }

    #[test]
    fn stdin_prompt_agents_get_no_prompt_argument() {
        for agent in [AiAgent::Amp, AiAgent::Crush] {
            let (arguments, on_stdin) = arguments(agent, ToolAccess::None);
            assert!(on_stdin);
            assert!(!arguments.iter().any(|argument| argument == PROMPT));
        }
    }

    #[test]
    fn only_restrictable_agents_are_read_only() {
        for agent in AiAgent::ALL {
            let expected = matches!(
                agent,
                AiAgent::Claude
                    | AiAgent::Codex
                    | AiAgent::Gemini
                    | AiAgent::Qwen
                    | AiAgent::Copilot
            );
            assert_eq!(
                CliTerminalAssistant::new().sandbox(agent) == AgentSandbox::ReadOnly,
                expected,
                "{agent:?}"
            );
        }
    }

    #[test]
    fn ansi_sequences_are_removed() {
        assert_eq!(
            strip_ansi("\u{1b}[1;32mCOMMAND:\u{1b}[0m ls"),
            "COMMAND: ls"
        );
        assert_eq!(strip_ansi("a\u{1b}]0;title\u{7}b"), "ab");
        assert_eq!(strip_ansi("a\u{1b}]8;;x\u{1b}\\b"), "ab");
        assert_eq!(strip_ansi("plain"), "plain");
    }

    #[test]
    fn error_summaries_use_the_last_line_and_are_short() {
        assert_eq!(error_summary(b"first\nlast error\n\n", b""), "last error");
        assert_eq!(error_summary(b"", b"from stdout\n"), "from stdout");
        assert_eq!(error_summary(b"", b""), "");
        let long = "x".repeat(300);
        let summary = error_summary(long.as_bytes(), b"");
        assert_eq!(summary.chars().count(), MAX_ERROR_CHARS + 1);
        assert!(summary.ends_with('…'));
    }

    #[test]
    fn scratch_folders_are_unique_and_removed() {
        let first = ScratchFolder::create().unwrap();
        let second = ScratchFolder::create().unwrap();
        assert_ne!(first.path(), second.path());
        assert!(first.workspace().is_dir());
        let path = first.path().to_owned();
        drop(first);
        assert!(!path.exists());
    }

    #[cfg(unix)]
    mod processes {
        use std::os::unix::fs::PermissionsExt;

        use super::*;

        /// Installs a fake agent program `name` running `script` (sh).
        fn install(directory: &Path, name: &str, script: &str) {
            let path = directory.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        fn ask(
            directory: &Path,
            agent: AiAgent,
            access: ToolAccess,
            repository: &Path,
            timeout: Duration,
            cancel: &CancellationToken,
        ) -> Result<String, AgentError> {
            // System folders too: the fake agents use standard tools.
            CliTerminalAssistant::with_directories(vec![
                directory.to_owned(),
                "/bin".into(),
                "/usr/bin".into(),
            ])
            .ask(
                &AgentQuestion {
                    agent,
                    prompt: PROMPT,
                    access,
                    working_directory: repository,
                    timeout,
                },
                cancel,
            )
        }

        #[test]
        fn claude_streams_progress_and_answers_with_the_result_event() {
            let programs = tempfile::tempdir().unwrap();
            let repository = tempfile::tempdir().unwrap();
            install(
                programs.path(),
                "claude",
                r#"cat >/dev/null
echo '{"type":"system","subtype":"init"}'
echo '{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"git log -3"}}]}}'
printf '%s' '{"type":"result","result":"TEXT: done"}'"#,
            );
            let activities = std::sync::Mutex::new(Vec::new());
            let answer = CliTerminalAssistant::with_directories(vec![
                programs.path().to_owned(),
                "/bin".into(),
                "/usr/bin".into(),
            ])
            .ask_with_progress(
                &AgentQuestion {
                    agent: AiAgent::Claude,
                    prompt: PROMPT,
                    access: ToolAccess::ReadOnlyGit,
                    working_directory: repository.path(),
                    timeout: Duration::from_secs(10),
                },
                &CancellationToken::new(),
                &|activity| activities.lock().unwrap().push(activity),
            )
            .unwrap();
            assert_eq!(answer, "TEXT: done");
            assert_eq!(
                activities.into_inner().unwrap(),
                [AgentActivity::Running("git log -3".into())]
            );
        }

        #[test]
        fn the_prompt_goes_to_stdin_and_the_answer_comes_from_stdout() {
            let programs = tempfile::tempdir().unwrap();
            let repository = tempfile::tempdir().unwrap();
            install(
                programs.path(),
                "claude",
                r#"printf 'COMMAND: \033[1m%s\033[0m\n' "$(cat)"; echo "DIR: $(pwd)""#,
            );
            let answer = ask(
                programs.path(),
                AiAgent::Claude,
                ToolAccess::ReadOnly,
                repository.path(),
                Duration::from_secs(10),
                &CancellationToken::new(),
            )
            .unwrap();
            assert!(
                answer.starts_with(&format!("COMMAND: {PROMPT}\n")),
                "{answer}"
            );
            let canonical = repository.path().canonicalize().unwrap();
            assert!(
                answer.contains(&canonical.display().to_string()),
                "{answer}"
            );
        }

        #[test]
        fn without_access_the_agent_runs_in_an_empty_folder() {
            let programs = tempfile::tempdir().unwrap();
            let repository = tempfile::tempdir().unwrap();
            std::fs::write(repository.path().join("secret.txt"), "x").unwrap();
            install(programs.path(), "amp", "cat >/dev/null; pwd; ls -A | wc -l");
            // Unrestricted agents never get access, even when asked.
            let answer = ask(
                programs.path(),
                AiAgent::Amp,
                ToolAccess::ReadOnly,
                repository.path(),
                Duration::from_secs(10),
                &CancellationToken::new(),
            )
            .unwrap();
            assert!(answer.contains("cherry-git-assist-"), "{answer}");
            assert!(answer.trim_end().ends_with('0'), "{answer}");
        }

        #[test]
        fn codex_answers_come_from_its_answer_file() {
            let programs = tempfile::tempdir().unwrap();
            install(
                programs.path(),
                "codex",
                r#"cat >/dev/null; echo progress; while [ "$1" != "--output-last-message" ]; do shift; done; echo "INFO: from file" > "$2""#,
            );
            let answer = ask(
                programs.path(),
                AiAgent::Codex,
                ToolAccess::None,
                Path::new("/"),
                Duration::from_secs(10),
                &CancellationToken::new(),
            )
            .unwrap();
            assert_eq!(answer, "INFO: from file\n");
        }

        #[test]
        fn argument_prompts_arrive_as_one_argument() {
            let programs = tempfile::tempdir().unwrap();
            install(
                programs.path(),
                "kimi",
                r#"for last; do :; done; echo "$last""#,
            );
            let answer = ask(
                programs.path(),
                AiAgent::Kimi,
                ToolAccess::None,
                Path::new("/"),
                Duration::from_secs(10),
                &CancellationToken::new(),
            )
            .unwrap();
            assert_eq!(answer, format!("{PROMPT}\n"));
        }

        #[test]
        fn failures_report_the_last_error_line() {
            let programs = tempfile::tempdir().unwrap();
            install(
                programs.path(),
                "gemini",
                "cat >/dev/null; echo 'not logged in' >&2; exit 2",
            );
            let error = ask(
                programs.path(),
                AiAgent::Gemini,
                ToolAccess::None,
                Path::new("/"),
                Duration::from_secs(10),
                &CancellationToken::new(),
            )
            .unwrap_err();
            assert!(matches!(error, AgentError::Failed(ref message) if message == "not logged in"));
        }

        #[test]
        fn missing_agents_are_not_installed() {
            let programs = tempfile::tempdir().unwrap();
            let error = ask(
                programs.path(),
                AiAgent::Claude,
                ToolAccess::None,
                Path::new("/"),
                Duration::from_secs(10),
                &CancellationToken::new(),
            )
            .unwrap_err();
            assert!(matches!(error, AgentError::NotInstalled));
        }

        #[test]
        fn slow_agents_time_out() {
            let programs = tempfile::tempdir().unwrap();
            install(programs.path(), "qwen", "exec sleep 30");
            let started = Instant::now();
            let error = ask(
                programs.path(),
                AiAgent::Qwen,
                ToolAccess::None,
                Path::new("/"),
                Duration::from_millis(200),
                &CancellationToken::new(),
            )
            .unwrap_err();
            assert!(matches!(error, AgentError::TimedOut));
            assert!(started.elapsed() < Duration::from_secs(10));
        }

        #[test]
        fn cancelled_requests_stop_the_agent() {
            let programs = tempfile::tempdir().unwrap();
            install(programs.path(), "crush", "exec sleep 30");
            let cancel = CancellationToken::new();
            cancel.cancel();
            let error = ask(
                programs.path(),
                AiAgent::Crush,
                ToolAccess::None,
                Path::new("/"),
                Duration::from_secs(30),
                &cancel,
            )
            .unwrap_err();
            assert!(matches!(error, AgentError::Cancelled));
        }
    }
}
