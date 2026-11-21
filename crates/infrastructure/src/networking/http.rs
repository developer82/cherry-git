//! Minimal blocking HTTPS client used by the online adapters.
//!
//! Adapters depend on the [`HttpClient`] trait so they can be tested with
//! fakes; [`UreqHttpClient`] is the real implementation.

use std::time::Duration;

use thiserror::Error;

/// Longest a whole request may take, including redirects and the body.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);

/// Most redirects followed.
const MAX_REDIRECTS: u32 = 5;

/// Largest response body read; longer bodies fail the request.
pub const MAX_BODY_BYTES: u64 = 1024 * 1024;

/// A received response (any status).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HttpResponse {
    /// Status code.
    pub status: u16,
    /// Response headers (names lowercase) the adapters read.
    pub headers: Vec<(String, String)>,
    /// Body, at most [`MAX_BODY_BYTES`].
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// Value of header `name` (lowercase), if present.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    /// Whether the status is 2xx.
    #[must_use]
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// A request that got no usable response.
#[derive(Debug, Error)]
#[error("request failed: {0}")]
pub struct HttpError(pub String);

/// Blocking HTTPS GET requests.
pub trait HttpClient: Send + Sync {
    /// Requests `url` (HTTPS only), sending `headers`, following
    /// redirects.
    ///
    /// # Errors
    ///
    /// [`HttpError`] when the request fails without a response (offline,
    /// DNS, TLS, timeout, body too large, non-HTTPS URL).
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, HttpError>;
}

/// Response headers kept in [`HttpResponse::headers`].
const KEPT_HEADERS: &[&str] = &[
    "content-type",
    "x-ratelimit-remaining",
    "x-ratelimit-reset",
    "retry-after",
];

/// [`HttpClient`] backed by `ureq` with rustls. Honors the usual proxy
/// environment variables (`HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`).
#[derive(Debug, Clone)]
pub struct UreqHttpClient {
    agent: ureq::Agent,
}

impl Default for UreqHttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl UreqHttpClient {
    /// A client identifying itself as Cherry Git.
    #[must_use]
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .https_only(true)
            .http_status_as_error(false)
            .max_redirects(MAX_REDIRECTS)
            .timeout_global(Some(REQUEST_TIMEOUT))
            .user_agent(concat!("CherryGit/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        Self { agent }
    }
}

impl HttpClient for UreqHttpClient {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, HttpError> {
        let mut request = self.agent.get(url);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let mut response = request
            .call()
            .map_err(|error| HttpError(error.to_string()))?;
        let status = response.status().as_u16();
        let headers = KEPT_HEADERS
            .iter()
            .filter_map(|name| {
                let value = response.headers().get(*name)?.to_str().ok()?;
                Some(((*name).to_owned(), value.to_owned()))
            })
            .collect();
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_BODY_BYTES)
            .read_to_vec()
            .map_err(|error| HttpError(error.to_string()))?;
        Ok(HttpResponse {
            status,
            headers,
            body,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_are_found_by_lowercase_name() {
        let response = HttpResponse {
            status: 200,
            headers: vec![("x-ratelimit-remaining".into(), "0".into())],
            body: Vec::new(),
        };
        assert_eq!(response.header("x-ratelimit-remaining"), Some("0"));
        assert_eq!(response.header("content-type"), None);
    }

    #[test]
    fn only_2xx_is_success() {
        let status = |status| HttpResponse {
            status,
            ..HttpResponse::default()
        };
        assert!(status(200).is_success());
        assert!(status(204).is_success());
        assert!(!status(304).is_success());
        assert!(!status(404).is_success());
    }

    #[test]
    fn plain_http_is_refused_without_a_request() {
        let client = UreqHttpClient::new();
        assert!(client.get("http://127.0.0.1:9/", &[]).is_err());
    }
}
