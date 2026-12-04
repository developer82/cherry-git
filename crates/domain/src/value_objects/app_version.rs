//! The [`AppVersion`] value object: a semantic version of Cherry Git.

use std::cmp::Ordering;
use std::fmt;

use thiserror::Error;

/// A semantic version such as `1.2.3` or `1.3.0-beta.2`.
///
/// Parsing accepts an optional leading `v` (release tags are written
/// `v1.2.3`) and ignores build metadata (`+…`), which semantic versioning
/// excludes from precedence. Ordering follows semantic versioning: a
/// prerelease sorts before its release, and prerelease identifiers compare
/// numerically when both are numbers and as text otherwise.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AppVersion {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Vec<PrereleasePart>,
}

/// One dot-separated identifier of a prerelease (`beta`, `2`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum PrereleasePart {
    Number(u64),
    Text(String),
}

/// Why a version string is not a semantic version.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("`{0}` is not a version of the form MAJOR.MINOR.PATCH[-PRERELEASE]")]
pub struct AppVersionError(pub String);

impl AppVersion {
    /// The release version `major.minor.patch`.
    #[must_use]
    pub const fn new(major: u64, minor: u64, patch: u64) -> Self {
        Self {
            major,
            minor,
            patch,
            prerelease: Vec::new(),
        }
    }

    /// Parses `text`, such as `v1.2.3` or `1.3.0-beta.2`.
    ///
    /// # Errors
    ///
    /// Returns [`AppVersionError`] when `text` is not a semantic version.
    pub fn parse(text: &str) -> Result<Self, AppVersionError> {
        let invalid = || AppVersionError(text.to_owned());
        let trimmed = text.trim();
        let without_prefix = trimmed
            .strip_prefix('v')
            .or_else(|| trimmed.strip_prefix('V'))
            .unwrap_or(trimmed);
        let without_build = without_prefix
            .split_once('+')
            .map_or(without_prefix, |(version, _)| version);
        let (core, prerelease) = match without_build.split_once('-') {
            Some((core, prerelease)) => (core, Some(prerelease)),
            None => (without_build, None),
        };
        let mut numbers = core.split('.').map(parse_number);
        let (Some(Some(major)), Some(Some(minor)), Some(Some(patch)), None) = (
            numbers.next(),
            numbers.next(),
            numbers.next(),
            numbers.next(),
        ) else {
            return Err(invalid());
        };
        let prerelease = match prerelease {
            None => Vec::new(),
            Some(text) => text
                .split('.')
                .map(parse_prerelease_part)
                .collect::<Option<Vec<_>>>()
                .ok_or_else(invalid)?,
        };
        Ok(Self {
            major,
            minor,
            patch,
            prerelease,
        })
    }

    /// Whether this is a prerelease (beta) version.
    #[must_use]
    pub fn is_prerelease(&self) -> bool {
        !self.prerelease.is_empty()
    }
}

/// A non-empty run of ASCII digits without a leading zero.
fn parse_number(text: &str) -> Option<u64> {
    let digits_only = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let leading_zero = text.len() > 1 && text.starts_with('0');
    if digits_only && !leading_zero {
        text.parse().ok()
    } else {
        None
    }
}

fn parse_prerelease_part(text: &str) -> Option<PrereleasePart> {
    if text.is_empty()
        || !text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return None;
    }
    if text.bytes().all(|byte| byte.is_ascii_digit()) {
        return parse_number(text).map(PrereleasePart::Number);
    }
    Some(PrereleasePart::Text(text.to_owned()))
}

impl Ord for PrereleasePart {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => a.cmp(b),
            (Self::Number(_), Self::Text(_)) => Ordering::Less,
            (Self::Text(_), Self::Number(_)) => Ordering::Greater,
            (Self::Text(a), Self::Text(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PrereleasePart {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for AppVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.is_prerelease(), other.is_prerelease()) {
                (false, false) => Ordering::Equal,
                (true, false) => Ordering::Less,
                (false, true) => Ordering::Greater,
                (true, true) => self.prerelease.cmp(&other.prerelease),
            })
    }
}

impl PartialOrd for AppVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for AppVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}.{}.{}", self.major, self.minor, self.patch)?;
        for (index, part) in self.prerelease.iter().enumerate() {
            formatter.write_str(if index == 0 { "-" } else { "." })?;
            match part {
                PrereleasePart::Number(number) => write!(formatter, "{number}")?,
                PrereleasePart::Text(text) => formatter.write_str(text)?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> AppVersion {
        AppVersion::parse(text).expect("valid version")
    }

    #[test]
    fn parses_plain_and_tagged_versions() {
        assert_eq!(version("1.2.3").to_string(), "1.2.3");
        assert_eq!(version("v1.2.3").to_string(), "1.2.3");
        assert_eq!(version(" V0.10.0 ").to_string(), "0.10.0");
        assert_eq!(version("1.3.0-beta.2").to_string(), "1.3.0-beta.2");
    }

    #[test]
    fn ignores_build_metadata() {
        assert_eq!(version("1.2.3+abc"), version("1.2.3"));
        assert_eq!(version("1.2.3-rc.1+abc").to_string(), "1.2.3-rc.1");
    }

    #[test]
    fn rejects_malformed_versions() {
        for text in [
            "",
            "1",
            "1.2",
            "1.2.3.4",
            "a.b.c",
            "01.2.3",
            "1.2.3-",
            "1.2.3-beta..1",
            "1.2.3-b@d",
            "1.-2.3",
            "1.2.3-01",
        ] {
            assert_eq!(
                AppVersion::parse(text),
                Err(AppVersionError(text.to_owned())),
                "{text:?} should be rejected"
            );
        }
    }

    #[test]
    fn new_builds_a_release_version() {
        assert_eq!(AppVersion::new(1, 2, 3), version("1.2.3"));
        assert!(!AppVersion::new(1, 2, 3).is_prerelease());
    }

    #[test]
    fn detects_prereleases() {
        assert!(version("1.0.0-beta").is_prerelease());
        assert!(!version("1.0.0").is_prerelease());
    }

    #[test]
    fn orders_by_semantic_version_precedence() {
        let ordered = [
            "0.9.9",
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "1.0.1",
            "1.1.0",
            "2.0.0",
            "10.0.0",
        ];
        for pair in ordered.windows(2) {
            assert!(version(pair[0]) < version(pair[1]), "{pair:?}");
        }
    }

    #[test]
    fn equal_versions_compare_equal() {
        assert_eq!(version("v2.0.0").cmp(&version("2.0.0")), Ordering::Equal);
    }
}
