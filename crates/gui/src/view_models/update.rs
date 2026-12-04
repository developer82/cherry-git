//! View model for the title bar's application update status.

/// What the title bar shows about application updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UpdateIndicator {
    /// Nothing.
    #[default]
    Hidden,
    /// "Checking for updates…" with a spinner.
    Checking,
    /// The Update button.
    Available,
    /// "Downloading update… NN%".
    Downloading,
    /// The Update Now button.
    Ready,
    /// "Installing update…".
    Installing,
}

/// The title bar's update status.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateStatusViewModel {
    /// What to show.
    pub indicator: UpdateIndicator,
    /// Download progress from 0 to 100.
    pub percent: u8,
    /// The version the update installs (empty when none is known).
    pub version: String,
}
