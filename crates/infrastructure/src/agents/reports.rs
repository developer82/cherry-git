//! Progress reports from AI agents running in terminal tabs.
//!
//! Agents that support hooks ([`AgentHookSupport`]) are started with hooks
//! that run Cherry Git's own executable as `--agent-hook <event>` (see
//! [`is_report_invocation`]). That short-lived helper sends the event over
//! a loopback TCP connection to the [`AgentReportServer`] inside the
//! running app, which adds it to the [`AgentHookFeed`]. Nothing in the
//! user's agent configuration files is changed: the hooks are passed on
//! the agent's command line.
//!
//! Security: the server listens on `127.0.0.1` only, and every report must
//! carry a random 256-bit token that only agents started by the app
//! receive (in their environment). A report only changes a tab's status.
//!
//! Thread ownership: one `agent-reports` thread owns the listener and
//! handles one short report at a time.

use std::ffi::OsString;
use std::fmt;
use std::io::{self, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use cherry_git_application::{AgentHookFeed, AgentReport};
use cherry_git_domain::{AgentHookEvent, AgentHookSupport, AiAgent};

use crate::askpass::protocol::{new_token, read_frame, same_token, write_frame};

/// Command-line flag that starts the helper; the event name follows.
pub const REPORT_FLAG: &str = "--agent-hook";
/// Environment variable holding the server address (`127.0.0.1:<port>`).
pub const ENDPOINT_VARIABLE: &str = "CHERRY_GIT_AGENT_ENDPOINT";
/// Environment variable holding the report token.
pub const TOKEN_VARIABLE: &str = "CHERRY_GIT_AGENT_TOKEN";
/// Environment variable identifying the reporting session.
pub const SESSION_VARIABLE: &str = "CHERRY_GIT_AGENT_SESSION";

/// How long a helper may take to send its report, and to connect.
const REPORT_TIMEOUT: Duration = Duration::from_secs(5);

/// The event name when this process was started as the report helper
/// (`args` are the process arguments after the program name).
#[must_use]
pub fn is_report_invocation(args: &[String]) -> Option<&str> {
    match args {
        [flag, event, ..] if flag == REPORT_FLAG => Some(event),
        _ => None,
    }
}

/// What an agent's environment and hooks need to report to the app.
#[derive(Clone, PartialEq, Eq)]
pub struct AgentReportEnvironment {
    /// The helper: the app's own executable.
    pub program: PathBuf,
    /// Server address.
    pub endpoint: String,
    /// Report token.
    pub token: String,
}

impl fmt::Debug for AgentReportEnvironment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AgentReportEnvironment")
            .field("program", &self.program)
            .field("endpoint", &self.endpoint)
            .field("token", &"<hidden>")
            .finish()
    }
}

impl AgentReportEnvironment {
    /// Environment variables for an agent session reporting as
    /// `report_id`.
    #[must_use]
    pub fn variables(&self, report_id: u64) -> Vec<(&'static str, OsString)> {
        vec![
            (ENDPOINT_VARIABLE, self.endpoint.clone().into()),
            (TOKEN_VARIABLE, self.token.clone().into()),
            (SESSION_VARIABLE, report_id.to_string().into()),
        ]
    }

    /// Command-line arguments that add Cherry Git's hooks to `agent`
    /// (none for agents without hooks).
    #[must_use]
    pub fn hook_arguments(&self, agent: AiAgent) -> Vec<String> {
        match (agent, agent.hook_support()) {
            (_, AgentHookSupport::None) => Vec::new(),
            (AiAgent::Codex, _) => vec![
                "-c".to_owned(),
                format!(
                    "notify=[{},{},{}]",
                    toml_string(&self.program.to_string_lossy()),
                    toml_string(REPORT_FLAG),
                    toml_string(AgentHookEvent::TurnEnded.name()),
                ),
            ],
            _ => vec!["--settings".to_owned(), self.claude_settings()],
        }
    }

    /// Claude Code settings (JSON) adding one hook per reported event.
    fn claude_settings(&self) -> String {
        let hook = |event: AgentHookEvent| {
            serde_json::json!([{
                "hooks": [{
                    "type": "command",
                    "command": helper_command(&self.program, event),
                }]
            }])
        };
        let mut tool_use = hook(AgentHookEvent::ToolUse);
        tool_use[0]["matcher"] = serde_json::json!("*");
        serde_json::json!({
            "hooks": {
                "SessionStart": hook(AgentHookEvent::SessionStarted),
                "UserPromptSubmit": hook(AgentHookEvent::PromptSubmitted),
                "PreToolUse": tool_use,
                "Notification": hook(AgentHookEvent::NeedsInput),
                "Stop": hook(AgentHookEvent::TurnEnded),
            }
        })
        .to_string()
    }
}

