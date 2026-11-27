//! Port for loading and saving the main window's geometry.

use cherry_git_domain::WindowGeometry;

/// Boxed error returned by window state store implementations.
pub type WindowStateStoreError = Box<dyn std::error::Error + Send + Sync>;

/// Durable storage for the main window's [`WindowGeometry`].
///
/// Implementations may block (file I/O); callers must not invoke them on the
/// UI thread except for the tiny synchronous read at startup and the write
/// when the app exits.
pub trait WindowStateStore: Send + Sync {
    /// Loads the saved geometry; `None` when nothing usable has been saved.
    ///
    /// # Errors
    ///
    /// Returns an error if saved geometry exists but cannot be read.
    fn load(&self) -> Result<Option<WindowGeometry>, WindowStateStoreError>;

    /// Saves `geometry`, replacing any previously saved geometry.
    ///
    /// # Errors
    ///
    /// Returns an error if the geometry cannot be written.
    fn save(&self, geometry: &WindowGeometry) -> Result<(), WindowStateStoreError>;
}
