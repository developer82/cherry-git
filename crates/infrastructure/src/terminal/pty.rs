//! Terminal sessions: the user's shell in a pseudo-terminal
//! (`portable-pty`: openpty on Unix, ConPTY on Windows).
//!
//! Thread ownership, per session:
//! - `terminal-reader` reads program output, feeds the shared screen, and
//!   reports changes; it ends when the pseudo-terminal closes.
//! - `terminal-writer` writes queued input (so a program that is not
//!   reading never blocks the caller); it ends when the session is dropped.
//! - `terminal-waiter` waits for the shell to exit and records its code.
//!
//! The screen lock is held only while feeding a chunk of output or taking a
//! snapshot, never while calling the change listener or doing I/O.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use cherry_git_application::{
    AgentLaunch, TerminalActivity, TerminalChangeListener, TerminalError, TerminalLaunch,
    TerminalLauncher, TerminalProgram, TerminalSession,
};
use cherry_git_domain::{GridPoint, ShellKind, TerminalScreen, TerminalSize};
use portable_pty::{ChildKiller, MasterPty, PtySize, native_pty_system};

use super::emulator::Vt100Screen;
use super::shell_integration::integrated_command;
use crate::agents::{self, AgentReportEnvironment};
use crate::platform;

/// Size of each read from the pseudo-terminal.
const READ_CHUNK: usize = 16 * 1024;

/// Starts the user's shell (see [`platform::terminal_shell`]), with shell
/// integration when it is enabled, or an AI agent, in a new
/// pseudo-terminal.
#[derive(Debug, Default, Clone)]
pub struct PtyTerminalLauncher {
    /// Folder for shell integration scripts; `None`: no integration.
    integration_directory: Option<PathBuf>,
    /// Where agents report their progress; `None`: they do not.
    agent_reports: Option<AgentReportEnvironment>,
    /// Directories searched for agent programs; `None`: the user's (see
    /// [`platform::program_search_directories`]).
    agent_directories: Option<Vec<PathBuf>>,
}

impl PtyTerminalLauncher {
    /// Creates a launcher without shell integration.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds shell integration (OSC 133 prompt marks) to supported shells,
    /// writing its scripts to `directory` (a per-user folder).
    #[must_use]
    pub fn with_shell_integration(mut self, directory: PathBuf) -> Self {
        self.integration_directory = Some(directory);
        self
    }

    /// Starts agents with hooks that report their progress to `reports`.
    #[must_use]
    pub fn with_agent_reports(mut self, reports: AgentReportEnvironment) -> Self {
        self.agent_reports = Some(reports);
        self
    }

    /// Searches only `directories` for agent programs.
    #[must_use]
    pub fn with_agent_directories(mut self, directories: Vec<PathBuf>) -> Self {
        self.agent_directories = Some(directories);
        self
    }

    fn agent_command(
        &self,
        launch: &AgentLaunch,
    ) -> Result<portable_pty::CommandBuilder, TerminalError> {
        let directories = self
            .agent_directories
            .clone()
            .unwrap_or_else(platform::program_search_directories);
        let agent = agents::interactive_agent(launch, &directories, self.agent_reports.as_ref())
            .ok_or_else(|| {
                TerminalError::ProgramNotFound(agents::program_name(launch.agent).to_owned())
            })?;
        let mut command = platform::terminal_program_command(&agent.program);
        command.args(&agent.arguments);
        for (name, value) in agent.variables {
            command.env(name, value);
        }
        Ok(command)
    }

    fn shell_command(&self) -> portable_pty::CommandBuilder {
        let shell = platform::terminal_shell();
        let kind = ShellKind::from_name(&shell.name);
        let integrated = self.integration_directory.as_deref().and_then(|directory| {
            match integrated_command(&shell, kind, directory) {
                Ok(command) => command,
                Err(error) => {
                    tracing::warn!(%error, "shell integration unavailable");
                    None
                }
            }
        });
        integrated.unwrap_or(shell.command)
    }
}

impl TerminalLauncher for PtyTerminalLauncher {
    fn shell_name(&self) -> String {
        platform::terminal_shell().name
    }

