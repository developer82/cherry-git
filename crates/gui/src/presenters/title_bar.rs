//! Title bar presenter.
//!
//! Repository loading does not exist yet, so the repository name is mocked.

use cherry_git_domain::ThemePreference;

use crate::view_models::{LayoutMode, ThemeMode, TitleBarViewModel};

/// Placeholder repository name shown until real repositories can be opened.
pub const MOCK_REPO_NAME: &str = "orbit-api";

/// Builds the initial title bar with mocked repository data.
#[must_use]
pub fn mock_title_bar(theme: ThemeMode) -> TitleBarViewModel {
    TitleBarViewModel {
        repo_name: MOCK_REPO_NAME.to_owned(),
        layout: LayoutMode::default(),
        theme,
    }
}

/// Switches the title bar to the opposite theme.
pub fn toggle_theme(view_model: &mut TitleBarViewModel) {
    view_model.theme = view_model.theme.toggled();
}

/// Theme to show at startup: the saved choice, or the OS scheme when the
/// user has not chosen one.
#[must_use]
pub fn initial_theme(preference: ThemePreference, os_dark: bool) -> ThemeMode {
    match preference {
        ThemePreference::System => ThemeMode::from_dark(os_dark),
        ThemePreference::Dark => ThemeMode::Dark,
        ThemePreference::Light => ThemeMode::Light,
    }
}

/// Preference to save after the user picks `theme` explicitly.
#[must_use]
pub fn theme_preference(theme: ThemeMode) -> ThemePreference {
    match theme {
        ThemeMode::Dark => ThemePreference::Dark,
        ThemeMode::Light => ThemePreference::Light,
    }
}

/// Selects an inspector layout.
pub fn select_layout(view_model: &mut TitleBarViewModel, layout: LayoutMode) {
    view_model.layout = layout;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_title_bar_uses_mock_repo_and_default_layout() {
        let view_model = mock_title_bar(ThemeMode::Light);
        assert_eq!(view_model.repo_name, MOCK_REPO_NAME);
        assert_eq!(view_model.layout, LayoutMode::Tabs);
        assert_eq!(view_model.theme, ThemeMode::Light);
    }

    #[test]
    fn toggle_theme_alternates_between_dark_and_light() {
        let mut view_model = mock_title_bar(ThemeMode::Dark);
        toggle_theme(&mut view_model);
        assert_eq!(view_model.theme, ThemeMode::Light);
        toggle_theme(&mut view_model);
        assert_eq!(view_model.theme, ThemeMode::Dark);
    }

    #[test]
    fn select_layout_changes_only_the_layout() {
        let mut view_model = mock_title_bar(ThemeMode::Dark);
        select_layout(&mut view_model, LayoutMode::Floating);
        assert_eq!(view_model.layout, LayoutMode::Floating);
        assert_eq!(view_model.theme, ThemeMode::Dark);
        assert_eq!(view_model.repo_name, MOCK_REPO_NAME);
    }

    #[test]
    fn initial_theme_follows_os_only_without_saved_choice() {
        for os_dark in [true, false] {
            assert_eq!(
                initial_theme(ThemePreference::System, os_dark),
                ThemeMode::from_dark(os_dark)
            );
            assert_eq!(
                initial_theme(ThemePreference::Dark, os_dark),
                ThemeMode::Dark
            );
            assert_eq!(
                initial_theme(ThemePreference::Light, os_dark),
                ThemeMode::Light
            );
        }
    }

    #[test]
    fn chosen_theme_maps_to_explicit_preference() {
        assert_eq!(theme_preference(ThemeMode::Dark), ThemePreference::Dark);
        assert_eq!(theme_preference(ThemeMode::Light), ThemePreference::Light);
    }

    #[test]
    fn theme_mode_maps_dark_flag_both_ways() {
        assert_eq!(ThemeMode::from_dark(true), ThemeMode::Dark);
        assert_eq!(ThemeMode::from_dark(false), ThemeMode::Light);
        assert!(ThemeMode::Dark.is_dark());
        assert!(!ThemeMode::Light.is_dark());
    }
}
