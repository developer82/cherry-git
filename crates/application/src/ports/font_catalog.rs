//! Port listing the fonts installed on the system.

use thiserror::Error;

/// Why the installed fonts could not be listed.
#[derive(Debug, Error)]
#[error("installed fonts could not be listed")]
pub struct FontCatalogError(#[source] pub Box<dyn std::error::Error + Send + Sync>);

/// Lists installed font families and the platform's default monospace
/// (code) fonts.
///
/// Scanning the system fonts reads many files; never call
/// [`installed_families`](Self::installed_families) on the UI thread.
pub trait FontCatalog: Send + Sync {
    /// Names of the installed font families, in any order (duplicates
    /// allowed).
    ///
    /// # Errors
    ///
    /// Returns an error if the fonts cannot be enumerated.
    fn installed_families(&self) -> Result<Vec<String>, FontCatalogError>;

    /// The platform's default monospace font families for code-like text,
    /// most preferred first. Never empty.
    fn default_candidates(&self) -> Vec<String>;
}
