//! GitLab.com's public avatar lookup by email address.

use std::sync::Arc;

use cherry_git_application::{AvatarLookup, AvatarProvider, AvatarRequest};
use cherry_git_domain::AvatarSource;

use super::{AVATAR_SIZE, fetch_image, percent_encode, status_lookup};
use crate::networking::HttpClient;

/// Photos of GitLab.com accounts with a public email address.
///
/// GitLab answers with a Gravatar address for unknown emails; that is
/// treated as "no photo" here so the Gravatar source decides.
pub struct GitLabProvider {
    http: Arc<dyn HttpClient>,
}

impl GitLabProvider {
    /// Creates the source.
    #[must_use]
    pub fn new(http: Arc<dyn HttpClient>) -> Self {
        Self { http }
    }
}

/// Lookup URL for `email`.
fn lookup_url(email: &str) -> String {
    format!(
        "https://gitlab.com/api/v4/avatar?email={}&size={AVATAR_SIZE}",
        percent_encode(email)
    )
}

/// The account photo URL in a lookup response, unless it is a Gravatar or
/// placeholder image.
fn account_photo_url(body: &[u8]) -> Option<String> {
    let json: serde_json::Value = serde_json::from_slice(body).ok()?;
    let url = json.get("avatar_url")?.as_str()?;
    let host = url.strip_prefix("https://")?.split('/').next()?;
    let placeholder = host.ends_with("gravatar.com") || url.contains("no_avatar");
    (!placeholder).then(|| url.to_owned())
}

impl AvatarProvider for GitLabProvider {
    fn source(&self) -> AvatarSource {
        AvatarSource::GitLab
    }

    fn lookup(&self, request: &AvatarRequest) -> AvatarLookup {
        let response = match self.http.get(&lookup_url(&request.email), &[]) {
            Ok(response) => response,
            Err(error) => {
                tracing::debug!(%error, "GitLab avatar lookup failed");
                return AvatarLookup::Unavailable;
            }
        };
        if !response.is_success() {
            return status_lookup(&response);
        }
        match account_photo_url(&response.body) {
            Some(url) => fetch_image(&*self.http, &url, 0),
            None => AvatarLookup::NotFound,
        }
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::RemoteHost;

    use super::*;
    use crate::avatars::test_support::{FakeHttp, ok, png, status};

    const LOOKUP: &str = "https://gitlab.com/api/v4/avatar?email=ann%2Bx%40example.com&size=64";
    const PHOTO: &str = "https://gitlab.com/uploads/-/system/user/avatar/1/a.png";

    fn request() -> AvatarRequest {
        AvatarRequest {
            email: "ann+x@example.com".into(),
            remote: RemoteHost::Other,
            sample_commit: None,
        }
    }

    fn answer(url: &str) -> Vec<u8> {
        format!(r#"{{"avatar_url":"{url}"}}"#).into_bytes()
    }

    #[test]
    fn account_photos_are_downloaded() {
        let http = Arc::new(FakeHttp::with(&[
            (LOOKUP, ok(answer(PHOTO))),
            (PHOTO, ok(png(4, 4))),
        ]));
        let source = GitLabProvider::new(http.clone());
        assert_eq!(source.source(), AvatarSource::GitLab);
        assert!(matches!(source.lookup(&request()), AvatarLookup::Found(_)));
        assert_eq!(http.urls(), [LOOKUP, PHOTO]);
    }

    #[test]
    fn gravatar_and_placeholder_answers_mean_no_photo() {
        for url in [
            "https://secure.gravatar.com/avatar/abc?s=64&d=identicon",
            "https://gitlab.com/assets/no_avatar-1.png",
            "http://gitlab.com/uploads/a.png",
        ] {
            let http = Arc::new(FakeHttp::with(&[(LOOKUP, ok(answer(url)))]));
            let lookup = GitLabProvider::new(http.clone()).lookup(&request());
            assert_eq!(lookup, AvatarLookup::NotFound, "{url}");
            assert_eq!(http.urls().len(), 1);
        }
        let http = Arc::new(FakeHttp::with(&[(LOOKUP, ok(b"{}".to_vec()))]));
        assert_eq!(
            GitLabProvider::new(http).lookup(&request()),
            AvatarLookup::NotFound
        );
    }

    #[test]
    fn failures_map_to_lookup_results() {
        let offline = GitLabProvider::new(Arc::new(FakeHttp::default()));
        assert_eq!(offline.lookup(&request()), AvatarLookup::Unavailable);
        let http = Arc::new(FakeHttp::with(&[(LOOKUP, status(429))]));
        assert_eq!(
            GitLabProvider::new(http).lookup(&request()),
            AvatarLookup::Unavailable
        );
        let http = Arc::new(FakeHttp::with(&[(LOOKUP, status(404))]));
        assert_eq!(
            GitLabProvider::new(http).lookup(&request()),
            AvatarLookup::NotFound
        );
    }
}
