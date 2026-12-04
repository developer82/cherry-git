//! Published releases of Cherry Git and the update chosen from them.

use crate::value_objects::app_version::AppVersion;

/// A downloadable file attached to a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    /// File name, such as `cherry-git-1.2.0-macos-aarch64.zip`.
    pub name: String,
    /// HTTPS address the file downloads from.
    pub download_url: String,
    /// Size in bytes, as the release host reports it.
    pub size: u64,
}

/// A published (non-draft) release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// The release's version, from its tag.
    pub version: AppVersion,
    /// Whether the release host marks it as a prerelease (beta).
    pub prerelease: bool,
    /// The files attached to the release.
    pub assets: Vec<ReleaseAsset>,
}

/// A newer release that can be installed on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateCandidate {
    /// The version the update installs.
    pub version: AppVersion,
    /// The archive for this operating system and processor.
    pub archive: ReleaseAsset,
    /// The release's `SHA256SUMS` file, which lists the archive's checksum.
    pub checksums: ReleaseAsset,
}

/// A downloaded, verified update waiting to be installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingUpdate {
    /// The version the update installs.
    pub version: AppVersion,
    /// Where the downloaded archive is stored.
    pub archive_path: std::path::PathBuf,
    /// The archive's SHA-256 checksum, verified when it was downloaded.
    pub sha256: [u8; 32],
}
