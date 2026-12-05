//! Actions of the About dialog: copying the system report, opening the log
//! folder, and opening project links.

use std::sync::Arc;

use cherry_git_domain::{AppMetadata, SystemInfo, format_system_report, is_web_link};
use thiserror::Error;

use crate::ports::about::LogLocation;
use crate::ports::clipboard::{Clipboard, ClipboardError};
use crate::ports::folder_opener::{FolderOpenError, FolderOpener};
use crate::ports::url_opener::{UrlOpenError, UrlOpener};

/// Copies the system report to the clipboard. The report holds no paths,
/// user names, or credentials; nothing is sent anywhere.
///
/// Touches the system clipboard; run it off the UI thread.
#[derive(Clone)]
pub struct CopySystemReport {
    clipboard: Arc<dyn Clipboard>,
}

impl CopySystemReport {
    /// Creates the command with the injected port.
    #[must_use]
    pub fn new(clipboard: Arc<dyn Clipboard>) -> Self {
        Self { clipboard }
    }

    /// Copies the report for `app` on `system`; returns the copied text.
    ///
    /// # Errors
    ///
    /// The clipboard could not be written.
    pub fn execute(
        &self,
        app: &AppMetadata,
        system: &SystemInfo,
    ) -> Result<String, ClipboardError> {
        let report = format_system_report(app, system);
        self.clipboard.write_text(&report)?;
        Ok(report)
    }
}

/// Why the log folder could not be opened.
#[derive(Debug, Error)]
pub enum LogFolderError {
    /// Logs are not written to a folder.
    #[error("logs are not written to a folder")]
    Unavailable,
    /// The file manager could not be started.
    #[error(transparent)]
    Open(#[from] FolderOpenError),
}

/// Shows the log folder in the system file manager.
///
/// Starts a process; run it off the UI thread.
#[derive(Clone)]
pub struct OpenLogFolder {
    logs: Arc<dyn LogLocation>,
    opener: Arc<dyn FolderOpener>,
}

impl OpenLogFolder {
    /// Creates the command with the injected ports.
    #[must_use]
    pub fn new(logs: Arc<dyn LogLocation>, opener: Arc<dyn FolderOpener>) -> Self {
        Self { logs, opener }
    }

    /// Opens the log folder.
    ///
    /// # Errors
    ///
    /// [`LogFolderError::Unavailable`] when there is no log folder, or
    /// [`LogFolderError::Open`] when the file manager could not be started.
    pub fn execute(&self) -> Result<(), LogFolderError> {
        let folder = self.logs.log_folder().ok_or(LogFolderError::Unavailable)?;
        self.opener.open(&folder)?;
        Ok(())
    }
}

/// Opens a project link from the About dialog: web addresses in the
/// browser, `mailto:` addresses in the mail program. Anything else is
/// refused.
///
/// Starts a process; run it off the UI thread.
#[derive(Clone)]
pub struct OpenProjectLink {
    opener: Arc<dyn UrlOpener>,
}

impl OpenProjectLink {
    /// Creates the command with the injected port.
    #[must_use]
    pub fn new(opener: Arc<dyn UrlOpener>) -> Self {
        Self { opener }
    }

