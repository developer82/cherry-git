//! System clipboard access (`arboard`).

use std::sync::{Mutex, PoisonError};

use cherry_git_application::{Clipboard, ClipboardError};

/// Reads and writes text on the OS clipboard.
///
/// A clipboard connection is opened for each read: it is cheap, and on
/// Linux a long-lived connection would keep an X11 thread running. Writes
/// keep their connection open instead: on Linux (X11 and Wayland) the
/// copied text is served by the connection that wrote it, so it must stay
/// alive for other applications to paste. It is opened on the first write.
#[derive(Default)]
pub struct SystemClipboard {
    /// Connection used for writes; `None` until the first write.
    writer: Mutex<Option<arboard::Clipboard>>,
}

impl SystemClipboard {
    /// Creates the adapter.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl std::fmt::Debug for SystemClipboard {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SystemClipboard")
            .finish_non_exhaustive()
    }
}

impl Clipboard for SystemClipboard {
    fn read_text(&self) -> Result<Option<String>, ClipboardError> {
        let mut clipboard = arboard::Clipboard::new().map_err(clipboard_error)?;
        match clipboard.get_text() {
            Ok(text) => Ok(Some(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(error) => Err(clipboard_error(error)),
        }
    }

    fn write_text(&self, text: &str) -> Result<(), ClipboardError> {
        // The lock covers only this short clipboard call.
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        if writer.is_none() {
            *writer = Some(arboard::Clipboard::new().map_err(clipboard_error)?);
        }
        let Some(clipboard) = writer.as_mut() else {
            return Err(ClipboardError("no clipboard connection".to_owned()));
        };
        let result = clipboard.set_text(text).map_err(clipboard_error);
        if result.is_err() {
            // Reconnect on the next write rather than reuse a broken one.
            *writer = None;
        }
        result
    }
}

fn clipboard_error(error: arboard::Error) -> ClipboardError {
    ClipboardError(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_the_clipboard_never_panics() {
        // Headless CI runners have no clipboard (an error); desktops return
        // text or nothing. Either way the adapter must report, not panic.
        match SystemClipboard::new().read_text() {
            Ok(_) => {}
            Err(error) => assert!(!error.to_string().is_empty()),
        }
    }

    #[test]
    #[ignore = "replaces the clipboard of the machine running the tests"]
    fn writing_the_clipboard_never_panics() {
        // Headless CI runners have no clipboard (an error); desktops accept
        // the text. Either way the adapter must report, not panic.
        match SystemClipboard::new().write_text("cherry-git clipboard test") {
            Ok(()) => {}
            Err(error) => assert!(!error.to_string().is_empty()),
        }
    }
}
