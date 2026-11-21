//! The [`UserSettings`] entity.

use crate::value_objects::theme_preference::ThemePreference;

/// Per-user preferences that persist between application sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UserSettings {
    /// Preferred color theme.
    pub theme: ThemePreference,
}

impl UserSettings {
    /// Returns a copy of these settings with `theme` as the theme preference.
    #[must_use]
    pub fn with_theme(mut self, theme: ThemePreference) -> Self {
        self.theme = theme;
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
    fn with_theme_replaces_the_theme() {
        let settings = UserSettings::default().with_theme(ThemePreference::Dark);
        assert_eq!(settings.theme, ThemePreference::Dark);
    }
}
