//! Opening a web link the user clicked (for example in a README).

use std::sync::Arc;

use cherry_git_domain::is_web_link;

use crate::ports::url_opener::{UrlOpenError, UrlOpener};

/// Opens `http`/`https` links in the user's browser; other links (files,
/// scripts, relative paths) are refused.
///
/// May start a process; run it off the UI thread.
#[derive(Clone)]
pub struct OpenLink {
    opener: Arc<dyn UrlOpener>,
}

impl OpenLink {
    /// Creates the command with the injected port.
    #[must_use]
    pub fn new(opener: Arc<dyn UrlOpener>) -> Self {
        Self { opener }
    }

    /// Opens `link` when it is a web address; returns whether it was
    /// opened (`false`: not a web link, nothing was done).
    ///
    /// # Errors
    ///
    /// The browser could not be started.
    pub fn execute(&self, link: &str) -> Result<bool, UrlOpenError> {
        if !is_web_link(link) {
            return Ok(false);
        }
        self.opener.open(link)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Opener {
        opened: Mutex<Vec<String>>,
        fail: bool,
    }

    impl UrlOpener for Opener {
        fn open(&self, url: &str) -> Result<(), UrlOpenError> {
            if self.fail {
                return Err(UrlOpenError(std::io::Error::other("no browser")));
            }
            self.opened.lock().unwrap().push(url.to_owned());
            Ok(())
        }
    }

    #[test]
    fn opens_web_links() {
        let opener = Arc::new(Opener::default());
        let open = OpenLink::new(opener.clone());
        assert!(open.execute("https://example.com/docs").unwrap());
        assert_eq!(*opener.opened.lock().unwrap(), ["https://example.com/docs"]);
    }

    #[test]
    fn refuses_other_links_without_opening() {
        let opener = Arc::new(Opener::default());
        let open = OpenLink::new(opener.clone());
        for link in [
            "file:///etc/hosts",
            "javascript:alert(1)",
            "docs/a.md",
            "#top",
        ] {
            assert!(!open.execute(link).unwrap(), "{link}");
        }
        assert!(opener.opened.lock().unwrap().is_empty());
    }

    #[test]
    fn browser_failures_are_errors() {
        let open = OpenLink::new(Arc::new(Opener {
            fail: true,
            ..Opener::default()
        }));
        assert!(open.execute("https://example.com").is_err());
    }
}
