//! Port for obtaining the raw greeting text.

/// Supplies raw greeting text.
///
/// Implementations may be backed by constants, configuration, or a remote
/// service. They must be `Send + Sync` so queries can run off the UI thread.
pub trait GreetingSource: Send + Sync {
    /// Returns the raw (unvalidated) greeting text.
    ///
    /// # Errors
    ///
    /// Returns an error if the underlying source cannot be read.
    fn greeting_text(&self) -> Result<String, Box<dyn std::error::Error + Send + Sync>>;
}
