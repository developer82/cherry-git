//! Settings dialog presenter.

use cherry_git_domain::{Language, StartupView, ThemePreference, UserSettings};

use crate::view_models::{LanguageChoice, SettingsViewModel, StartupChoice, ThemeChoice};

/// Builds the (closed) settings dialog for the saved settings.
#[must_use]
pub fn settings_view_model(settings: UserSettings) -> SettingsViewModel {
    SettingsViewModel {
        open: false,
        theme: theme_choice(settings.theme),
        language: language_choice(settings.language),
        startup: startup_choice(settings.startup),
        author_photos: settings.author_photos,
    }
}

/// Startup choice shown for a saved startup view.
#[must_use]
pub fn startup_choice(startup: StartupView) -> StartupChoice {
    match startup {
        StartupView::WelcomeScreen => StartupChoice::WelcomeScreen,
        StartupView::LatestRepository => StartupChoice::LatestRepository,
    }
}

/// Startup view to save after the user picks `choice`.
#[must_use]
pub fn startup_for_choice(choice: StartupChoice) -> StartupView {
    match choice {
        StartupChoice::WelcomeScreen => StartupView::WelcomeScreen,
        StartupChoice::LatestRepository => StartupView::LatestRepository,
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
        let view_model = settings_view_model(
            UserSettings::default()
                .with_theme(ThemePreference::Dark)
                .with_language(Language::Hebrew)
                .with_startup_view(StartupView::LatestRepository),
        );
        assert!(!view_model.open);
        assert_eq!(view_model.theme, ThemeChoice::Dark);
        assert_eq!(view_model.language, LanguageChoice::Hebrew);
        assert_eq!(view_model.startup, StartupChoice::LatestRepository);
        assert!(view_model.author_photos);
        let off = settings_view_model(UserSettings::default().with_author_photos(false));
        assert!(!off.author_photos);
    }

    #[test]
    fn open_and_close_change_only_visibility() {
        let mut view_model = settings_view_model(
            UserSettings::default()
                .with_theme(ThemePreference::Light)
                .with_language(Language::Hebrew),
        );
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

    #[test]
    fn startup_choices_map_to_matching_views_both_ways() {
        let pairs = [
            (StartupChoice::WelcomeScreen, StartupView::WelcomeScreen),
            (
                StartupChoice::LatestRepository,
                StartupView::LatestRepository,
            ),
        ];
        for (choice, startup) in pairs {
            assert_eq!(startup_for_choice(choice), startup);
            assert_eq!(startup_choice(startup), choice);
        }
    }
}
