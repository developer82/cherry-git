//! GitHub photo sources: private commit addresses, and the account that
//! authored a commit of a github.com repository.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use cherry_git_application::{AvatarLookup, AvatarProvider, AvatarRequest, WallClock};
use cherry_git_domain::{AvatarSource, GitHubNoreply, RemoteHost, github_noreply};

use super::{AVATAR_SIZE, fetch_image, status_lookup};
use crate::networking::{HttpClient, HttpResponse};

/// How long to wait after a rate limit without a reset time.
const DEFAULT_RATE_LIMIT_PAUSE: Duration = Duration::from_secs(60 * 60);

/// Photos of `…@users.noreply.github.com` authors: the address names the
/// account, so the photo is downloaded without an API call.
pub struct GitHubNoreplyProvider {
    http: Arc<dyn HttpClient>,
}

impl GitHubNoreplyProvider {
    /// Creates the source.
    #[must_use]
    pub fn new(http: Arc<dyn HttpClient>) -> Self {
        Self { http }
    }
}

/// Photo URL of the account named by a private commit address.
fn noreply_photo_url(account: &GitHubNoreply) -> String {
    match account {
        GitHubNoreply::UserId(id) => {
            format!("https://avatars.githubusercontent.com/u/{id}?s={AVATAR_SIZE}")
        }
        GitHubNoreply::Login(login) => {
            format!("https://github.com/{login}.png?size={AVATAR_SIZE}")
        }
    }
}

impl AvatarProvider for GitHubNoreplyProvider {
    fn source(&self) -> AvatarSource {
        AvatarSource::GitHubNoreply
    }

    fn lookup(&self, request: &AvatarRequest) -> AvatarLookup {
        match github_noreply(&request.email) {
            Some(account) => fetch_image(&*self.http, &noreply_photo_url(&account), 0),
            None => AvatarLookup::NotFound,
        }
    }
}

/// What the commit lookup learned during this session.
#[derive(Default)]
struct GitHubState {
    /// No API calls until then (anonymous rate limit reached).
    paused_until: Option<SystemTime>,
    /// Repositories the API does not show (private, deleted, renamed).
    hidden: HashSet<(String, String)>,
}

/// Photos of the GitHub accounts linked to commits of github.com
/// repositories, through the anonymous REST API (60 requests per hour).
///
/// When the rate limit is reached, lookups answer
/// [`AvatarLookup::Unavailable`] without requests until it resets. A
/// repository the API does not show is not asked again this session.
pub struct GitHubCommitProvider {
    http: Arc<dyn HttpClient>,
    clock: Arc<dyn WallClock>,
    state: Mutex<GitHubState>,
}