    /// Opens `link`; returns whether it was opened (`false`: refused).
    ///
    /// # Errors
    ///
    /// The browser or mail program could not be started.
    pub fn execute(&self, link: &str) -> Result<bool, UrlOpenError> {
        if !is_web_link(link) && !is_mail_link(link) {
            return Ok(false);
        }
        self.opener.open(link)?;
        Ok(true)
    }
}

/// A `mailto:` link to one plain address (`name@domain`), with no headers
/// or characters a shell or URL handler could misread.
fn is_mail_link(link: &str) -> bool {
    let Some(address) = link.strip_prefix("mailto:") else {
        return false;
    };
    let Some((name, domain)) = address.split_once('@') else {
        return false;
    };
    let plain = |part: &str| {
        !part.is_empty()
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'))
    };
    plain(name) && plain(domain) && domain.contains('.')
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    use cherry_git_domain::{AppVersion, BuildInfo};

    use super::*;

    #[derive(Default)]
    struct FakeClipboard {
        text: Mutex<Option<String>>,
        fail: bool,
    }
    impl Clipboard for FakeClipboard {
        fn read_text(&self) -> Result<Option<String>, ClipboardError> {
            Ok(self.text.lock().unwrap().clone())
        }
        fn write_text(&self, text: &str) -> Result<(), ClipboardError> {
            if self.fail {
                return Err(ClipboardError("busy".to_owned()));
            }
            *self.text.lock().unwrap() = Some(text.to_owned());
            Ok(())
        }
    }

    struct Logs(Option<PathBuf>);
    impl LogLocation for Logs {
        fn log_folder(&self) -> Option<PathBuf> {
            self.0.clone()
        }
    }

    #[derive(Default)]
    struct Folders {
        opened: Mutex<Vec<PathBuf>>,
        fail: bool,
    }
    impl FolderOpener for Folders {
        fn open(&self, folder: &Path) -> Result<(), FolderOpenError> {
            if self.fail {
                return Err(FolderOpenError(std::io::Error::other("no file manager")));
            }
            self.opened.lock().unwrap().push(folder.to_owned());
            Ok(())
        }
    }

    #[derive(Default)]
    struct Urls {
        opened: Mutex<Vec<String>>,
        fail: bool,
    }
    impl UrlOpener for Urls {
        fn open(&self, url: &str) -> Result<(), UrlOpenError> {
            if self.fail {
                return Err(UrlOpenError(std::io::Error::other("no browser")));
            }
            self.opened.lock().unwrap().push(url.to_owned());
            Ok(())
        }
    }

    fn app() -> AppMetadata {
        AppMetadata {
            name: "App".to_owned(),
            version: AppVersion::new(1, 0, 0),
            build: BuildInfo::new(Some("abc"), None),
            copyright_year: "2026".to_owned(),
            developer: "Dev".to_owned(),
        }
    }

    fn system() -> SystemInfo {
        SystemInfo {
            os_name: "TestOS".to_owned(),
            architecture: "arch".to_owned(),
            ..SystemInfo::default()
        }
    }

    #[test]
    fn the_report_is_copied_to_the_clipboard() {
        let clipboard = Arc::new(FakeClipboard::default());
        let report = CopySystemReport::new(clipboard.clone())
            .execute(&app(), &system())
            .unwrap();
        assert_eq!(
            clipboard.text.lock().unwrap().as_deref(),
            Some(report.as_str())
        );
        assert!(report.starts_with("Application: App\nVersion: 1.0.0\nBuild: abc\n"));
    }

    #[test]
    fn clipboard_failures_are_errors() {
        let clipboard = Arc::new(FakeClipboard {
            fail: true,
            ..FakeClipboard::default()
        });
        assert!(
            CopySystemReport::new(clipboard)
                .execute(&app(), &system())
                .is_err()
        );
    }

    #[test]
    fn the_log_folder_is_opened() {
        let folders = Arc::new(Folders::default());
        let folder = std::env::temp_dir().join("logs");
        OpenLogFolder::new(Arc::new(Logs(Some(folder.clone()))), folders.clone())
            .execute()
            .unwrap();
        assert_eq!(*folders.opened.lock().unwrap(), [folder]);
    }

    #[test]
    fn a_missing_log_folder_is_reported_without_opening() {
        let folders = Arc::new(Folders::default());
        let result = OpenLogFolder::new(Arc::new(Logs(None)), folders.clone()).execute();
        assert!(matches!(result, Err(LogFolderError::Unavailable)));
        assert!(folders.opened.lock().unwrap().is_empty());
    }

    #[test]
    fn file_manager_failures_are_errors() {
        let folders = Arc::new(Folders {
            fail: true,
            ..Folders::default()
        });
        let result =
            OpenLogFolder::new(Arc::new(Logs(Some(std::env::temp_dir()))), folders).execute();
        assert!(matches!(result, Err(LogFolderError::Open(_))));
    }

    #[test]
    fn web_and_mail_links_are_opened() {
        let urls = Arc::new(Urls::default());
        let open = OpenProjectLink::new(urls.clone());
        assert!(open.execute("https://example.com").unwrap());
        assert!(open.execute("mailto:help+app@example.com").unwrap());
        assert_eq!(
            *urls.opened.lock().unwrap(),
            ["https://example.com", "mailto:help+app@example.com"]
        );
    }

    #[test]
    fn other_links_are_refused() {
        let urls = Arc::new(Urls::default());
        let open = OpenProjectLink::new(urls.clone());
        for link in [
            "file:///etc/hosts",
            "javascript:alert(1)",
            "mailto:",
            "mailto:nobody",
            "mailto:a@b",
            "mailto:a@b.com?subject=x",
            "mailto:a b@c.com",
            "mailto:@c.com",
        ] {
            assert!(!open.execute(link).unwrap(), "{link}");
        }
        assert!(urls.opened.lock().unwrap().is_empty());
    }

    #[test]
    fn browser_failures_are_errors() {
        let urls = Arc::new(Urls {
            fail: true,
            ..Urls::default()
        });
        assert!(
            OpenProjectLink::new(urls)
                .execute("https://example.com")
                .is_err()
        );
    }
}
