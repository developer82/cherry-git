//! Ports for the About dialog: the computer the app runs on, the bundled
//! release notes and third-party licenses, and the log folder.

use std::path::PathBuf;

use cherry_git_domain::{LicenseText, ReleaseNotes, SystemInfo, ThirdPartyComponent};

/// Describes the operating system and runtime.
pub trait SystemInfoProvider: Send + Sync {
    /// The computer and runtime; `language` is left for the caller.
    /// May run a short OS query; call it off the UI thread.
    fn system_info(&self) -> SystemInfo;
}

/// The release notes shipped with the application.
pub trait ReleaseNotesSource: Send + Sync {
    /// Every bundled release's notes, in any order.
    fn release_notes(&self) -> Vec<ReleaseNotes>;
}

/// The third-party components shipped with the application and their
/// license texts.
pub trait LicenseCatalog: Send + Sync {
    /// The application's own license.
    fn own_license(&self) -> LicenseText;
    /// Every shipped third-party component, in any order.
    fn components(&self) -> Vec<ThirdPartyComponent>;
    /// The license text with identifier `id`, if bundled.
    fn text(&self, id: &str) -> Option<LicenseText>;
}

/// Where the application writes its log files.
pub trait LogLocation: Send + Sync {
    /// The folder holding the log files, or `None` when logs are not
    /// written to files (the folder could not be created).
    fn log_folder(&self) -> Option<PathBuf>;
}