    fn launch(
        &self,
        launch: &TerminalLaunch,
        on_change: TerminalChangeListener,
    ) -> Result<Box<dyn TerminalSession>, TerminalError> {
        let command = match &launch.program {
            TerminalProgram::Shell => self.shell_command(),
            TerminalProgram::Agent(agent) => self.agent_command(agent)?,
        };
        let session = spawn_session(command, launch, on_change)?;
        match launch.program {
            TerminalProgram::Shell => tracing::info!("terminal session started"),
            TerminalProgram::Agent(agent) => {
                tracing::info!(agent = ?agent.agent, "agent session started");
            }
        }
        Ok(session)
    }
}

/// Runs `command` in a new pseudo-terminal as described by `launch`.
fn spawn_session(
    mut command: portable_pty::CommandBuilder,
    launch: &TerminalLaunch,
    on_change: TerminalChangeListener,
) -> Result<Box<dyn TerminalSession>, TerminalError> {
    command.cwd(&launch.working_directory);
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    command.env("TERM_PROGRAM", "CherryGit");
    command.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));

    let pair = native_pty_system()
        .openpty(pty_size(launch.size))
        .map_err(spawn_error)?;
    let mut child = pair.slave.spawn_command(command).map_err(spawn_error)?;
    // The reader sees end-of-file only once no slave handle is open in
    // this process.
    drop(pair.slave);
    let killer = child.clone_killer();
    let reader = pair.master.try_clone_reader().map_err(spawn_error)?;
    let writer = pair.master.take_writer().map_err(spawn_error)?;

    let shared = Arc::new(Shared {
        screen: Mutex::new(Vt100Screen::new(launch.size)),
        changed: AtomicBool::new(false),
        output: AtomicBool::new(false),
        on_change,
    });
    let input = spawn_writer(writer)?;
    spawn_reader(reader, Arc::clone(&shared), input.clone())?;
    let waiter_shared = Arc::clone(&shared);
    thread::Builder::new()
        .name("terminal-waiter".into())
        .spawn(move || {
            let code = match child.wait() {
                Ok(status) => status.exit_code(),
                Err(error) => {
                    tracing::warn!(%error, "could not wait for the shell");
                    1
                }
            };
            waiter_shared.screen().set_exit_code(code);
            waiter_shared.mark_changed();
        })
        .map_err(TerminalError::Io)?;

    Ok(Box::new(PtySession {
        master: Some(pair.master),
        killer: Some(killer),
        input: Some(input),
        shared,
    }))
}

/// State shared between a session and its threads.
struct Shared {
    screen: Mutex<Vt100Screen>,
    /// A change was reported and no snapshot was taken since.
    changed: AtomicBool,
    /// Output arrived since the last [`TerminalSession::take_activity`].
    output: AtomicBool,
    on_change: TerminalChangeListener,
}

