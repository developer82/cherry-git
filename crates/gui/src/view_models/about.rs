//! View models for the About dialog and its Changelog and Open Source
//! Licenses dialogs.

/// A project link shown as an icon in the About dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AboutLinkKind {
    /// The official website.
    Website,
    /// The source repository.
    Repository,
    /// User documentation.
    Documentation,
    /// The support email address (a `mailto:` link).
    SupportEmail,
    /// A form to request a feature.
    FeatureRequest,
}

/// One link of the About dialog's links row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutLinkView {
    /// What the link is (its icon and name).
    pub kind: AboutLinkKind,
    /// The address it opens.
    pub url: String,
    /// The address as shown: without its scheme or a trailing slash.
    pub display: String,
}

/// What the About dialog shows; empty strings are not shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AboutViewModel {
    /// The application's name.
    pub name: String,
    /// The running version.
    pub version: String,
    /// Build identifier.
    pub build_number: String,
    /// UTC build date.
    pub build_date: String,
    /// Copyright year(s).
    pub copyright_year: String,
    /// Copyright holder.
    pub developer: String,
    /// Operating system name.
    pub os_name: String,
    /// Operating system release.
    pub os_version: String,
    /// Processor architecture.
    pub architecture: String,
    /// Compiler the app was built with.
    pub runtime: String,
    /// UI framework.
    pub framework: String,
    /// Build profile.
    pub build_profile: String,
    /// Interface language.
    pub language: String,
    /// Whether the system information has been read.
    pub system_loaded: bool,
    /// The links row.
    pub links: Vec<AboutLinkView>,
    /// Report a Bug's address.
    pub bug_report_url: String,
    /// The privacy policy.
    pub privacy_url: String,
    /// The terms of use.
    pub terms_url: String,
    /// Whether Open Logs Folder is offered.
    pub has_log_folder: bool,
}

/// The outcome of a Support action, shown under the Support buttons for a
/// few seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AboutStatus {
    /// Nothing to report.
    #[default]
    None,
    /// The system information was copied.
    Copied,
    /// The clipboard could not be written.
    CopyFailed,
    /// The browser or mail program could not be started.
    LinkFailed,
    /// The file manager could not show the log folder.
    LogsFailed,
}

/// The update workflow as the About dialog shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AboutUpdateState {
    /// Check for Updates.
    #[default]
    Idle,
    /// Checking, with a spinner.
    Checking,
    /// The last check found nothing newer.
    UpToDate,
    /// The last check failed.
    Failed,
    /// This copy cannot update itself.
    Unsupported,
    /// A newer version can be downloaded.
    Available,
    /// The update is downloading.
    Downloading,
    /// The update is ready to install.
    Ready,
    /// The update is installing.
    Installing,
}

/// The About dialog's update row.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AboutUpdateView {
    /// What to show.
    pub state: AboutUpdateState,
    /// The version the update installs (empty when none).
    pub version: String,
    /// Download progress from 0 to 100.
    pub percent: u8,
}

/// One component in the Open Source Licenses list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LicenseRowView {
    /// Package name.
    pub name: String,
    /// Shipped version.
    pub version: String,
    /// License expression.
    pub license: String,
    /// Repository or homepage (empty when none).
    pub homepage: String,
}
