//! Port for the system clipboard.

use thiserror::Error;

/// The clipboard could not be read or written.
#[derive(Debug, Error)]
#[error("clipboard unavailable: {0}")]
pub struct ClipboardError(pub String);

/// Text access to the system clipboard.
pub trait Clipboard: Send + Sync {
    /// The clipboard's text, or `None` when it holds no text.
    ///
    /// # Errors
    ///
    /// [`ClipboardError`] if the clipboard cannot be accessed.
    fn read_text(&self) -> Result<Option<String>, ClipboardError>;

    /// Replaces the clipboard's contents with `text`.
    ///
    /// # Errors
    ///
    /// [`ClipboardError`] if the clipboard cannot be accessed.
    fn write_text(&self, text: &str) -> Result<(), ClipboardError>;
}