/// The shell command line a hook runs: the helper and its event. Claude
/// Code runs hooks with a POSIX shell (Git Bash on Windows), so the path is
/// quoted for one.
fn helper_command(program: &Path, event: AgentHookEvent) -> String {
    format!(
        "{} {REPORT_FLAG} {}",
        posix_quote(&program.to_string_lossy()),
        event.name()
    )
}

/// `text` as one POSIX shell word.
fn posix_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// `text` as a TOML basic string.
fn toml_string(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for character in text.chars() {
        match character {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            control if control.is_control() => {
                quoted.push_str(&format!("\\u{:04X}", u32::from(control)));
            }
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

/// Receives agent reports; see the module documentation. Stops when
/// dropped.
pub struct AgentReportServer {
    address: SocketAddr,
    stopping: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl fmt::Debug for AgentReportServer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AgentReportServer")
            .field("address", &self.address)
            .finish_non_exhaustive()
    }
}

impl AgentReportServer {
    /// Starts listening on a free loopback port, adding reports to `feed`.
    /// `program` is the helper the hooks run (the app itself).
    ///
    /// # Errors
    ///
    /// An I/O error if no port or randomness is available, or the thread
    /// cannot start.
    pub fn start(
        feed: Arc<AgentHookFeed>,
        program: PathBuf,
    ) -> io::Result<(Self, AgentReportEnvironment)> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let address = listener.local_addr()?;
        let token = new_token()?;
        let stopping = Arc::new(AtomicBool::new(false));
        let thread_stopping = Arc::clone(&stopping);
        let thread_token = token.clone();
        let thread = std::thread::Builder::new()
            .name("agent-reports".to_owned())
            .spawn(move || {
                for stream in listener.incoming() {
                    if thread_stopping.load(Ordering::Relaxed) {
                        break;
                    }
                    match stream.and_then(|stream| receive(stream, &thread_token)) {
                        Ok(Some(report)) => feed.report(report),
                        Ok(None) => {}
                        Err(error) => tracing::debug!(
                            error = &error as &dyn std::error::Error,
                            "agent report failed"
                        ),
                    }
                }
            })?;
        let environment = AgentReportEnvironment {
            program,
            endpoint: address.to_string(),
            token,
        };
        Ok((
            Self {
                address,
                stopping,
                thread: Some(thread),
            },
            environment,
        ))
    }

    /// Stops the server and waits for its thread.
    pub fn stop(&mut self) {
        self.stopping.store(true, Ordering::Relaxed);
        // Wakes the blocking accept; failing means it already stopped.
        let _ = TcpStream::connect_timeout(&self.address, Duration::from_secs(1));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for AgentReportServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Reads one report (token, session, event frames); `None` when the token
/// is wrong or the report malformed.
fn receive(mut stream: TcpStream, token: &str) -> io::Result<Option<AgentReport>> {
    stream.set_read_timeout(Some(REPORT_TIMEOUT))?;
    let sent_token = read_frame(&mut stream)?;
    let session = read_frame(&mut stream)?;
    let event = read_frame(&mut stream)?;
    if !same_token(token, &sent_token) {
        tracing::warn!("agent report with a wrong token refused");
        return Ok(None);
    }
    let report = session
        .parse()
        .ok()
        .zip(AgentHookEvent::from_name(&event))
        .map(|(report_id, event)| AgentReport { report_id, event });
    Ok(report)
}

/// Sends one report to the server at `endpoint`.
///
/// # Errors
///
/// An I/O error if the server cannot be reached.
pub fn send_report(endpoint: &str, token: &str, session: &str, event: &str) -> io::Result<()> {
    let address = endpoint
        .parse()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
    let mut stream = TcpStream::connect_timeout(&address, REPORT_TIMEOUT)?;
    write_frame(&mut stream, token)?;
    write_frame(&mut stream, session)?;
    write_frame(&mut stream, event)?;
    stream.flush()
}

/// Entry point of the helper: reports `event` for the session named in
/// the environment. Always succeeds, so a report that cannot be delivered
/// (e.g. the app quit) never disturbs the agent.
#[must_use]
pub fn run(event: &str) -> ExitCode {
    let variable = |name| std::env::var(name).unwrap_or_default();
    if let Err(error) = send_report(
        &variable(ENDPOINT_VARIABLE),
        &variable(TOKEN_VARIABLE),
        &variable(SESSION_VARIABLE),
        event,
    ) {
        // The agent shows hook output only in its debug mode.
        let _ = writeln!(
            io::stderr(),
            "cherry-git: agent report not delivered: {error}"
        );
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::mpsc;

    use super::*;

    fn start() -> (
        AgentReportServer,
        AgentReportEnvironment,
        mpsc::Receiver<()>,
        Arc<AgentHookFeed>,
    ) {
        let feed = Arc::new(AgentHookFeed::new());
        let (sender, receiver) = mpsc::channel();
        let sender = Mutex::new(sender);
        feed.set_listener(Arc::new(move || {
            let _ = sender.lock().unwrap().send(());
        }));
        let (server, environment) =
            AgentReportServer::start(Arc::clone(&feed), PathBuf::from("/Apps/Cherry Git")).unwrap();
        (server, environment, receiver, feed)
    }

    #[test]
    fn reports_reach_the_feed() {
        let (mut server, environment, received, feed) = start();
        assert!(format!("{server:?}").contains("127.0.0.1"));
        assert!(!format!("{environment:?}").contains(&environment.token));
        send_report(&environment.endpoint, &environment.token, "7", "turn-end").unwrap();
        received.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            feed.take(),
            vec![AgentReport {
                report_id: 7,
                event: AgentHookEvent::TurnEnded
            }]
        );
        server.stop();
        server.stop();
    }

    #[test]
    fn wrong_tokens_and_malformed_reports_are_dropped() {
        let (_server, environment, received, feed) = start();
        send_report(&environment.endpoint, "wrong", "7", "turn-end").unwrap();
        send_report(&environment.endpoint, &environment.token, "x", "turn-end").unwrap();
        send_report(&environment.endpoint, &environment.token, "7", "other").unwrap();
        send_report(&environment.endpoint, &environment.token, "8", "prompt").unwrap();
        received.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(
            feed.take(),
            vec![AgentReport {
                report_id: 8,
                event: AgentHookEvent::PromptSubmitted
            }]
        );
    }

    #[test]
    fn unreachable_endpoints_fail_but_the_helper_succeeds() {
        assert!(send_report("not an address", "t", "1", "prompt").is_err());
        assert_eq!(run("prompt"), ExitCode::SUCCESS);
    }

    #[test]
    fn the_helper_is_recognized_by_its_flag() {
        let args = |list: &[&str]| list.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            is_report_invocation(&args(&["--agent-hook", "turn-end", "{}"])),
            Some("turn-end")
        );
        assert_eq!(is_report_invocation(&args(&["--agent-hook"])), None);
        assert_eq!(is_report_invocation(&args(&["repo"])), None);
        assert_eq!(is_report_invocation(&[]), None);
    }

    fn environment(program: &str) -> AgentReportEnvironment {
        AgentReportEnvironment {
            program: PathBuf::from(program),
            endpoint: "127.0.0.1:1".to_owned(),
            token: "secret".to_owned(),
        }
    }

    #[test]
    fn variables_name_the_server_token_and_session() {
        let variables = environment("/x").variables(42);
        assert_eq!(
            variables,
            vec![
                (ENDPOINT_VARIABLE, OsString::from("127.0.0.1:1")),
                (TOKEN_VARIABLE, OsString::from("secret")),
                (SESSION_VARIABLE, OsString::from("42")),
            ]
        );
    }

    #[test]
    fn claude_gets_settings_with_a_hook_per_event() {
        let arguments = environment("/Apps/It's Cherry").hook_arguments(AiAgent::Claude);
        assert_eq!(arguments[0], "--settings");
        let settings: serde_json::Value = serde_json::from_str(&arguments[1]).unwrap();
        let command = |event: &str| {
            settings["hooks"][event][0]["hooks"][0]["command"]
                .as_str()
                .unwrap()
                .to_owned()
        };
        assert_eq!(
            command("Stop"),
            r"'/Apps/It'\''s Cherry' --agent-hook turn-end"
        );
        assert!(command("SessionStart").ends_with("session-start"));
        assert!(command("UserPromptSubmit").ends_with("prompt"));
        assert!(command("PreToolUse").ends_with("tool"));
        assert!(command("Notification").ends_with("attention"));
        assert_eq!(settings["hooks"]["PreToolUse"][0]["matcher"], "*");
        assert_eq!(settings["hooks"]["Hooks"], serde_json::Value::Null);
    }

    #[test]
    fn codex_gets_a_notify_program() {
        let arguments = environment(r#"C:\Apps\Cherry "Git".exe"#).hook_arguments(AiAgent::Codex);
        assert_eq!(
            arguments,
            vec![
                "-c".to_owned(),
                r#"notify=["C:\\Apps\\Cherry \"Git\".exe","--agent-hook","turn-end"]"#.to_owned(),
            ]
        );
    }

    #[test]
    fn other_agents_get_no_hooks() {
        assert!(environment("/x").hook_arguments(AiAgent::Gemini).is_empty());
        assert!(environment("/x").hook_arguments(AiAgent::Cline).is_empty());
    }

    #[test]
    fn toml_strings_escape_control_characters() {
        assert_eq!(toml_string("a\tb"), "\"a\\u0009b\"");
    }
}
