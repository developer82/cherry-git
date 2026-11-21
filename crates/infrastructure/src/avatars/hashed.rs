//! Gravatar and Libravatar: photos addressed by the email's SHA-256 hash.

use std::sync::Arc;

use cherry_git_application::{AvatarLookup, AvatarProvider, AvatarRequest};
use cherry_git_domain::AvatarSource;

use super::{AVATAR_SIZE, fetch_image, sha256_hex};
use crate::networking::HttpClient;

/// A service serving photos at `…/avatar/<sha256 of email>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HashedAvatarService {
    /// gravatar.com.
    Gravatar,
    /// libravatar.org (federated; falls back to its own storage).
    Libravatar,
}

impl HashedAvatarService {
    fn base_url(self) -> &'static str {
        match self {
            Self::Gravatar => "https://gravatar.com/avatar/",
            Self::Libravatar => "https://seccdn.libravatar.org/avatar/",
        }
    }

    fn source(self) -> AvatarSource {
        match self {
            Self::Gravatar => AvatarSource::Gravatar,
            Self::Libravatar => AvatarSource::Libravatar,
        }
    }
}

/// Photos from a [`HashedAvatarService`]. Only the hash of the email
/// address is sent; `d=404` makes the service answer 404 instead of a
/// generated placeholder when it has no photo.
pub struct HashedAvatarProvider {
    service: HashedAvatarService,
    http: Arc<dyn HttpClient>,
}

impl HashedAvatarProvider {
    /// Creates the source for `service`.
    #[must_use]
    pub fn new(service: HashedAvatarService, http: Arc<dyn HttpClient>) -> Self {
        Self { service, http }
    }

    fn photo_url(&self, email: &str) -> String {
        format!(
            "{}{}?s={AVATAR_SIZE}&d=404",
            self.service.base_url(),
            sha256_hex(email)
        )
    }
}

impl AvatarProvider for HashedAvatarProvider {
    fn source(&self) -> AvatarSource {
        self.service.source()
    }

    fn lookup(&self, request: &AvatarRequest) -> AvatarLookup {
        fetch_image(&*self.http, &self.photo_url(&request.email), 0)
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::RemoteHost;

    use super::*;
    use crate::avatars::test_support::{FakeHttp, ok, png, status};

    // SHA-256 of "abc".
    const HASH: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    fn request() -> AvatarRequest {
        AvatarRequest {
            email: "abc".into(),
            remote: RemoteHost::Other,
            sample_commit: None,
        }
    }

    #[test]
    fn photos_are_requested_by_hash() {
        let gravatar = format!("https://gravatar.com/avatar/{HASH}?s=64&d=404");
        let libravatar = format!("https://seccdn.libravatar.org/avatar/{HASH}?s=64&d=404");
        let http = Arc::new(FakeHttp::with(&[
            (gravatar.as_str(), ok(png(4, 4))),
            (libravatar.as_str(), status(404)),
        ]));
        let source = HashedAvatarProvider::new(HashedAvatarService::Gravatar, http.clone());
        assert_eq!(source.source(), AvatarSource::Gravatar);
        assert!(matches!(source.lookup(&request()), AvatarLookup::Found(_)));

        let source = HashedAvatarProvider::new(HashedAvatarService::Libravatar, http.clone());
        assert_eq!(source.source(), AvatarSource::Libravatar);
        assert_eq!(source.lookup(&request()), AvatarLookup::NotFound);
        assert_eq!(http.urls(), [gravatar, libravatar]);
    }
}
