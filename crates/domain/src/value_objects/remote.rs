//! Validated names and URLs for new remotes.

use std::fmt;

use crate::value_objects::branch_name::{BranchName, BranchNameError};

/// A remote name git accepts, e.g. `origin`.
///
/// Git stores a remote's branches under `refs/remotes/<name>/`, so remote
/// names follow the same rules as branch names.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RemoteName(String);

impl RemoteName {
    /// Checks `text` with the branch name rules (whitespace is not
    /// trimmed: a space is never valid).
    ///
    /// # Errors
    ///
    /// The first rule `text` breaks.
    pub fn parse(text: &str) -> Result<Self, BranchNameError> {
        BranchName::parse(text).map(|name| Self(name.as_str().to_owned()))
    }

    /// The name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RemoteName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Why a text cannot be used as a remote URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteUrlError {
    /// The URL is empty (or only whitespace).
    Empty,
    /// The URL contains a control character or starts with `-` (git would
    /// read it as an option).
    Invalid,
}

impl fmt::Display for RemoteUrlError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "remote URL is empty",
            Self::Invalid => "remote URL contains a character git does not allow",
        })
    }
}

impl std::error::Error for RemoteUrlError {}

/// A remote location: a URL (`https://…`, `ssh://…`), scp-like address
/// (`git@host:path`), or local path. Git checks reachability, not this type.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct RemoteUrl(String);

impl RemoteUrl {
    /// Checks `text` after trimming surrounding whitespace.
    ///
    /// # Errors
    ///
    /// [`RemoteUrlError::Empty`] for blank text, [`RemoteUrlError::Invalid`]
    /// for control characters or a leading `-`.
    pub fn parse(text: &str) -> Result<Self, RemoteUrlError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(RemoteUrlError::Empty);
        }
        if text.starts_with('-') || text.chars().any(char::is_control) {
            return Err(RemoteUrlError::Invalid);
        }
        Ok(Self(text.to_owned()))
    }

    /// The URL.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

// URLs may embed credentials (`https://user:token@host`): keep them out of
// debug output and logs.
impl fmt::Debug for RemoteUrl {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("RemoteUrl(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_names_follow_branch_name_rules() {
        let name = RemoteName::parse("upstream").unwrap();
        assert_eq!(name.as_str(), "upstream");
        assert_eq!(name.to_string(), "upstream");
        assert_eq!(RemoteName::parse(""), Err(BranchNameError::Empty));
        assert_eq!(
            RemoteName::parse("my remote"),
            Err(BranchNameError::InvalidCharacter)
        );
        assert_eq!(
            RemoteName::parse("-x"),
            Err(BranchNameError::StartsWithDash)
        );
    }

    #[test]
    fn urls_are_trimmed_and_accept_common_forms() {
        for url in [
            "https://example.com/user/repo.git",
            "git@example.com:user/repo.git",
            "ssh://git@example.com/repo",
            "/srv/git/repo.git",
            "../other",
        ] {
            assert_eq!(RemoteUrl::parse(url).unwrap().as_str(), url);
        }
        assert_eq!(
            RemoteUrl::parse("  https://example.com/r  ")
                .unwrap()
                .as_str(),
            "https://example.com/r"
        );
    }

    #[test]
    fn rejects_blank_option_like_and_control_character_urls() {
        let cases = [
            ("", RemoteUrlError::Empty),
            ("   ", RemoteUrlError::Empty),
            ("--upload-pack=x", RemoteUrlError::Invalid),
            ("https://a\nb", RemoteUrlError::Invalid),
        ];
        for (url, error) in cases {
            assert_eq!(RemoteUrl::parse(url), Err(error), "{url:?}");
            assert!(!error.to_string().is_empty());
        }
    }

    #[test]
    fn debug_output_hides_the_url() {
        let url = RemoteUrl::parse("https://user:secret@example.com").unwrap();
        assert!(!format!("{url:?}").contains("secret"));
    }
}
