//! Online sources of commit authors' profile photos, implementing the
//! application's [`AvatarProvider`] port.
//!
//! Every downloaded image is untrusted: it is decoded with size limits,
//! cropped to a centered square, and resized to [`AVATAR_SIZE`] pixels, so
//! only clean RGBA pixels leave this module (and reach the cache).

mod favicon;
mod github;
mod gitlab;
mod hashed;

use std::io::Cursor;
use std::sync::Arc;

use cherry_git_application::{AvatarLookup, AvatarProvider, WallClock};
use cherry_git_domain::AvatarPhoto;
use image::imageops::FilterType;
use image::{ImageReader, Limits};
use sha2::{Digest, Sha256};

use crate::networking::{HttpClient, HttpResponse};

pub use favicon::FaviconProvider;
pub use github::{GitHubCommitProvider, GitHubNoreplyProvider};
pub use gitlab::GitLabProvider;
pub use hashed::{HashedAvatarProvider, HashedAvatarService};

/// Width and height of every stored photo, in pixels (2× the largest
/// avatar shown, for high-DPI displays).
pub const AVATAR_SIZE: u32 = 64;

/// Largest image dimension accepted for decoding.
const MAX_SOURCE_DIMENSION: u32 = 2048;

/// Most memory the decoder may allocate.
const MAX_DECODE_ALLOCATION: u64 = 32 * 1024 * 1024;

/// Every online source, sharing `http`; the order does not matter (the
/// lookup order is a domain rule).
#[must_use]
pub fn avatar_providers(
    http: Arc<dyn HttpClient>,
    clock: Arc<dyn WallClock>,
) -> Vec<Arc<dyn AvatarProvider>> {
    vec![
        Arc::new(GitHubNoreplyProvider::new(Arc::clone(&http))),
        Arc::new(GitHubCommitProvider::new(Arc::clone(&http), clock)),
        Arc::new(GitLabProvider::new(Arc::clone(&http))),
        Arc::new(HashedAvatarProvider::new(
            HashedAvatarService::Gravatar,
            Arc::clone(&http),
        )),
        Arc::new(HashedAvatarProvider::new(
            HashedAvatarService::Libravatar,
            Arc::clone(&http),
        )),
        Arc::new(FaviconProvider::new(http)),
    ]
}

/// Decodes `bytes` (PNG, JPEG, GIF, ICO, WebP, or BMP) into a square
/// [`AVATAR_SIZE`] photo, or `None` if they are not a readable image within
/// the size limits or smaller than `min_size` on either side.
#[must_use]
pub fn normalize_image(bytes: &[u8], min_size: u32) -> Option<AvatarPhoto> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SOURCE_DIMENSION);
    limits.max_image_height = Some(MAX_SOURCE_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_ALLOCATION);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    let (width, height) = (image.width(), image.height());
    if width < min_size.max(1) || height < min_size.max(1) {
        return None;
    }
    let side = width.min(height);
    let square = image.crop_imm((width - side) / 2, (height - side) / 2, side, side);
    let resized = square
        .resize_exact(AVATAR_SIZE, AVATAR_SIZE, FilterType::Triangle)
        .to_rgba8();
    AvatarPhoto::new(AVATAR_SIZE, AVATAR_SIZE, resized.into_raw()).ok()
}

/// Lowercase hexadecimal SHA-256 of `text`.
#[must_use]
pub fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut hex, byte| {
            use std::fmt::Write as _;
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

/// `text` percent-encoded for a URL query value (only unreserved
/// characters are kept).
#[must_use]
pub(crate) fn percent_encode(text: &str) -> String {
    text.bytes().fold(String::new(), |mut encoded, byte| {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            use std::fmt::Write as _;
            let _ = write!(encoded, "%{byte:02X}");
        }
        encoded
    })
}

/// Downloads the image at `url` and maps the outcome to a lookup result:
/// a readable image is found; 404/410 or an unreadable image means none;
/// network failures, rate limits, and server errors mean unavailable.
pub(crate) fn fetch_image(http: &dyn HttpClient, url: &str, min_size: u32) -> AvatarLookup {
    match http.get(url, &[]) {
        Ok(response) if response.is_success() => normalize_image(&response.body, min_size)
            .map_or(AvatarLookup::NotFound, AvatarLookup::Found),
        Ok(response) => status_lookup(&response),
        Err(error) => {
            tracing::debug!(%error, "author photo request failed");
            AvatarLookup::Unavailable
        }
    }
}