impl Shared {
    fn screen(&self) -> MutexGuard<'_, Vt100Screen> {
        self.screen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reports a change, unless one is already waiting for a snapshot (so a
    /// burst of output wakes the UI once).
    fn mark_changed(&self) {
        if !self.changed.swap(true, Ordering::AcqRel) {
            (self.on_change)();
        }
    }
}

fn spawn_writer(mut writer: Box<dyn Write + Send>) -> Result<Sender<Vec<u8>>, TerminalError> {
    let (sender, receiver) = mpsc::channel::<Vec<u8>>();
    thread::Builder::new()
        .name("terminal-writer".into())
        .spawn(move || {
            for bytes in receiver {
                if let Err(error) = writer.write_all(&bytes).and_then(|()| writer.flush()) {
                    tracing::debug!(%error, "terminal input closed");
                    break;
                }
            }
        })
        .map_err(TerminalError::Io)?;
    Ok(sender)
}

fn spawn_reader(
    mut reader: Box<dyn Read + Send>,
    shared: Arc<Shared>,
    replies: Sender<Vec<u8>>,
) -> Result<(), TerminalError> {
    thread::Builder::new()
        .name("terminal-reader".into())
        .spawn(move || {
            let mut buffer = vec![0; READ_CHUNK];
            loop {
                match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(read) => {
                        let reply = shared.screen().feed(&buffer[..read]);
                        shared.output.store(true, Ordering::Release);
                        if !reply.is_empty() {
                            // The writer is gone only when the session is.
                            let _ = replies.send(reply);
                        }
                        shared.mark_changed();
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                    // EIO when the shell side closes (Unix) ends the session.
                    Err(error) => {
                        tracing::debug!(%error, "terminal output closed");
                        break;
                    }
                }
            }
        })
        .map_err(TerminalError::Io)?;
    Ok(())
}

/// A shell running in a pseudo-terminal; see the module documentation.
struct PtySession {
    master: Option<Box<dyn MasterPty + Send>>,
    killer: Option<Box<dyn ChildKiller + Send + Sync>>,
    input: Option<Sender<Vec<u8>>>,
    shared: Arc<Shared>,
}

impl TerminalSession for PtySession {
    fn write(&mut self, bytes: &[u8]) -> Result<(), TerminalError> {
        let sent = self
            .input
            .as_ref()
            .is_some_and(|input| input.send(bytes.to_vec()).is_ok());
        if sent {
            Ok(())
        } else {
            Err(TerminalError::Io(std::io::ErrorKind::BrokenPipe.into()))
        }
    }

    fn resize(&mut self, size: TerminalSize) -> Result<(), TerminalError> {
        self.shared.screen().resize(size);
        if let Some(master) = &self.master {
            master
                .resize(pty_size(size))
                .map_err(|error| TerminalError::Io(std::io::Error::other(error.to_string())))?;
        }
        self.shared.mark_changed();
        Ok(())
    }

    fn scroll(&mut self, rows: i32) {
        self.shared.screen().scroll(rows);
        self.shared.mark_changed();
    }

    fn scroll_to_bottom(&mut self) {
        self.shared.screen().scroll_to_bottom();
        self.shared.mark_changed();
    }

    fn clear(&mut self) {
        self.shared.screen().clear();
        // Ctrl+L: the shell redraws its prompt (and any typed input).
        let _ = self.write(b"\x0c");
        self.shared.mark_changed();
    }

    fn text_between(&mut self, start: GridPoint, end: GridPoint) -> String {
        self.shared.screen().text_between(start, end)
    }

    fn screen(&self) -> TerminalScreen {
        // Reset first: a change made while the snapshot is taken is
        // reported again rather than lost.
        self.shared.changed.store(false, Ordering::Release);
        self.shared.screen().snapshot()
    }

    fn take_activity(&mut self) -> TerminalActivity {
        // Reset first, like `screen`: later changes wake the listener again.
        self.shared.changed.store(false, Ordering::Release);
        let output = self.shared.output.swap(false, Ordering::AcqRel);
        let mut screen = self.shared.screen();
        TerminalActivity {
            output,
            alert: screen.take_alert(),
            exit_code: screen.exit_code(),
        }
    }

