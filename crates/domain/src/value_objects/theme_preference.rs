//! The [`ThemePreference`] value object.

/// The color theme the user wants the application to use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemePreference {
    /// Follow the operating system's color scheme (no explicit choice made).
    #[default]
    System,
    /// Always use the dark theme.
    Dark,
    /// Always use the light theme.
    Light,
}

impl ThemePreference {
    /// Whether the user explicitly chose a theme instead of following the OS.
    #[must_use]
    pub fn is_explicit(self) -> bool {
        self != Self::System
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_following_the_system() {
        assert_eq!(ThemePreference::default(), ThemePreference::System);
    }

    #[test]
    fn only_dark_and_light_are_explicit() {
        assert!(!ThemePreference::System.is_explicit());
        assert!(ThemePreference::Dark.is_explicit());
        assert!(ThemePreference::Light.is_explicit());
    }
}
