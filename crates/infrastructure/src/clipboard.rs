//! System clipboard access (`arboard`).

use cherry_git_application::{Clipboard, ClipboardError};

/// Reads text from the OS clipboard.
///
/// A clipboard connection is opened for each read: it is cheap, and on
/// Linux a long-lived connection would keep an X11 thread running.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemClipboard;

impl SystemClipboard {
    /// Creates the adapter.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl Clipboard for SystemClipboard {
    fn read_text(&self) -> Result<Option<String>, ClipboardError> {
        let mut clipboard =
            arboard::Clipboard::new().map_err(|error| ClipboardError(error.to_string()))?;
        match clipboard.get_text() {
            Ok(text) => Ok(Some(text)),
            Err(arboard::Error::ContentNotAvailable) => Ok(None),
            Err(error) => Err(ClipboardError(error.to_string())),
        }
    }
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
}