/// Lookup result of an unsuccessful response: rate limits (403/429) and
/// server errors are temporary; other client errors mean "no photo".
pub(crate) fn status_lookup(response: &HttpResponse) -> AvatarLookup {
    match response.status {
        403 | 408 | 429 | 500.. => AvatarLookup::Unavailable,
        _ => AvatarLookup::NotFound,
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use std::collections::HashMap;
    use std::sync::Mutex;

    use image::{ImageFormat, Rgba, RgbaImage};

    use crate::networking::{HttpClient, HttpError, HttpResponse};

    /// PNG of a `width` × `height` image of one color.
    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let image = RgbaImage::from_pixel(width, height, Rgba([200, 10, 10, 255]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    /// A successful response with `body`.
    pub(crate) fn ok(body: Vec<u8>) -> HttpResponse {
        HttpResponse {
            status: 200,
            headers: Vec::new(),
            body,
        }
    }

    /// An empty response with `status`.
    pub(crate) fn status(status: u16) -> HttpResponse {
        HttpResponse {
            status,
            ..HttpResponse::default()
        }
    }

    /// A recorded request: URL and headers.
    type Request = (String, Vec<(String, String)>);

    /// Fake HTTP: answers by URL (unknown URLs fail as if offline) and
    /// records requests.
    #[derive(Default)]
    pub(crate) struct FakeHttp {
        pub responses: HashMap<String, HttpResponse>,
        pub requests: Mutex<Vec<Request>>,
    }

    impl FakeHttp {
        pub(crate) fn with(responses: &[(&str, HttpResponse)]) -> Self {
            Self {
                responses: responses
                    .iter()
                    .map(|(url, response)| ((*url).to_owned(), response.clone()))
                    .collect(),
                requests: Mutex::default(),
            }
        }

        /// Requested URLs, in order.
        pub(crate) fn urls(&self) -> Vec<String> {
            self.requests
                .lock()
                .unwrap()
                .iter()
                .map(|(url, _)| url.clone())
                .collect()
        }

        /// Headers of the request at `index`.
        pub(crate) fn headers(&self, index: usize) -> Vec<(String, String)> {
            self.requests.lock().unwrap()[index].1.clone()
        }
    }

    impl HttpClient for FakeHttp {
        fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, HttpError> {
            self.requests.lock().unwrap().push((
                url.to_owned(),
                headers
                    .iter()
                    .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                    .collect(),
            ));
            self.responses
                .get(url)
                .cloned()
                .ok_or_else(|| HttpError("offline".to_owned()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::{FakeHttp, ok, png, status};
    use super::*;

    #[test]
    fn images_are_cropped_square_and_resized() {
        let photo = normalize_image(&png(300, 200), 0).unwrap();
        assert_eq!((photo.width(), photo.height()), (AVATAR_SIZE, AVATAR_SIZE));
        assert_eq!(&photo.rgba()[..4], &[200, 10, 10, 255]);
    }

    #[test]
    fn small_images_can_be_rejected() {
        assert!(normalize_image(&png(16, 16), 32).is_none());
        assert!(normalize_image(&png(32, 40), 32).is_some());
    }

    #[test]
    fn garbage_and_oversized_images_are_rejected() {
        assert!(normalize_image(b"<svg></svg>", 0).is_none());
        assert!(normalize_image(&[], 0).is_none());
        assert!(normalize_image(&png(MAX_SOURCE_DIMENSION + 1, 1), 0).is_none());
    }

    #[test]
    fn sha256_is_lowercase_hex() {
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn query_values_are_percent_encoded() {
        assert_eq!(percent_encode("a+b@x.io"), "a%2Bb%40x.io");
        assert_eq!(percent_encode("Az09-._~ /&"), "Az09-._~%20%2F%26");
    }

    #[test]
    fn fetched_images_map_to_lookup_results() {
        let http = FakeHttp::with(&[
            ("https://img/ok", ok(png(8, 8))),
            ("https://img/bad", ok(b"nope".to_vec())),
            ("https://img/gone", status(404)),
            ("https://img/limited", status(429)),
            ("https://img/forbidden", status(403)),
            ("https://img/broken", status(503)),
            ("https://img/teapot", status(418)),
        ]);
        assert!(matches!(
            fetch_image(&http, "https://img/ok", 0),
            AvatarLookup::Found(_)
        ));
        for (url, expected) in [
            ("https://img/bad", AvatarLookup::NotFound),
            ("https://img/gone", AvatarLookup::NotFound),
            ("https://img/teapot", AvatarLookup::NotFound),
            ("https://img/limited", AvatarLookup::Unavailable),
            ("https://img/forbidden", AvatarLookup::Unavailable),
            ("https://img/broken", AvatarLookup::Unavailable),
            ("https://img/offline", AvatarLookup::Unavailable),
        ] {
            assert_eq!(fetch_image(&http, url, 0), expected, "{url}");
        }
    }

    #[test]
    fn every_source_is_provided_once() {
        use cherry_git_domain::{AvatarSource, RemoteHost, avatar_sources};

        struct Clock;
        impl WallClock for Clock {
            fn now(&self) -> std::time::SystemTime {
                std::time::SystemTime::UNIX_EPOCH
            }
        }
        let providers = avatar_providers(Arc::new(FakeHttp::default()), Arc::new(Clock));
        let mut sources: Vec<AvatarSource> = providers.iter().map(|p| p.source()).collect();
        let all = avatar_sources(&RemoteHost::GitHub {
            owner: "o".into(),
            repository: "r".into(),
        });
        sources.sort_by_key(|source| all.iter().position(|s| s == source));
        assert_eq!(sources, all);
    }
}
