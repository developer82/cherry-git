//! Settings dialog view model ⇄ Slint properties.

use crate::ui::{MainWindow, ThemeChoice as SlintThemeChoice};
use crate::view_models::{SettingsViewModel, ThemeChoice};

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

/// Applies a view model to the window. Must be called on the Slint event loop thread.
pub(crate) fn apply_settings(window: &MainWindow, view_model: &SettingsViewModel) {
    window.set_settings_open(view_model.open);
    window.set_theme_choice(theme_choice_to_slint(view_model.theme));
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
}
