//! Interface font presenter: the Font section's list and selection, and the
//! family the window is displayed in.

use cherry_git_application::FontCatalogSnapshot;
use cherry_git_domain::{FontFamilyName, FontPreference};

use crate::view_models::FontChoices;

/// What is known about the installed fonts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum FontCatalogState {
    /// The installed fonts are being read.
    #[default]
    Loading,
    /// The installed fonts were read.
    Ready(FontCatalogSnapshot),
    /// The installed fonts could not be read.
    Failed,
}

/// The Font section for `preference`. Picks of a family that is not
/// installed select the default item.
#[must_use]
pub fn font_choices(catalog: &FontCatalogState, preference: &FontPreference) -> FontChoices {
    match catalog {
        FontCatalogState::Loading => FontChoices::default(),
        FontCatalogState::Failed => FontChoices {
            loading: false,
            failed: true,
            selected: 0,
        },
        FontCatalogState::Ready(snapshot) => FontChoices {
            loading: false,
            failed: false,
            selected: snapshot.position(preference).map_or(0, |index| index + 1),
        },
    }
}

/// The preference for the font list item at `index`: item 0 is the system
/// font, the installed families follow. `None` for an index outside the
/// list.
#[must_use]
pub fn font_for_index(catalog: &FontCatalogState, index: i32) -> Option<FontPreference> {
    let index = usize::try_from(index).ok()?;
    if index == 0 {
        return Some(FontPreference::Default);
    }
    let FontCatalogState::Ready(snapshot) = catalog else {
        return None;
    };
    let family = snapshot.families.get(index - 1)?;
    FontFamilyName::parse(family)
        .ok()
        .map(FontPreference::Family)
}

/// The monospace family for code-like text: the installed platform
/// default once the fonts were read, `preferred_monospace` before (or when
/// they could not be read).
#[must_use]
pub fn monospace_font_family<'a>(
    catalog: &'a FontCatalogState,
    preferred_monospace: &'a str,
) -> &'a str {
    match catalog {
        FontCatalogState::Ready(snapshot) => &snapshot.monospace_family,
        FontCatalogState::Loading | FontCatalogState::Failed => preferred_monospace,
    }
}

/// The family to display the interface in for `preference`; empty for the
/// system's interface font. Before the installed fonts are known, a picked
/// family is used as is; once known, one that is not installed falls back
/// to the system font.
#[must_use]
pub fn applied_font_family<'a>(
    catalog: &'a FontCatalogState,
    preference: &'a FontPreference,
) -> &'a str {
    match catalog {
        FontCatalogState::Ready(snapshot) => snapshot.resolve(preference).unwrap_or_default(),
        FontCatalogState::Loading | FontCatalogState::Failed => {
            preference.family().map_or("", FontFamilyName::as_str)
        }
    }
}

/// The installed families listed after the default item (none until the
/// fonts were read).
#[must_use]
pub fn listed_font_families(catalog: &FontCatalogState) -> &[String] {
    match catalog {
        FontCatalogState::Ready(snapshot) => &snapshot.families,
        FontCatalogState::Loading | FontCatalogState::Failed => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> FontCatalogState {
        FontCatalogState::Ready(FontCatalogSnapshot {
            families: vec![
                "Arial".to_owned(),
                "Fira Code".to_owned(),
                "Monaco".to_owned(),
            ],
            monospace_family: "Monaco".to_owned(),
        })
    }

    fn picked(name: &str) -> FontPreference {
        FontPreference::Family(FontFamilyName::parse(name).unwrap())
    }

    #[test]
    fn choices_while_loading_or_failed_select_the_default() {
        assert_eq!(
            font_choices(&FontCatalogState::Loading, &picked("Arial")),
            FontChoices::default()
        );
        let failed = font_choices(&FontCatalogState::Failed, &picked("Arial"));
        assert!(failed.failed && !failed.loading);
        assert_eq!(failed.selected, 0);
    }

    #[test]
    fn choices_select_the_installed_pick_after_the_default_item() {
        let catalog = ready();
        assert_eq!(font_choices(&catalog, &FontPreference::Default).selected, 0);
        assert_eq!(font_choices(&catalog, &picked("Fira Code")).selected, 2);
        assert_eq!(font_choices(&catalog, &picked("Missing")).selected, 0);
        assert!(!font_choices(&catalog, &FontPreference::Default).loading);
    }

    #[test]
    fn index_zero_is_the_default_and_others_are_families() {
        let catalog = ready();
        assert_eq!(font_for_index(&catalog, 0), Some(FontPreference::Default));
        assert_eq!(font_for_index(&catalog, 1), Some(picked("Arial")));
        assert_eq!(font_for_index(&catalog, 3), Some(picked("Monaco")));
    }

    #[test]
    fn indexes_outside_the_list_pick_nothing() {
        assert_eq!(font_for_index(&ready(), 4), None);
        assert_eq!(font_for_index(&ready(), -1), None);
        assert_eq!(font_for_index(&FontCatalogState::Loading, 1), None);
        assert_eq!(
            font_for_index(&FontCatalogState::Failed, 0),
            Some(FontPreference::Default)
        );
    }

    #[test]
    fn monospace_family_is_the_installed_one_once_known() {
        assert_eq!(monospace_font_family(&ready(), "Menlo"), "Monaco");
        assert_eq!(
            monospace_font_family(&FontCatalogState::Loading, "Menlo"),
            "Menlo"
        );
        assert_eq!(
            monospace_font_family(&FontCatalogState::Failed, "Menlo"),
            "Menlo"
        );
    }

    #[test]
    fn applied_family_is_empty_for_the_system_font() {
        assert_eq!(applied_font_family(&ready(), &FontPreference::Default), "");
        assert_eq!(
            applied_font_family(&FontCatalogState::Loading, &FontPreference::Default),
            ""
        );
        assert_eq!(
            applied_font_family(&FontCatalogState::Failed, &FontPreference::Default),
            ""
        );
    }

    #[test]
    fn applied_family_uses_picks_and_falls_back_once_fonts_are_known() {
        let pick = picked("Missing Sans");
        assert_eq!(
            applied_font_family(&FontCatalogState::Loading, &pick),
            "Missing Sans"
        );
        assert_eq!(
            applied_font_family(&FontCatalogState::Failed, &pick),
            "Missing Sans"
        );
        assert_eq!(applied_font_family(&ready(), &pick), "");
        assert_eq!(
            applied_font_family(&ready(), &picked("fira code")),
            "Fira Code"
        );
    }

    #[test]
    fn families_are_listed_only_once_read() {
        assert_eq!(listed_font_families(&ready()).len(), 3);
        assert!(listed_font_families(&FontCatalogState::Loading).is_empty());
        assert!(listed_font_families(&FontCatalogState::Failed).is_empty());
    }
}
