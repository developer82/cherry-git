//! View model for the settings dialog.

/// Color theme choice offered in the settings dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeChoice {
    /// Follow the operating system's light/dark appearance.
    #[default]
    System,
    /// Always use the light theme.
    Light,
    /// Always use the dark theme.
    Dark,
}

/// Interface language choice offered in the settings dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LanguageChoice {
    /// English (United States).
    #[default]
    EnglishUs,
    /// Spanish.
    Spanish,
    /// Chinese (Simplified).
    ChineseSimplified,
    /// Hindi.
    Hindi,
    /// Russian.
    Russian,
    /// Hebrew (right to left).
    Hebrew,
}

/// What the settings dialog should display. Presentation state only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SettingsViewModel {
    /// Whether the dialog is shown.
    pub open: bool,
    /// Selected color theme.
    pub theme: ThemeChoice,
    /// Selected interface language.
    pub language: LanguageChoice,
}
