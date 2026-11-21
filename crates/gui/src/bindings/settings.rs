//! Settings dialog view model ⇄ Slint properties.

use crate::ui::{
    LanguageChoice as SlintLanguageChoice, MainWindow, StartupChoice as SlintStartupChoice,
    ThemeChoice as SlintThemeChoice,
};
use crate::view_models::{LanguageChoice, SettingsViewModel, StartupChoice, ThemeChoice};

fn startup_choice_to_slint(choice: StartupChoice) -> SlintStartupChoice {
    match choice {
        StartupChoice::WelcomeScreen => SlintStartupChoice::WelcomeScreen,
        StartupChoice::LatestRepository => SlintStartupChoice::LatestRepository,
    }
}

/// Converts a startup view picked in the UI into the view-model type.
pub(crate) fn startup_choice_from_slint(choice: SlintStartupChoice) -> StartupChoice {
    match choice {
        SlintStartupChoice::WelcomeScreen => StartupChoice::WelcomeScreen,
        SlintStartupChoice::LatestRepository => StartupChoice::LatestRepository,
    }
}

fn theme_choice_to_slint(choice: ThemeChoice) -> SlintThemeChoice {
    match choice {
        ThemeChoice::System => SlintThemeChoice::System,
        ThemeChoice::Light => SlintThemeChoice::Light,
        ThemeChoice::Dark => SlintThemeChoice::Dark,
    }
}

/// Converts a theme picked in the UI into the view-model type.
pub(crate) fn theme_choice_from_slint(choice: SlintThemeChoice) -> ThemeChoice {
    match choice {
        SlintThemeChoice::System => ThemeChoice::System,
        SlintThemeChoice::Light => ThemeChoice::Light,
        SlintThemeChoice::Dark => ThemeChoice::Dark,
    }
}

fn language_choice_to_slint(choice: LanguageChoice) -> SlintLanguageChoice {
    match choice {
        LanguageChoice::EnglishUs => SlintLanguageChoice::EnglishUs,
        LanguageChoice::Spanish => SlintLanguageChoice::Spanish,
        LanguageChoice::ChineseSimplified => SlintLanguageChoice::ChineseSimplified,
        LanguageChoice::Hindi => SlintLanguageChoice::Hindi,
        LanguageChoice::Russian => SlintLanguageChoice::Russian,
        LanguageChoice::Hebrew => SlintLanguageChoice::Hebrew,
    }
}

/// Converts a language picked in the UI into the view-model type.
pub(crate) fn language_choice_from_slint(choice: SlintLanguageChoice) -> LanguageChoice {
    match choice {
        SlintLanguageChoice::EnglishUs => LanguageChoice::EnglishUs,
        SlintLanguageChoice::Spanish => LanguageChoice::Spanish,
        SlintLanguageChoice::ChineseSimplified => LanguageChoice::ChineseSimplified,
        SlintLanguageChoice::Hindi => LanguageChoice::Hindi,
        SlintLanguageChoice::Russian => LanguageChoice::Russian,
        SlintLanguageChoice::Hebrew => LanguageChoice::Hebrew,
    }
}

/// Applies a view model to the window. Must be called on the Slint event loop thread.
pub(crate) fn apply_settings(window: &MainWindow, view_model: &SettingsViewModel) {
    window.set_settings_open(view_model.open);
    window.set_theme_choice(theme_choice_to_slint(view_model.theme));
    window.set_language_choice(language_choice_to_slint(view_model.language));
    window.set_startup_choice(startup_choice_to_slint(view_model.startup));
    window.set_author_photos(view_model.author_photos);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_choice_round_trips_through_slint() {
        for choice in [ThemeChoice::System, ThemeChoice::Light, ThemeChoice::Dark] {
            assert_eq!(
                theme_choice_from_slint(theme_choice_to_slint(choice)),
                choice
            );
        }
    }

    #[test]
    fn startup_choice_round_trips_through_slint() {
        for choice in [
            StartupChoice::WelcomeScreen,
            StartupChoice::LatestRepository,
        ] {
            assert_eq!(
                startup_choice_from_slint(startup_choice_to_slint(choice)),
                choice
            );
        }
    }

    #[test]
    fn language_choice_round_trips_through_slint() {
        for choice in [
            LanguageChoice::EnglishUs,
            LanguageChoice::Spanish,
            LanguageChoice::ChineseSimplified,
            LanguageChoice::Hindi,
            LanguageChoice::Russian,
            LanguageChoice::Hebrew,
        ] {
            assert_eq!(
                language_choice_from_slint(language_choice_to_slint(choice)),
                choice
            );
        }
    }
}
