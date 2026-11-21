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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use cherry_git_application::{
    TerminalChangeListener, TerminalError, TerminalLaunch, TerminalLauncher, TerminalSession,
};
use cherry_git_domain::{TerminalScreen, TerminalSize};
use portable_pty::{ChildKiller, MasterPty, PtySize, native_pty_system};

use super::emulator::Vt100Screen;
use crate::platform;

/// Size of each read from the pseudo-terminal.
const READ_CHUNK: usize = 16 * 1024;

/// Starts the user's shell (see [`platform::terminal_shell`]) in a new
/// pseudo-terminal.
#[derive(Debug, Default, Clone, Copy)]
pub struct PtyTerminalLauncher;

impl PtyTerminalLauncher {
    /// Creates the launcher.
    #[must_use]
    pub fn new() -> Self {
        Self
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
        let shell = platform::terminal_shell();
        let mut command = shell.command;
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

        tracing::info!(shell = %shell.name, "terminal session started");
        Ok(Box::new(PtySession {
            master: Some(pair.master),
            killer: Some(killer),
            input: Some(input),
            shared,
        }))
    }
}

/// State shared between a session and its threads.
struct Shared {
    screen: Mutex<Vt100Screen>,
    /// A change was reported and no snapshot was taken since.
    changed: AtomicBool,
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

    fn screen(&self) -> TerminalScreen {
        // Reset first: a change made while the snapshot is taken is
        // reported again rather than lost.
        self.shared.changed.store(false, Ordering::Release);
        self.shared.screen().snapshot()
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
    fn shell_name_is_not_empty() {
        assert!(!PtyTerminalLauncher::new().shell_name().is_empty());
    }
}
