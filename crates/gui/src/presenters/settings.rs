//! Settings dialog presenter.

use cherry_git_domain::{Language, ThemePreference};

use crate::view_models::{LanguageChoice, SettingsViewModel, ThemeChoice};

/// Builds the (closed) settings dialog for the saved theme and language.
#[must_use]
pub fn settings_view_model(theme: ThemePreference, language: Language) -> SettingsViewModel {
    SettingsViewModel {
        open: false,
        theme: theme_choice(theme),
        language: language_choice(language),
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

/// Language choice shown for a saved language.
#[must_use]
pub fn language_choice(language: Language) -> LanguageChoice {
    match language {
        Language::EnglishUs => LanguageChoice::EnglishUs,
        Language::Spanish => LanguageChoice::Spanish,
        Language::ChineseSimplified => LanguageChoice::ChineseSimplified,
        Language::Hindi => LanguageChoice::Hindi,
        Language::Russian => LanguageChoice::Russian,
        Language::Hebrew => LanguageChoice::Hebrew,
    }
}

/// Language to apply and save after the user picks `choice`.
#[must_use]
pub fn language_for_choice(choice: LanguageChoice) -> Language {
    match choice {
        LanguageChoice::EnglishUs => Language::EnglishUs,
        LanguageChoice::Spanish => Language::Spanish,
        LanguageChoice::ChineseSimplified => Language::ChineseSimplified,
        LanguageChoice::Hindi => Language::Hindi,
        LanguageChoice::Russian => Language::Russian,
        LanguageChoice::Hebrew => Language::Hebrew,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_starts_closed_with_saved_theme() {
        let view_model = settings_view_model(ThemePreference::Dark, Language::Hebrew);
        assert!(!view_model.open);
        assert_eq!(view_model.theme, ThemeChoice::Dark);
        assert_eq!(view_model.language, LanguageChoice::Hebrew);
    }

    #[test]
    fn open_and_close_change_only_visibility() {
        let mut view_model = settings_view_model(ThemePreference::Light, Language::Hebrew);
        open_settings(&mut view_model);
        assert!(view_model.open);
        assert_eq!(view_model.theme, ThemeChoice::Light);
        assert_eq!(view_model.language, LanguageChoice::Hebrew);
        close_settings(&mut view_model);
        assert!(!view_model.open);
        assert_eq!(view_model.theme, ThemeChoice::Light);
        assert_eq!(view_model.language, LanguageChoice::Hebrew);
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

    #[test]
    fn language_choices_map_to_matching_languages_both_ways() {
        let pairs = [
            (LanguageChoice::EnglishUs, Language::EnglishUs),
            (LanguageChoice::Spanish, Language::Spanish),
            (
                LanguageChoice::ChineseSimplified,
                Language::ChineseSimplified,
            ),
            (LanguageChoice::Hindi, Language::Hindi),
            (LanguageChoice::Russian, Language::Russian),
            (LanguageChoice::Hebrew, Language::Hebrew),
        ];
        for (choice, language) in pairs {
            assert_eq!(language_for_choice(choice), language);
            assert_eq!(language_choice(language), choice);
        }
    }
}
