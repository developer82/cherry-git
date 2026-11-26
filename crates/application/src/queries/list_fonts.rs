//! Query listing the fonts the user can pick for the interface.

use std::collections::BTreeSet;
use std::sync::Arc;

use cherry_git_domain::{FontPreference, choose_default_font};

use crate::ports::font_catalog::{FontCatalog, FontCatalogError};

/// Installed font families and the resolved monospace (code) font.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontCatalogSnapshot {
    /// Installed families: no duplicates, sorted without regard to case.
    pub families: Vec<String>,
    /// The platform's monospace font family for code-like text (terminal,
    /// diffs, hashes); always set, even when none of its candidates is
    /// installed.
    pub monospace_family: String,
}

impl FontCatalogSnapshot {
    /// The installed family to display the interface in for `preference`;
    /// `None` for the system's interface font ([`FontPreference::Default`],
    /// or a picked family that is not installed any more; the preference
    /// itself is kept so the font comes back once reinstalled).
    #[must_use]
    pub fn resolve(&self, preference: &FontPreference) -> Option<&str> {
        let picked = preference.family()?.as_str().to_lowercase();
        self.families
            .iter()
            .find(|family| family.to_lowercase() == picked)
            .map(String::as_str)
    }

    /// The index in [`families`](Self::families) of the family picked by
    /// `preference`; `None` for the default or a family not installed.
    #[must_use]
    pub fn position(&self, preference: &FontPreference) -> Option<usize> {
        let picked = preference.family()?.as_str().to_lowercase();
        self.families
            .iter()
            .position(|family| family.to_lowercase() == picked)
    }
}

/// Lists installed fonts from a [`FontCatalog`] and picks the platform's
/// monospace (code) font among them.
#[derive(Clone)]
pub struct ListFonts {
    catalog: Arc<dyn FontCatalog>,
}

impl ListFonts {
    /// Creates the query with an injected font catalog.
    #[must_use]
    pub fn new(catalog: Arc<dyn FontCatalog>) -> Self {
        Self { catalog }
    }

    /// The platform's preferred monospace family, without scanning the
    /// installed fonts (cheap; usable before the scan finishes).
    #[must_use]
    pub fn preferred_monospace(&self) -> String {
        self.catalog
            .default_candidates()
            .into_iter()
            .next()
            .unwrap_or_default()
    }

    /// Scans the installed fonts. Slow: run off the UI thread.
    ///
    /// # Errors
    ///
    /// Returns an error if the installed fonts cannot be listed.
    pub fn execute(&self) -> Result<FontCatalogSnapshot, FontCatalogError> {
        let installed: BTreeSet<String> = self
            .catalog
            .installed_families()?
            .into_iter()
            .map(|family| family.trim().to_owned())
            .filter(|family| !family.is_empty())
            .collect();
        let candidates = self.catalog.default_candidates();
        let monospace_family = choose_default_font(&candidates, &installed)
            .map(str::to_owned)
            .or_else(|| candidates.first().cloned())
            .unwrap_or_default();
        let mut families: Vec<String> = installed.into_iter().collect();
        families.sort_by_key(|family| family.to_lowercase());
        families.dedup_by(|a, b| a.to_lowercase() == b.to_lowercase());
        Ok(FontCatalogSnapshot {
            families,
            monospace_family,
        })
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::FontFamilyName;

    use super::*;

    /// Hand-written fake with fixed families and candidates.
    struct FakeCatalog {
        families: Option<Vec<&'static str>>,
        candidates: Vec<&'static str>,
    }

    impl FontCatalog for FakeCatalog {
        fn installed_families(&self) -> Result<Vec<String>, FontCatalogError> {
            self.families
                .as_ref()
                .map(|families| families.iter().map(|f| (*f).to_owned()).collect())
                .ok_or_else(|| FontCatalogError("no fonts".into()))
        }

        fn default_candidates(&self) -> Vec<String> {
            self.candidates.iter().map(|c| (*c).to_owned()).collect()
        }
    }

    fn list(families: Option<Vec<&'static str>>, candidates: Vec<&'static str>) -> ListFonts {
        ListFonts::new(Arc::new(FakeCatalog {
            families,
            candidates,
        }))
    }

    fn picked(name: &str) -> FontPreference {
        FontPreference::Family(FontFamilyName::parse(name).unwrap())
    }

    #[test]
    fn lists_families_sorted_without_duplicates_or_blanks() {
        let snapshot = list(
            Some(vec!["menlo", "Monaco", "Arial", "Monaco", " ", "Menlo"]),
            vec!["Monaco"],
        )
        .execute()
        .unwrap();
        assert_eq!(snapshot.families.len(), 3);
        assert_eq!(snapshot.families[0], "Arial");
        assert!(snapshot.families[1].eq_ignore_ascii_case("menlo"));
        assert_eq!(snapshot.families[2], "Monaco");
    }

    #[test]
    fn monospace_font_is_the_first_installed_candidate() {
        let snapshot = list(
            Some(vec!["Courier New", "Arial"]),
            vec!["Consolas", "Courier New"],
        )
        .execute()
        .unwrap();
        assert_eq!(snapshot.monospace_family, "Courier New");
    }

    #[test]
    fn monospace_font_falls_back_to_the_first_candidate_when_none_is_installed() {
        let snapshot = list(Some(vec!["Arial"]), vec!["Consolas", "Courier New"])
            .execute()
            .unwrap();
        assert_eq!(snapshot.monospace_family, "Consolas");
    }

    #[test]
    fn catalog_errors_are_returned() {
        assert!(list(None, vec!["Monaco"]).execute().is_err());
    }

    #[test]
    fn preferred_monospace_is_the_first_candidate() {
        assert_eq!(
            list(None, vec!["Monaco", "Menlo"]).preferred_monospace(),
            "Monaco"
        );
        assert_eq!(list(None, vec![]).preferred_monospace(), "");
    }

    #[test]
    fn resolve_uses_an_installed_pick_and_the_system_font_otherwise() {
        let snapshot = list(Some(vec!["Fira Code", "Monaco"]), vec!["Monaco"])
            .execute()
            .unwrap();
        assert_eq!(snapshot.resolve(&FontPreference::Default), None);
        assert_eq!(snapshot.resolve(&picked("fira code")), Some("Fira Code"));
        assert_eq!(snapshot.resolve(&picked("Missing Sans")), None);
    }

    #[test]
    fn position_finds_installed_picks_only() {
        let snapshot = list(Some(vec!["Fira Code", "Monaco"]), vec!["Monaco"])
            .execute()
            .unwrap();
        assert_eq!(snapshot.position(&FontPreference::Default), None);
        assert_eq!(snapshot.position(&picked("Monaco")), Some(1));
        assert_eq!(snapshot.position(&picked("Missing Sans")), None);
    }
}
