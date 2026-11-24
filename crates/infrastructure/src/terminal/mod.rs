//! Interactive terminal sessions: the user's shell in a pseudo-terminal,
//! with an emulated screen.

mod emulator;
mod pty;
mod shell_integration;

pub use pty::PtyTerminalLauncher;
