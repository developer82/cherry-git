//! [`UrlOpener`] through the operating system's URL handler.
//!
//! Thread ownership: [`SystemUrlOpener::open`] starts the handler and
//! returns; a short-lived `url-opener` thread waits for it to exit so it
//! leaves no zombie process.

use std::thread;

use cherry_git_application::{UrlOpenError, UrlOpener};

use crate::platform;

/// Opens web addresses with the default browser (`open`, `xdg-open`, or
/// the Windows URL protocol handler).
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemUrlOpener;

impl SystemUrlOpener {
    /// Creates the adapter.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl UrlOpener for SystemUrlOpener {
    fn open(&self, url: &str) -> Result<(), UrlOpenError> {
        spawn_handler(platform::open_url_command(url)).map_err(UrlOpenError)
    }
}

/// Starts `command` (a URL or file handler) without input or output and
/// returns; a short-lived `url-opener` thread waits for it to exit so it
/// leaves no zombie process.
pub(crate) fn spawn_handler(mut command: std::process::Command) -> std::io::Result<()> {
    let mut child = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let waiter = thread::Builder::new()
        .name("url-opener".to_owned())
        .spawn(move || {
            if let Err(error) = child.wait() {
                tracing::warn!(%error, "URL handler did not finish");
            }
        });
    if let Err(error) = waiter {
        tracing::warn!(%error, "could not wait for the URL handler");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_command_passes_the_url_as_one_argument() {
        let url = "https://example.com/a?b=1&c=2";
        let command = platform::open_url_command(url);
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args.last().and_then(|arg| arg.to_str()), Some(url));
        let program = command.get_program().to_string_lossy().into_owned();
        #[cfg(target_os = "macos")]
        assert_eq!(program, "open");
        #[cfg(target_os = "windows")]
        assert_eq!(program, "rundll32");
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        assert_eq!(program, "xdg-open");
    }
}
