//! View model for the window title bar.

/// Color theme selected for the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    /// Dark color set.
    Dark,
    /// Light color set.
    Light,
}

impl ThemeMode {
    /// Returns the opposite theme.
    #[must_use]
    pub fn toggled(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }

    /// Theme matching a "dark scheme active" flag.
    #[must_use]
    pub fn from_dark(dark: bool) -> Self {
        if dark { Self::Dark } else { Self::Light }
    }

    /// Whether this is the dark theme.
    #[must_use]
    pub fn is_dark(self) -> bool {
        self == Self::Dark
    }
}

/// Inspector layout chosen in the title bar. Presentation state only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutMode {
    /// Inspector with Commit / Agent tabs.
    #[default]
    Tabs,
    /// Commit details above, agent below.
    Stacked,
    /// Agent floats over the history.
    Floating,
}

/// Window-management action requested from the title bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowAction {
    /// Close the window (quits when it is the last window).
    Close,
    /// Minimize the window.
    Minimize,
    /// Maximize the window, or restore it when already maximized.
    ToggleMaximize,
}

/// What the title bar should display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleBarViewModel {
    /// Name of the open repository.
    pub repo_name: String,
    /// Selected inspector layout.
    pub layout: LayoutMode,
    /// Active color theme.
    pub theme: ThemeMode,
}
