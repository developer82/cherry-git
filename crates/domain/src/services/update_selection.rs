//! Choosing which release, if any, updates this copy of Cherry Git.
//!
//! Release assets follow a naming convention (see
//! `docs/decisions/0030-auto-updates.md`):
//! `cherry-git-<version>-<os>-<arch>.<ext>`, plus a `SHA256SUMS` file that
//! lists each archive's checksum.

use crate::entities::release::{Release, ReleaseAsset, UpdateCandidate};
use crate::value_objects::app_version::AppVersion;

/// Name of the checksum file every installable release must carry.
pub const CHECKSUMS_ASSET_NAME: &str = "SHA256SUMS";

/// An operating system that release archives are built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateOs {
    /// macOS: a zipped `Cherry Git.app` bundle.
    MacOs,
    /// Windows: a zip holding `cherry-git.exe`.
    Windows,
    /// Linux: a gzipped tarball holding `cherry-git`.
    Linux,
}

impl UpdateOs {
    /// The `<os>` part of an archive name.
    #[must_use]
    pub fn asset_label(self) -> &'static str {
        match self {
            Self::MacOs => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
        }
    }

    /// The archive's file extension, without the leading dot.
    #[must_use]
    pub fn archive_extension(self) -> &'static str {
        match self {
            Self::MacOs | Self::Windows => "zip",
            Self::Linux => "tar.gz",
        }
    }
}

/// A processor architecture that release archives are built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateArch {
    /// 64-bit ARM (Apple silicon, ARM PCs).
    Aarch64,
    /// 64-bit Intel/AMD.
    X86_64,
}

impl UpdateArch {
    /// The `<arch>` part of an archive name.
    #[must_use]
    pub fn asset_label(self) -> &'static str {
        match self {
            Self::Aarch64 => "aarch64",
            Self::X86_64 => "x86_64",
        }
    }
}

/// The operating system and processor this copy of Cherry Git runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateTarget {
    /// The operating system.
    pub os: UpdateOs,
    /// The processor architecture.
    pub arch: UpdateArch,
}

/// The archive name for `version` on `target`, such as
/// `cherry-git-1.2.0-macos-aarch64.zip`.
#[must_use]
pub fn asset_name(version: &AppVersion, target: UpdateTarget) -> String {
    format!(
        "cherry-git-{version}-{}-{}.{}",
        target.os.asset_label(),
        target.arch.asset_label(),
        target.os.archive_extension()
    )
}

/// The newest release newer than `current` that can be installed on
/// `target`, or `None` when this copy is up to date.
///
/// Prereleases are considered only with `include_beta`, so a beta user
/// also receives newer stable releases. A release counts only when it has
/// both this target's archive and a `SHA256SUMS` file.
#[must_use]
pub fn select_update(
    current: &AppVersion,
    releases: &[Release],
    include_beta: bool,
    target: UpdateTarget,
) -> Option<UpdateCandidate> {
    releases
        .iter()
        .filter(|release| include_beta || !(release.prerelease || release.version.is_prerelease()))
        .filter(|release| release.version > *current)
        .filter_map(|release| candidate(release, target))
        .max_by(|a, b| a.version.cmp(&b.version))
}

fn candidate(release: &Release, target: UpdateTarget) -> Option<UpdateCandidate> {
    let archive_name = asset_name(&release.version, target);
    let find = |name: &str| -> Option<ReleaseAsset> {
        release
            .assets
            .iter()
            .find(|asset| asset.name == name)
            .cloned()
    };
    Some(UpdateCandidate {
        version: release.version.clone(),
        archive: find(&archive_name)?,
        checksums: find(CHECKSUMS_ASSET_NAME)?,
    })
}

/// The SHA-256 checksum of `file_name` in a `SHA256SUMS` file.
///
/// Lines have the form `<64 hex digits>  <file name>` (as `sha256sum` and
/// `shasum -a 256` write them); a `*` before the name (binary mode) is
/// accepted. Returns `None` when the file is not listed or its checksum is
/// malformed.
#[must_use]
pub fn parse_sha256sums(text: &str, file_name: &str) -> Option<[u8; 32]> {
    text.lines().find_map(|line| {
        let (hex, name) = line.trim().split_once(char::is_whitespace)?;
        let name = name.trim_start();
        let name = name.strip_prefix('*').unwrap_or(name);
        (name == file_name).then(|| decode_sha256(hex)).flatten()
    })
}

/// Decodes 64 hex digits into a SHA-256 checksum.
#[must_use]
pub fn decode_sha256(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    let mut checksum = [0_u8; 32];
    for (index, byte) in checksum.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[index * 2..index * 2 + 2], 16).ok()?;
    }
    Some(checksum)
}

