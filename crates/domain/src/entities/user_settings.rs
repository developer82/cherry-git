//! The [`UserSettings`] entity.

use crate::value_objects::language::Language;
use crate::value_objects::startup_view::StartupView;
use crate::value_objects::theme_preference::ThemePreference;

/// Per-user preferences that persist between application sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UserSettings {
    /// Preferred color theme.
    pub theme: ThemePreference,
    /// Language the user interface is displayed in.
    pub language: Language,
    /// What to show when the application starts.
    pub startup: StartupView,
}

impl UserSettings {
    /// Returns a copy of these settings with `theme` as the theme preference.
    #[must_use]
    pub fn with_theme(mut self, theme: ThemePreference) -> Self {
        self.theme = theme;
        self
    }

    /// Returns a copy of these settings with `language` as the UI language.
    #[must_use]
    pub fn with_language(mut self, language: Language) -> Self {
        self.language = language;
        self
    }

    /// Returns a copy of these settings with `startup` as the startup view.
    #[must_use]
    pub fn with_startup_view(mut self, startup: StartupView) -> Self {
        self.startup = startup;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_follow_the_system_theme() {
        assert_eq!(UserSettings::default().theme, ThemePreference::System);
    }

    #[test]
    fn default_settings_use_english_us() {
        assert_eq!(UserSettings::default().language, Language::EnglishUs);
    }

    #[test]
    fn default_settings_start_on_the_welcome_screen() {
        assert_eq!(UserSettings::default().startup, StartupView::WelcomeScreen);
    }

    #[test]
    fn with_theme_replaces_the_theme() {
        let settings = UserSettings::default().with_theme(ThemePreference::Dark);
        assert_eq!(settings.theme, ThemePreference::Dark);
    }

    #[test]
    fn with_language_replaces_only_the_language() {
        let settings = UserSettings::default()
            .with_theme(ThemePreference::Light)
            .with_language(Language::Hebrew);
        assert_eq!(settings.language, Language::Hebrew);
        assert_eq!(settings.theme, ThemePreference::Light);
    }

    #[test]
    fn with_startup_view_replaces_only_the_startup_view() {
        let settings = UserSettings::default()
            .with_language(Language::Russian)
            .with_startup_view(StartupView::LatestRepository);
        assert_eq!(settings.startup, StartupView::LatestRepository);
        assert_eq!(settings.language, Language::Russian);
    }
}
