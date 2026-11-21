//! The [`StartupView`] value object.

/// What the application shows when it starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StartupView {
    /// The Welcome screen, with no repository open.
    #[default]
    WelcomeScreen,
    /// The most recently used repository, or the Welcome screen when there
    /// is none or it cannot be opened.
    LatestRepository,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_the_welcome_screen() {
        assert_eq!(StartupView::default(), StartupView::WelcomeScreen);
    }
}