/// Writes a SHA-256 checksum as 64 lowercase hex digits.
#[must_use]
pub fn encode_sha256(checksum: &[u8; 32]) -> String {
    checksum.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC_ARM: UpdateTarget = UpdateTarget {
        os: UpdateOs::MacOs,
        arch: UpdateArch::Aarch64,
    };

    fn version(text: &str) -> AppVersion {
        AppVersion::parse(text).expect("valid version")
    }

    fn asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.to_owned(),
            download_url: format!("https://example.com/{name}"),
            size: 10,
        }
    }

    fn release(tag: &str, prerelease: bool, target: UpdateTarget) -> Release {
        let version = version(tag);
        Release {
            assets: vec![
                asset(&asset_name(&version, target)),
                asset(CHECKSUMS_ASSET_NAME),
            ],
            version,
            prerelease,
        }
    }

    #[test]
    fn asset_names_follow_the_convention() {
        let v = version("1.2.0-beta.1");
        assert_eq!(
            asset_name(&v, MAC_ARM),
            "cherry-git-1.2.0-beta.1-macos-aarch64.zip"
        );
        let windows = UpdateTarget {
            os: UpdateOs::Windows,
            arch: UpdateArch::X86_64,
        };
        assert_eq!(
            asset_name(&v, windows),
            "cherry-git-1.2.0-beta.1-windows-x86_64.zip"
        );
        let linux = UpdateTarget {
            os: UpdateOs::Linux,
            arch: UpdateArch::X86_64,
        };
        assert_eq!(
            asset_name(&v, linux),
            "cherry-git-1.2.0-beta.1-linux-x86_64.tar.gz"
        );
    }

    #[test]
    fn picks_the_newest_newer_stable_release() {
        let releases = [
            release("1.1.0", false, MAC_ARM),
            release("1.3.0", false, MAC_ARM),
            release("1.2.0", false, MAC_ARM),
        ];
        let update = select_update(&version("1.0.0"), &releases, false, MAC_ARM);
        assert_eq!(update.map(|u| u.version), Some(version("1.3.0")));
    }

    #[test]
    fn up_to_date_when_nothing_is_newer() {
        let releases = [
            release("1.0.0", false, MAC_ARM),
            release("0.9.0", false, MAC_ARM),
        ];
        assert_eq!(
            select_update(&version("1.0.0"), &releases, false, MAC_ARM),
            None
        );
        assert_eq!(select_update(&version("1.0.0"), &[], true, MAC_ARM), None);
    }

    #[test]
    fn prereleases_need_the_beta_setting() {
        let releases = [
            release("1.1.0", false, MAC_ARM),
            release("1.2.0-beta.1", true, MAC_ARM),
        ];
        let stable = select_update(&version("1.0.0"), &releases, false, MAC_ARM);
        assert_eq!(stable.map(|u| u.version), Some(version("1.1.0")));
        let beta = select_update(&version("1.0.0"), &releases, true, MAC_ARM);
        assert_eq!(beta.map(|u| u.version), Some(version("1.2.0-beta.1")));
    }

    #[test]
    fn a_prerelease_version_counts_as_beta_even_without_the_flag() {
        let releases = [release("1.2.0-rc.1", false, MAC_ARM)];
        assert_eq!(
            select_update(&version("1.0.0"), &releases, false, MAC_ARM),
            None
        );
    }

    #[test]
    fn beta_users_receive_the_final_release() {
        let releases = [
            release("1.2.0-beta.1", true, MAC_ARM),
            release("1.2.0", false, MAC_ARM),
        ];
        let update = select_update(&version("1.2.0-beta.1"), &releases, true, MAC_ARM);
        assert_eq!(update.map(|u| u.version), Some(version("1.2.0")));
    }

    #[test]
    fn skips_releases_without_this_targets_archive_or_checksums() {
        let other_target = UpdateTarget {
            os: UpdateOs::Linux,
            arch: UpdateArch::X86_64,
        };
        let mut no_checksums = release("1.3.0", false, MAC_ARM);
        no_checksums
            .assets
            .retain(|asset| asset.name != CHECKSUMS_ASSET_NAME);
        let releases = [
            release("1.4.0", false, other_target),
            no_checksums,
            release("1.2.0", false, MAC_ARM),
        ];
        let update = select_update(&version("1.0.0"), &releases, false, MAC_ARM)
            .expect("1.2.0 is installable");
        assert_eq!(update.version, version("1.2.0"));
        assert_eq!(update.archive.name, "cherry-git-1.2.0-macos-aarch64.zip");
        assert_eq!(update.checksums.name, CHECKSUMS_ASSET_NAME);
    }

    #[test]
    fn finds_a_files_checksum() {
        let hash_a = "a".repeat(64);
        let hash_b = "0123456789abcdef".repeat(4);
        let text = format!("{hash_a}  other.zip\n{hash_b} *wanted.zip\n");
        let checksum = parse_sha256sums(&text, "wanted.zip").expect("listed");
        assert_eq!(encode_sha256(&checksum), hash_b);
        assert_eq!(parse_sha256sums(&text, "missing.zip"), None);
    }

    #[test]
    fn rejects_malformed_checksums() {
        assert_eq!(parse_sha256sums("abc  wanted.zip", "wanted.zip"), None);
        let not_hex = "g".repeat(64);
        assert_eq!(
            parse_sha256sums(&format!("{not_hex}  wanted.zip"), "wanted.zip"),
            None
        );
        assert_eq!(parse_sha256sums("", "wanted.zip"), None);
        assert_eq!(decode_sha256(&"é".repeat(32)), None);
    }

    #[test]
    fn checksums_round_trip_through_hex() {
        let checksum: [u8; 32] = std::array::from_fn(|i| u8::try_from(i * 7).unwrap_or(0));
        assert_eq!(decode_sha256(&encode_sha256(&checksum)), Some(checksum));
    }
}