impl GitHubCommitProvider {
    /// Creates the source.
    #[must_use]
    pub fn new(http: Arc<dyn HttpClient>, clock: Arc<dyn WallClock>) -> Self {
        Self {
            http,
            clock,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, GitHubState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records a rate limit reported by `response`.
    fn pause(&self, response: &HttpResponse) {
        let now = self.clock.now();
        let until = response
            .header("x-ratelimit-reset")
            .and_then(|reset| reset.trim().parse::<u64>().ok())
            .map(|seconds| SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .or_else(|| {
                response
                    .header("retry-after")
                    .and_then(|after| after.trim().parse::<u64>().ok())
                    .map(|seconds| now + Duration::from_secs(seconds))
            })
            .filter(|until| *until > now)
            .unwrap_or(now + DEFAULT_RATE_LIMIT_PAUSE);
        tracing::info!("GitHub API rate limit reached; pausing commit author lookups");
        self.state().paused_until = Some(until);
    }
}

/// The `author.avatar_url` of a commit API response, if the commit is
/// linked to an account.
fn commit_avatar_url(body: &[u8]) -> Option<String> {
    let json: serde_json::Value = serde_json::from_slice(body).ok()?;
    let url = json.get("author")?.get("avatar_url")?.as_str()?;
    url.starts_with("https://").then(|| sized_url(url))
}

/// `url` asking for an [`AVATAR_SIZE`] image.
fn sized_url(url: &str) -> String {
    let separator = if url.contains('?') { '&' } else { '?' };
    format!("{url}{separator}s={AVATAR_SIZE}")
}

/// Whether `response` reports an exhausted rate limit.
fn is_rate_limited(response: &HttpResponse) -> bool {
    response.status == 429
        || (response.status == 403 && response.header("x-ratelimit-remaining") == Some("0"))
}

impl AvatarProvider for GitHubCommitProvider {
    fn source(&self) -> AvatarSource {
        AvatarSource::GitHubCommit
    }

    fn lookup(&self, request: &AvatarRequest) -> AvatarLookup {
        let RemoteHost::GitHub { owner, repository } = &request.remote else {
            return AvatarLookup::NotFound;
        };
        let Some(commit) = request
            .sample_commit
            .as_deref()
            .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit()))
        else {
            return AvatarLookup::NotFound;
        };
        let key = (owner.clone(), repository.clone());
        {
            let state = self.state();
            if state.hidden.contains(&key) {
                return AvatarLookup::NotFound;
            }
            if state
                .paused_until
                .is_some_and(|until| self.clock.now() < until)
            {
                return AvatarLookup::Unavailable;
            }
        }

        let url = format!("https://api.github.com/repos/{owner}/{repository}/commits/{commit}");
        let headers = [
            ("Accept", "application/vnd.github+json"),
            ("X-GitHub-Api-Version", "2022-11-28"),
        ];
        let response = match self.http.get(&url, &headers) {
            Ok(response) => response,
            Err(error) => {
                tracing::debug!(%error, "GitHub commit lookup failed");
                return AvatarLookup::Unavailable;
            }
        };
        if response.is_success() {
            return match commit_avatar_url(&response.body) {
                Some(photo_url) => fetch_image(&*self.http, &photo_url, 0),
                None => AvatarLookup::NotFound,
            };
        }
        if is_rate_limited(&response) {
            self.pause(&response);
            return AvatarLookup::Unavailable;
        }
        if matches!(response.status, 404 | 422 | 451) {
            // Private or missing repository: every author would fail too.
            self.state().hidden.insert(key);
            return AvatarLookup::NotFound;
        }
        status_lookup(&response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatars::test_support::{FakeHttp, ok, png, status};

    const COMMIT_URL: &str = "https://api.github.com/repos/o/r/commits/abc123";
    const PHOTO_URL: &str = "https://avatars.githubusercontent.com/u/9?v=4&s=64";

    struct Clock(SystemTime);

    impl WallClock for Clock {
        fn now(&self) -> SystemTime {
            self.0
        }
    }

    fn request(email: &str, remote: RemoteHost, commit: Option<&str>) -> AvatarRequest {
        AvatarRequest {
            email: email.into(),
            remote,
            sample_commit: commit.map(str::to_owned),
        }
    }

    fn github() -> RemoteHost {
        RemoteHost::GitHub {
            owner: "o".into(),
            repository: "r".into(),
        }
    }

    fn commit_request() -> AvatarRequest {
        request("ann@example.com", github(), Some("abc123"))
    }

    fn commit_json(avatar_url: &str) -> Vec<u8> {
        format!(r#"{{"sha":"abc123","author":{{"login":"ann","avatar_url":"{avatar_url}"}}}}"#)
            .into_bytes()
    }

    fn provider(http: &Arc<FakeHttp>, now: u64) -> GitHubCommitProvider {
        GitHubCommitProvider::new(
            Arc::clone(http) as Arc<dyn HttpClient>,
            Arc::new(Clock(SystemTime::UNIX_EPOCH + Duration::from_secs(now))),
        )
    }

    fn rate_limited(reset: &str) -> HttpResponse {
        HttpResponse {
            status: 403,
            headers: vec![
                ("x-ratelimit-remaining".into(), "0".into()),
                ("x-ratelimit-reset".into(), reset.into()),
            ],
            body: Vec::new(),
        }
    }

    #[test]
    fn noreply_addresses_download_the_account_photo() {
        let http = Arc::new(FakeHttp::with(&[
            (
                "https://avatars.githubusercontent.com/u/42?s=64",
                ok(png(4, 4)),
            ),
            ("https://github.com/octo.png?size=64", ok(png(4, 4))),
        ]));
        let source = GitHubNoreplyProvider::new(http.clone());
        assert_eq!(source.source(), AvatarSource::GitHubNoreply);
        for email in [
            "42+octo@users.noreply.github.com",
            "octo@users.noreply.github.com",
        ] {
            let found = source.lookup(&request(email, RemoteHost::Other, None));
            assert!(matches!(found, AvatarLookup::Found(_)), "{email}");
        }
    }

    #[test]
    fn other_addresses_are_not_looked_up_as_noreply() {
        let http = Arc::new(FakeHttp::default());
        let source = GitHubNoreplyProvider::new(http.clone());
        let lookup = source.lookup(&request("ann@example.com", RemoteHost::Other, None));
        assert_eq!(lookup, AvatarLookup::NotFound);
        assert!(http.urls().is_empty());
    }

    #[test]
    fn commit_author_photo_is_downloaded() {
        let http = Arc::new(FakeHttp::with(&[
            (
                COMMIT_URL,
                ok(commit_json("https://avatars.githubusercontent.com/u/9?v=4")),
            ),
            (PHOTO_URL, ok(png(4, 4))),
        ]));
        let source = provider(&http, 0);
        assert_eq!(source.source(), AvatarSource::GitHubCommit);
        assert!(matches!(
            source.lookup(&commit_request()),
            AvatarLookup::Found(_)
        ));
        assert_eq!(http.urls(), [COMMIT_URL, PHOTO_URL]);
        assert!(
            http.headers(0)
                .contains(&("Accept".into(), "application/vnd.github+json".into()))
        );
    }

    #[test]
    fn unlinked_commits_have_no_photo() {
        let http = Arc::new(FakeHttp::with(&[(
            COMMIT_URL,
            ok(br#"{"sha":"abc123","author":null}"#.to_vec()),
        )]));
        assert_eq!(
            provider(&http, 0).lookup(&commit_request()),
            AvatarLookup::NotFound
        );
        let http = Arc::new(FakeHttp::with(&[(
            COMMIT_URL,
            ok(commit_json("http://insecure")),
        )]));
        assert_eq!(
            provider(&http, 0).lookup(&commit_request()),
            AvatarLookup::NotFound
        );
    }

    #[test]
    fn only_github_repositories_with_a_commit_are_asked() {
        let http = Arc::new(FakeHttp::default());
        let source = provider(&http, 0);
        for request in [
            request("a@b.c", RemoteHost::Other, Some("abc")),
            request("a@b.c", github(), None),
            request("a@b.c", github(), Some("not-hex/../x")),
        ] {
            assert_eq!(source.lookup(&request), AvatarLookup::NotFound);
        }
        assert!(http.urls().is_empty());
    }

    #[test]
    fn hidden_repositories_are_not_asked_again() {
        let http = Arc::new(FakeHttp::with(&[(COMMIT_URL, status(404))]));
        let source = provider(&http, 0);
        assert_eq!(source.lookup(&commit_request()), AvatarLookup::NotFound);
        assert_eq!(source.lookup(&commit_request()), AvatarLookup::NotFound);
        assert_eq!(http.urls().len(), 1);
    }

    #[test]
    fn rate_limit_pauses_lookups_until_reset() {
        let http = Arc::new(FakeHttp::with(&[(COMMIT_URL, rate_limited("1000"))]));
        let source = provider(&http, 500);
        assert_eq!(source.lookup(&commit_request()), AvatarLookup::Unavailable);
        assert_eq!(source.lookup(&commit_request()), AvatarLookup::Unavailable);
        assert_eq!(http.urls().len(), 1, "paused: no second request");

        let after = provider(&http, 1000);
        assert_eq!(after.lookup(&commit_request()), AvatarLookup::Unavailable);
        assert_eq!(http.urls().len(), 2);
    }

    #[test]
    fn rate_limit_without_a_usable_reset_pauses_for_an_hour() {
        let source = provider(&Arc::new(FakeHttp::default()), 500);
        source.pause(&rate_limited("100"));
        let until = source.state().paused_until;
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(500);
        assert_eq!(until, Some(now + DEFAULT_RATE_LIMIT_PAUSE));

        let retry = HttpResponse {
            status: 429,
            headers: vec![("retry-after".into(), "30".into())],
            body: Vec::new(),
        };
        source.pause(&retry);
        assert_eq!(
            source.state().paused_until,
            Some(now + Duration::from_secs(30))
        );
    }

    #[test]
    fn network_and_server_failures_are_temporary() {
        let source = provider(&Arc::new(FakeHttp::default()), 0);
        assert_eq!(source.lookup(&commit_request()), AvatarLookup::Unavailable);
        let http = Arc::new(FakeHttp::with(&[(COMMIT_URL, status(502))]));
        assert_eq!(
            provider(&http, 0).lookup(&commit_request()),
            AvatarLookup::Unavailable
        );
        let http = Arc::new(FakeHttp::with(&[(COMMIT_URL, status(403))]));
        assert_eq!(
            provider(&http, 0).lookup(&commit_request()),
            AvatarLookup::Unavailable,
            "403 without rate-limit headers"
        );
    }

    #[test]
    fn size_is_appended_to_photo_urls() {
        assert_eq!(sized_url("https://x/a?v=4"), "https://x/a?v=4&s=64");
        assert_eq!(sized_url("https://x/a"), "https://x/a?s=64");
    }
}
