//! View model for the home screen.

/// What the home screen should display.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum HomeViewModel {
    /// The greeting is being loaded.
    #[default]
    Loading,
    /// The greeting is ready to display.
    Ready {
        /// Greeting text to show.
        greeting: String,
    },
    /// The greeting could not be loaded. The UI shows a localized message.
    Failed,
}
