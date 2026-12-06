//! [`FontCatalog`] backed by the system's installed fonts.

use cherry_git_application::{FontCatalog, FontCatalogError};

use crate::platform;

/// Lists the system's fonts with `fontdb` (reading only their names) and
/// the platform's default monospace fonts.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemFontCatalog;

impl SystemFontCatalog {
    /// Creates the catalog.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl FontCatalog for SystemFontCatalog {
    fn installed_families(&self) -> Result<Vec<String>, FontCatalogError> {
        let mut database = fontdb::Database::new();
        database.load_system_fonts();
        let families: Vec<String> = database
            .faces()
            .filter_map(|face| face.families.first().map(|(name, _)| name.clone()))
            .collect();
        if families.is_empty() {
            return Err(FontCatalogError(
                "no fonts found in the system font directories".into(),
            ));
        }
        Ok(families)
    }

    fn default_candidates(&self) -> Vec<String> {
        platform::default_font_candidates()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_candidates_are_never_empty() {
        let candidates = SystemFontCatalog::new().default_candidates();
        assert!(!candidates.is_empty());
        assert!(
            candidates
                .iter()
                .all(|candidate| !candidate.trim().is_empty())
        );
    }

    #[test]
    fn installed_families_lists_system_fonts() {
        let families = SystemFontCatalog::new().installed_families().unwrap();
        assert!(families.iter().any(|family| !family.is_empty()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_prefers_menlo_then_monaco() {
        assert_eq!(
            SystemFontCatalog::new().default_candidates(),
            vec!["Menlo".to_owned(), "Monaco".to_owned()]
        );
    }
}
