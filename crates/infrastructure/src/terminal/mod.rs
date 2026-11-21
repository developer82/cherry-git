//! Interactive terminal sessions: the user's shell in a pseudo-terminal,
//! with an emulated screen.

mod emulator;
mod pty;

pub use pty::PtyTerminalLauncher;
