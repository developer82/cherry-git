//! The icon of the website at an author's email domain (a company logo for
//! work addresses).

use std::sync::Arc;

use cherry_git_application::{AvatarLookup, AvatarProvider, AvatarRequest};
use cherry_git_domain::{AvatarSource, favicon_domain};

use super::fetch_image;
use crate::networking::HttpClient;

/// Smallest icon used; tiny favicons look blurry when enlarged.
const MIN_ICON_SIZE: u32 = 32;

/// Icon files tried in order, largest usually first.
const ICON_PATHS: &[&str] = &["apple-touch-icon.png", "favicon.ico"];

/// Icons of public websites at email domains. Webmail, private, and
/// malformed domains are never contacted (see
/// [`cherry_git_domain::favicon_domain`]).
pub struct FaviconProvider {
    http: Arc<dyn HttpClient>,
}

impl FaviconProvider {
    /// Creates the source.
    #[must_use]
    pub fn new(http: Arc<dyn HttpClient>) -> Self {
        Self { http }
    }
}

impl AvatarProvider for FaviconProvider {
    fn source(&self) -> AvatarSource {
        AvatarSource::Favicon
    }

    fn lookup(&self, request: &AvatarRequest) -> AvatarLookup {
        let Some(domain) = favicon_domain(&request.email) else {
            return AvatarLookup::NotFound;
        };
        for path in ICON_PATHS {
            let url = format!("https://{domain}/{path}");
            if let found @ AvatarLookup::Found(_) = fetch_image(&*self.http, &url, MIN_ICON_SIZE) {
                return found;
            }
        }
        // Many email domains have no (reachable) website. Any failure means
        // "no icon", so such authors are remembered as missing instead of
        // being retried every session. When the network is down, the
        // earlier sources already report it.
        AvatarLookup::NotFound
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::RemoteHost;

    use super::*;
    use crate::avatars::test_support::{FakeHttp, ok, png, status};

    fn request(email: &str) -> AvatarRequest {
        AvatarRequest {
            email: email.into(),
            remote: RemoteHost::Other,
            sample_commit: None,
        }
    }

    #[test]
    fn touch_icon_is_preferred() {
        let http = Arc::new(FakeHttp::with(&[
            ("https://acme.com/apple-touch-icon.png", ok(png(180, 180))),
            ("https://acme.com/favicon.ico", ok(png(32, 32))),
        ]));
        let source = FaviconProvider::new(http.clone());
        assert_eq!(source.source(), AvatarSource::Favicon);
        assert!(matches!(
            source.lookup(&request("ann@acme.com")),
            AvatarLookup::Found(_)
        ));
        assert_eq!(http.urls(), ["https://acme.com/apple-touch-icon.png"]);
    }

    #[test]
    fn favicon_is_the_fallback_and_must_be_large_enough() {
        let http = Arc::new(FakeHttp::with(&[
            ("https://acme.com/apple-touch-icon.png", status(404)),
            ("https://acme.com/favicon.ico", ok(png(48, 48))),
            ("https://tiny.io/apple-touch-icon.png", status(404)),
            ("https://tiny.io/favicon.ico", ok(png(16, 16))),
        ]));
        let source = FaviconProvider::new(http);
        assert!(matches!(
            source.lookup(&request("a@acme.com")),
            AvatarLookup::Found(_)
        ));
        assert_eq!(source.lookup(&request("a@tiny.io")), AvatarLookup::NotFound);
    }

    #[test]
    fn webmail_domains_are_never_contacted() {
        let http = Arc::new(FakeHttp::default());
        let source = FaviconProvider::new(http.clone());
        assert_eq!(
            source.lookup(&request("ann@gmail.com")),
            AvatarLookup::NotFound
        );
        assert!(http.urls().is_empty());
    }

    #[test]
    fn unreachable_sites_have_no_icon() {
        let http = Arc::new(FakeHttp::default());
        let source = FaviconProvider::new(http.clone());
        assert_eq!(
            source.lookup(&request("ann@acme.com")),
            AvatarLookup::NotFound
        );
        assert_eq!(http.urls().len(), ICON_PATHS.len());
    }
}
