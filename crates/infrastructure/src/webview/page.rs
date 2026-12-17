//! The editor page's files, served to the web view from memory.

use std::borrow::Cow;

use wry::http::{Response, StatusCode, header};

use super::media::MediaStore;

/// Scheme the page is served under.
pub(super) const SCHEME: &str = "cherry-editor";

/// Only the page's own files run or load, nothing from the network.
/// Monaco sets styles from script, and its worker starts from a blob.
/// Previews are fetched from here and shown as blobs.
const POLICY: &str = "default-src 'none'; script-src 'self'; \
    style-src 'self' 'unsafe-inline'; font-src 'self' data:; img-src 'self' data: blob:; \
    media-src blob:; connect-src 'self'; worker-src blob:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// The page's address. WebView2 serves custom schemes as `http` hosts.
pub(super) fn url() -> String {
    if cfg!(windows) {
        format!("http://{SCHEME}.localhost/")
    } else {
        format!("{SCHEME}://localhost/")
    }
}

/// Whether the web view may go to `address`: the page itself only.
pub(super) fn may_open(address: &str) -> bool {
    address.starts_with(&url())
}

/// The response for `path`: a file of the page, or one of the preview in
/// `media`.
pub(super) fn respond(path: &str, media: &MediaStore) -> Response<Cow<'static, [u8]>> {
    macro_rules! asset {
        ($name:literal) => {
            include_bytes!(concat!("../../assets/editor/", $name)).as_slice()
        };
    }
    let found: Option<(&str, Cow<'static, [u8]>)> = match path {
        "/" | "/index.html" => Some(("text/html; charset=utf-8", asset!("index.html").into())),
        "/editor.js" => Some(("text/javascript; charset=utf-8", asset!("editor.js").into())),
        "/editor.css" => Some(("text/css; charset=utf-8", asset!("editor.css").into())),
        "/codicon.ttf" => Some(("font/ttf", asset!("codicon.ttf").into())),
        _ => media
            .at(path)
            .map(|file| (file.media_type.mime(), file.bytes.to_vec().into())),
    };
    let (status, kind, body) = match found {
        Some((kind, body)) => (StatusCode::OK, kind, body),
        None => (
            StatusCode::NOT_FOUND,
            "text/plain",
            Cow::Borrowed([].as_slice()),
        ),
    };
    let mut response = Response::new(body);
    *response.status_mut() = status;
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CONTENT_TYPE, kind),
        (header::CONTENT_SECURITY_POLICY, POLICY),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        if let Ok(value) = value.parse() {
            headers.insert(name, value);
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::MediaFile;

    use super::*;

    fn respond(path: &str) -> Response<Cow<'static, [u8]>> {
        super::respond(path, &MediaStore::default())
    }

    #[test]
    fn previews_are_served_with_the_type_their_content_has() {
        let store = MediaStore::default();
        let id = store.add(MediaFile::new(b"GIF89a".to_vec()).unwrap());
        let response = super::respond(&format!("/media/{id}"), &store);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.body().as_ref(), b"GIF89a");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/gif");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        let missing = super::respond("/media/99", &store);
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn serves_the_files_the_page_names() {
        let index = respond("/");
        assert_eq!(index.status(), StatusCode::OK);
        let html = String::from_utf8(index.body().to_vec()).unwrap();
        for file in ["editor.js", "editor.css"] {
            assert!(html.contains(file));
            assert_eq!(respond(&format!("/{file}")).status(), StatusCode::OK);
        }
        let styles = respond("/editor.css");
        assert!(String::from_utf8_lossy(styles.body()).contains("codicon.ttf"));
        assert_eq!(respond("/codicon.ttf").status(), StatusCode::OK);
    }

    #[test]
    fn every_response_has_the_security_policy() {
        for path in ["/", "/missing"] {
            let response = respond(path);
            let policy = &response.headers()[header::CONTENT_SECURITY_POLICY];
            assert!(policy.to_str().unwrap().contains("default-src 'none'"));
        }
        assert_eq!(
            respond("/../Cargo.toml").status(),
            StatusCode::NOT_FOUND,
            "only listed files exist"
        );
    }

    #[test]
    fn only_the_page_itself_can_be_opened() {
        assert!(may_open(&url()));
        assert!(!may_open("https://example.com/"));
        assert!(!may_open("file:///etc/passwd"));
    }
}
