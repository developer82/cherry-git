//! Finding, downloading, and installing application updates from the
//! project's GitHub releases (see `docs/decisions/0030-auto-updates.md`).

mod download;
mod github_feed;
mod installer;

pub use download::HttpUpdateDownloader;
pub use github_feed::GitHubReleaseFeed;
pub use installer::{Extractor, InstallKind, Launcher, SystemUpdateInstaller};