    fn terminate(&mut self) {
        if let Some(mut killer) = self.killer.take()
            && let Err(error) = killer.kill()
        {
            // Usually the shell had already exited.
            tracing::debug!(%error, "could not end the shell");
        }
        // Closing input and the pseudo-terminal lets the threads finish.
        self.input = None;
        self.master = None;
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        self.terminate();
    }
}

fn pty_size(size: TerminalSize) -> PtySize {
    PtySize {
        rows: size.rows(),
        cols: size.cols(),
        pixel_width: 0,
        pixel_height: 0,
    }
}

fn spawn_error(error: impl std::fmt::Display) -> TerminalError {
    TerminalError::Spawn(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::Condvar;
    use std::time::{Duration, Instant};

    use super::*;

    /// Counts change reports and lets a test wait for a condition.
    #[derive(Default)]
    struct Changes {
        count: Mutex<usize>,
        signal: Condvar,
    }

    impl Changes {
        fn listener(self: &Arc<Self>) -> TerminalChangeListener {
            let changes = Arc::clone(self);
            Arc::new(move || {
                *changes.count.lock().unwrap() += 1;
                changes.signal.notify_all();
            })
        }

        /// Waits (up to a generous limit) until `done` holds for the screen.
        fn wait_for(
            &self,
            session: &dyn TerminalSession,
            done: impl Fn(&TerminalScreen) -> bool,
        ) -> TerminalScreen {
            let deadline = Instant::now() + Duration::from_secs(20);
            let mut count = self.count.lock().unwrap();
            loop {
                let screen = session.screen();
                if done(&screen) {
                    return screen;
                }
                let left = deadline.saturating_duration_since(Instant::now());
                assert!(!left.is_zero(), "timed out; screen: {screen:?}");
                count = self.signal.wait_timeout(count, left).unwrap().0;
            }
        }
    }

    fn contains(screen: &TerminalScreen, text: &str) -> bool {
        screen.rows.iter().any(|row| row.text().contains(text))
    }

    fn launch() -> (Box<dyn TerminalSession>, Arc<Changes>, tempfile::TempDir) {
        let directory = tempfile::tempdir().unwrap();
        let changes = Arc::new(Changes::default());
        let session = PtyTerminalLauncher::new()
            .launch(
                &TerminalLaunch {
                    working_directory: directory.path().to_owned(),
                    size: TerminalSize::new(10, 80),
                    program: TerminalProgram::Shell,
                },
                changes.listener(),
            )
            .unwrap();
        (session, changes, directory)
    }

    #[test]
    fn shell_runs_commands_in_the_working_directory_and_reports_exit() {
        let (mut session, changes, directory) = launch();
        let marker = "cherry-git-terminal-test";
        std::fs::write(directory.path().join(marker), b"").unwrap();
        // Listing the directory proves the shell started there.
        let listing = match PtyTerminalLauncher::new().shell_name().as_str() {
            "cmd" => "dir /b",
            _ => "ls",
        };
        session.write(format!("{listing}\r").as_bytes()).unwrap();
        changes.wait_for(session.as_ref(), |screen| contains(screen, marker));
        session.write(b"exit 3\r").unwrap();
        let screen = changes.wait_for(session.as_ref(), |screen| screen.exit_code.is_some());
        assert_eq!(screen.exit_code, Some(3));
        session.terminate();
        session.terminate();
        assert!(session.write(b"x").is_err());
    }

    #[test]
    fn resize_scroll_and_clear_update_the_screen() {
        let (mut session, changes, _directory) = launch();
        session.resize(TerminalSize::new(5, 40)).unwrap();
        let screen = changes.wait_for(session.as_ref(), |screen| screen.rows.len() == 5);
        assert_eq!(screen.rows.len(), 5);
        session.scroll(3);
        session.scroll_to_bottom();
        assert_eq!(session.screen().scrollback_offset, 0);
        session.clear();
        drop(session);
    }

    #[test]
    fn missing_agents_are_reported_as_not_installed() {
        let directory = tempfile::tempdir().unwrap();
        let result = PtyTerminalLauncher::new()
            .with_agent_directories(vec![directory.path().to_owned()])
            .launch(
                &TerminalLaunch {
                    working_directory: directory.path().to_owned(),
                    size: TerminalSize::new(10, 80),
                    program: TerminalProgram::Agent(AgentLaunch {
                        agent: cherry_git_domain::AiAgent::Claude,
                        resume: false,
                        report_id: 1,
                    }),
                },
                Arc::new(|| {}),
            );
        assert!(matches!(result, Err(TerminalError::ProgramNotFound(name)) if name == "claude"));
    }

    /// An agent stand-in: a script that rings the bell, prints its
    /// arguments, and exits with 4.
    #[cfg(unix)]
    #[test]
    fn agents_run_with_their_arguments_and_report_activity() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().unwrap();
        let program = directory.path().join("codex");
        std::fs::write(
            &program,
            "#!/bin/sh\nprintf '\\007'\necho \"args:$*\"\nsleep 1\nexit 4\n",
        )
        .unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let changes = Arc::new(Changes::default());
        let mut session = PtyTerminalLauncher::new()
            .with_agent_directories(vec![directory.path().to_owned()])
            .launch(
                &TerminalLaunch {
                    working_directory: directory.path().to_owned(),
                    size: TerminalSize::new(10, 80),
                    program: TerminalProgram::Agent(AgentLaunch {
                        agent: cherry_git_domain::AiAgent::Codex,
                        resume: true,
                        report_id: 1,
                    }),
                },
                changes.listener(),
            )
            .unwrap();
        let screen = changes.wait_for(session.as_ref(), |screen| screen.exit_code.is_some());
        assert!(contains(&screen, "args:resume --last"));
        let activity = session.take_activity();
        assert!(activity.output);
        assert!(activity.alert);
        assert_eq!(activity.exit_code, Some(4));
        let again = session.take_activity();
        assert!(!again.output && !again.alert);
        assert_eq!(again.exit_code, Some(4));
    }

    #[test]
    fn shell_name_is_not_empty() {
        assert!(!PtyTerminalLauncher::new().shell_name().is_empty());
    }

    /// A session, its change counter, and folders to keep until it ends.
    #[cfg(unix)]
    type IntegratedSession = (
        Box<dyn TerminalSession>,
        Arc<Changes>,
        Vec<tempfile::TempDir>,
    );

    /// A session of `program` with shell integration, isolated from the
    /// user's startup files; `None` when the shell is not installed.
    #[cfg(unix)]
    fn integrated_session(program: &str, kind: ShellKind) -> Option<IntegratedSession> {
        if !std::path::Path::new(program).exists() {
            return None;
        }
        let scripts = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let shell = platform::TerminalShell {
            command: portable_pty::CommandBuilder::new(program),
            name: program.to_owned(),
            program: program.to_owned(),
        };
        let mut command = integrated_command(&shell, kind, scripts.path())
            .unwrap()
            .unwrap();
        command.env("HOME", home.path());
        command.env_remove("CHERRY_GIT_USER_ZDOTDIR");
        let changes = Arc::new(Changes::default());
        let session = spawn_session(
            command,
            &TerminalLaunch {
                working_directory: home.path().to_owned(),
                size: TerminalSize::new(10, 80),
                program: TerminalProgram::Shell,
            },
            changes.listener(),
        )
        .unwrap();
        Some((session, changes, vec![scripts, home]))
    }

    fn waiting_for_input(screen: &TerminalScreen) -> bool {
        matches!(
            screen.prompt.phase,
            cherry_git_domain::PromptPhase::Input { start: Some(_) }
        )
    }

    #[cfg(unix)]
    #[test]
    fn integrated_zsh_and_bash_report_prompts_and_exit_codes() {
        let mut shells_run = 0;
        for (program, kind) in [("/bin/zsh", ShellKind::Zsh), ("/bin/bash", ShellKind::Bash)] {
            let Some((mut session, changes, _folders)) = integrated_session(program, kind) else {
                continue;
            };
            let first = changes.wait_for(session.as_ref(), waiting_for_input);
            assert_eq!(first.prompt.commands_finished, 0, "{program}");
            session.write(b"false\r").unwrap();
            let failed = changes.wait_for(session.as_ref(), |screen| {
                screen.prompt.commands_finished >= 1 && waiting_for_input(screen)
            });
            assert_eq!(failed.prompt.last_exit_code, Some(1), "{program}");
            assert!(failed.prompt.prompts_shown >= 2, "{program}");
            session.write(b"echo cherry\r").unwrap();
            let succeeded = changes.wait_for(session.as_ref(), |screen| {
                screen.prompt.commands_finished >= 2 && waiting_for_input(screen)
            });
            assert_eq!(succeeded.prompt.last_exit_code, Some(0), "{program}");
            // An empty line runs no command.
            session.write(b"\r").unwrap();
            let empty = changes.wait_for(session.as_ref(), |screen| {
                screen.prompt.prompts_shown > succeeded.prompt.prompts_shown
                    && waiting_for_input(screen)
            });
            assert_eq!(empty.prompt.commands_finished, 2, "{program}");
            session.terminate();
            shells_run += 1;
        }
        // Every supported Unix CI runner has bash.
        assert!(shells_run >= 1);
    }
}
