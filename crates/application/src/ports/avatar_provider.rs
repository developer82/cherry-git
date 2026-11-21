//! Port for looking up a commit author's profile photo at one source.

use cherry_git_domain::{AvatarPhoto, AvatarSource, RemoteHost};

/// What to look up: an author, and the repository they were seen in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvatarRequest {
    /// Author email address, normalized with
    /// [`cherry_git_domain::normalize_email`].
    pub email: String,
    /// Where the repository's main remote is hosted.
    pub remote: RemoteHost,
    /// Full id of a commit by this author in that repository, for sources
    /// that look up authors by commit.
    pub sample_commit: Option<String>,
}

/// Result of asking one source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AvatarLookup {
    /// The source has a photo (already decoded and resized).
    Found(AvatarPhoto),
    /// The source answered: it has no photo for this author (or only an
    /// unusable image).
    NotFound,
    /// The source could not answer now (offline, rate-limited, server
    /// error). The author is not remembered as missing.
    Unavailable,
}

/// One place profile photos can be looked up.
///
/// Implementations block on the network; never call them on the UI thread.
/// They must be `Send + Sync` so several worker threads can share them.
pub trait AvatarProvider: Send + Sync {
    /// Which source this is.
    fn source(&self) -> AvatarSource;

    /// Looks up the photo for `request`.
    fn lookup(&self, request: &AvatarRequest) -> AvatarLookup;
}
