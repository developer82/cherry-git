//! Port for opening web addresses in the user's browser.

use thiserror::Error;

/// The address could not be handed to the browser.
#[derive(Debug, Error)]
#[error("the link could not be opened")]
pub struct UrlOpenError(#[source] pub std::io::Error);

/// Opens web addresses with the system's default browser.
pub trait UrlOpener: Send + Sync {
    /// Opens `url` (an `http` or `https` address).
    ///
    /// # Errors
    ///
    /// [`UrlOpenError`] if the browser could not be started.
    fn open(&self, url: &str) -> Result<(), UrlOpenError>;
}
