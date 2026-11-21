//! Port for loading and saving user settings.

use cherry_git_domain::UserSettings;

/// Boxed error returned by settings-store implementations.
pub type SettingsStoreError = Box<dyn std::error::Error + Send + Sync>;

/// Durable storage for [`UserSettings`].
///
/// Implementations may block (file I/O); callers must not invoke them on the
/// UI thread except where a tiny synchronous read is unavoidable (startup).
/// They must be `Send + Sync` so saves can run on a worker thread.
pub trait SettingsStore: Send + Sync {
    /// Loads the saved settings, or `None` when nothing has been saved yet.
    ///
    /// # Errors
    ///
    /// Returns an error if saved settings exist but cannot be read or parsed.
    fn load(&self) -> Result<Option<UserSettings>, SettingsStoreError>;

    /// Saves `settings`, replacing any previously saved settings.
    ///
    /// # Errors
    ///
    /// Returns an error if the settings cannot be written.
    fn save(&self, settings: &UserSettings) -> Result<(), SettingsStoreError>;
}
