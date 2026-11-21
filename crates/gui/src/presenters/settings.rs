//! Settings dialog presenter.

use cherry_git_domain::ThemePreference;

use crate::view_models::{SettingsViewModel, ThemeChoice};

/// Builds the (closed) settings dialog for the saved theme preference.
#[must_use]
pub fn settings_view_model(theme: ThemePreference) -> SettingsViewModel {
    SettingsViewModel {
        open: false,
        theme: theme_choice(theme),
    }
}

/// Shows the settings dialog.
pub fn open_settings(view_model: &mut SettingsViewModel) {
    view_model.open = true;
}

/// Hides the settings dialog.
pub fn close_settings(view_model: &mut SettingsViewModel) {
    view_model.open = false;
}

/// Theme choice shown for a saved preference.
#[must_use]
pub fn theme_choice(preference: ThemePreference) -> ThemeChoice {
    match preference {
        ThemePreference::System => ThemeChoice::System,
        ThemePreference::Light => ThemeChoice::Light,
        ThemePreference::Dark => ThemeChoice::Dark,
    }
}

/// Preference to save after the user picks `choice`.
#[must_use]
pub fn preference_for_choice(choice: ThemeChoice) -> ThemePreference {
    match choice {
        ThemeChoice::System => ThemePreference::System,
        ThemeChoice::Light => ThemePreference::Light,
        ThemeChoice::Dark => ThemePreference::Dark,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_starts_closed_with_saved_theme() {
        let view_model = settings_view_model(ThemePreference::Dark);
        assert!(!view_model.open);
        assert_eq!(view_model.theme, ThemeChoice::Dark);
    }

    #[test]
    fn open_and_close_change_only_visibility() {
        let mut view_model = settings_view_model(ThemePreference::Light);
        open_settings(&mut view_model);
        assert!(view_model.open);
        assert_eq!(view_model.theme, ThemeChoice::Light);
        close_settings(&mut view_model);
        assert!(!view_model.open);
        assert_eq!(view_model.theme, ThemeChoice::Light);
    }

    #[test]
    fn choices_map_to_matching_preferences_both_ways() {
        let pairs = [
            (ThemeChoice::System, ThemePreference::System),
            (ThemeChoice::Light, ThemePreference::Light),
            (ThemeChoice::Dark, ThemePreference::Dark),
        ];
        for (choice, preference) in pairs {
            assert_eq!(preference_for_choice(choice), preference);
            assert_eq!(theme_choice(preference), choice);
        }
    }
}
