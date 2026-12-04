//! Lists the application's releases from the GitHub REST API.

use std::sync::Arc;

use cherry_git_application::{ReleaseFeed, UpdateError};
use cherry_git_domain::{AppVersion, Release, ReleaseAsset};
use serde_json::Value;

use crate::networking::HttpClient;

/// How many recent releases are read; older ones are never newer than the
/// newest of these.
const RELEASES_PER_PAGE: u32 = 20;

/// [`ReleaseFeed`] reading `https://api.github.com/repos/<owner>/<repo>/releases`
/// without authentication.
pub struct GitHubReleaseFeed {
    http: Arc<dyn HttpClient>,
    url: String,
}

impl GitHubReleaseFeed {
    /// A feed for the GitHub repository `owner/name`.
    #[must_use]
    pub fn new(http: Arc<dyn HttpClient>, repository: &str) -> Self {
        Self {
            http,
            url: format!(
                "https://api.github.com/repos/{repository}/releases?per_page={RELEASES_PER_PAGE}"
            ),
        }
    }
}

impl ReleaseFeed for GitHubReleaseFeed {
    fn releases(&self) -> Result<Vec<Release>, UpdateError> {
        let headers = [
            ("accept", "application/vnd.github+json"),
            ("x-github-api-version", "2022-11-28"),
        ];
        let response = self
            .http
            .get(&self.url, &headers)
            .map_err(|error| UpdateError::Unreachable(error.to_string()))?;
        let rate_limited = matches!(response.status, 403 | 429)
            && response.header("x-ratelimit-remaining") == Some("0");
        if rate_limited {
            return Err(UpdateError::RateLimited);
        }
        if !response.is_success() {
            return Err(UpdateError::Unreachable(format!(
                "HTTP status {}",
                response.status
            )));
        }
        parse_releases(&response.body)
    }
}

/// The published releases in a GitHub "list releases" answer. Drafts and
/// releases whose tag is not a version are left out.
fn parse_releases(body: &[u8]) -> Result<Vec<Release>, UpdateError> {
    let invalid = |reason: &str| UpdateError::InvalidResponse(reason.to_owned());
    let json: Value = serde_json::from_slice(body).map_err(|error| invalid(&error.to_string()))?;
    let entries = json.as_array().ok_or_else(|| invalid("not a list"))?;
    Ok(entries.iter().filter_map(parse_release).collect())
}

fn parse_release(entry: &Value) -> Option<Release> {
    if entry.get("draft").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let version = AppVersion::parse(entry.get("tag_name")?.as_str()?).ok()?;
    let prerelease = entry
        .get("prerelease")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let assets = entry
        .get("assets")
        .and_then(Value::as_array)
        .map(|assets| assets.iter().filter_map(parse_asset).collect())
        .unwrap_or_default();
    Some(Release {
        version,
        prerelease,
        assets,
    })
}

fn parse_asset(asset: &Value) -> Option<ReleaseAsset> {
    let download_url = asset.get("browser_download_url")?.as_str()?;
    if !download_url.starts_with("https://") {
        return None;
    }
    Some(ReleaseAsset {
        name: asset.get("name")?.as_str()?.to_owned(),
        download_url: download_url.to_owned(),
        size: asset.get("size").and_then(Value::as_u64).unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatars::test_support::{FakeHttp, ok, status};
    use crate::networking::HttpResponse;

    const URL: &str = "https://api.github.com/repos/owner/app/releases?per_page=20";

    fn feed(http: FakeHttp) -> (GitHubReleaseFeed, Arc<FakeHttp>) {
        let http = Arc::new(http);
        (GitHubReleaseFeed::new(http.clone(), "owner/app"), http)
    }

    const BODY: &str = r#"[
        {"tag_name": "v1.2.0-beta.1", "draft": false, "prerelease": true,
         "assets": [{"name": "SHA256SUMS", "size": 90,
                     "browser_download_url": "https://github.com/o/a/SHA256SUMS"},
                    {"name": "insecure.zip", "size": 1,
                     "browser_download_url": "http://example.com/insecure.zip"}]},
        {"tag_name": "v1.3.0", "draft": true, "prerelease": false, "assets": []},
        {"tag_name": "nightly", "draft": false, "prerelease": false, "assets": []},
        {"tag_name": "1.1.0"}
    ]"#;

    #[test]
    fn reads_published_releases_and_their_assets() {
        let (feed, http) = feed(FakeHttp::with(&[(URL, ok(BODY.as_bytes().to_vec()))]));
        let releases = feed.releases().unwrap();
        assert_eq!(releases.len(), 2, "drafts and non-version tags are skipped");
        assert_eq!(releases[0].version.to_string(), "1.2.0-beta.1");
        assert!(releases[0].prerelease);
        assert_eq!(
            releases[0].assets,
            [ReleaseAsset {
                name: "SHA256SUMS".into(),
                download_url: "https://github.com/o/a/SHA256SUMS".into(),
                size: 90,
            }],
            "only HTTPS assets are kept"
        );
        assert_eq!(releases[1].version.to_string(), "1.1.0");
        assert!(!releases[1].prerelease);
        assert!(releases[1].assets.is_empty());
        assert_eq!(http.urls(), [URL]);
        assert!(
            http.headers(0)
                .contains(&("accept".into(), "application/vnd.github+json".into()))
        );
    }

    #[test]
    fn rate_limits_are_reported() {
        let limited = HttpResponse {
            status: 403,
            headers: vec![("x-ratelimit-remaining".into(), "0".into())],
            body: Vec::new(),
        };
        let (feed, _) = feed(FakeHttp::with(&[(URL, limited)]));
        assert_eq!(feed.releases(), Err(UpdateError::RateLimited));
    }

    #[test]
    fn http_and_network_failures_are_unreachable() {
        let (feed_404, _) = feed(FakeHttp::with(&[(URL, status(404))]));
        assert_eq!(
            feed_404.releases(),
            Err(UpdateError::Unreachable("HTTP status 404".into()))
        );
        let (offline, _) = feed(FakeHttp::default());
        assert!(matches!(
            offline.releases(),
            Err(UpdateError::Unreachable(_))
        ));
    }

    #[test]
    fn malformed_answers_are_invalid() {
        for body in ["{}", "not json"] {
            let (feed, _) = feed(FakeHttp::with(&[(URL, ok(body.as_bytes().to_vec()))]));
            assert!(matches!(
                feed.releases(),
                Err(UpdateError::InvalidResponse(_))
            ));
        }
    }
}
