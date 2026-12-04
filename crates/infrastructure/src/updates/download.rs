//! Downloads update archives into the update folder, verifying them while
//! they arrive.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use cherry_git_application::{CancellationToken, DownloadProgress, UpdateDownloader, UpdateError};
use sha2::{Digest, Sha256};

use crate::networking::HttpClient;

/// Largest archive accepted; real updates are far smaller.
const MAX_ARCHIVE_BYTES: u64 = 512 * 1024 * 1024;

/// Size of each read from the network.
const CHUNK_BYTES: usize = 64 * 1024;

/// Most redirects followed (GitHub sends asset downloads to a CDN).
const MAX_REDIRECTS: u32 = 5;

/// Longest wait for a connection or for the response headers.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);

/// Longest a whole download may take, even on a slow connection.
const BODY_TIMEOUT: Duration = Duration::from_secs(60 * 60);

/// [`UpdateDownloader`] storing archives in one folder (the update folder
/// inside the application cache).
pub struct HttpUpdateDownloader {
    http: Arc<dyn HttpClient>,
    agent: ureq::Agent,
    directory: PathBuf,
}

impl HttpUpdateDownloader {
    /// Stores downloads in `directory`, created on the first download.
    /// Small files are read through `http`.
    #[must_use]
    pub fn new(http: Arc<dyn HttpClient>, directory: impl Into<PathBuf>) -> Self {
        let agent = ureq::Agent::config_builder()
            .https_only(true)
            .http_status_as_error(false)
            .max_redirects(MAX_REDIRECTS)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_recv_response(Some(CONNECT_TIMEOUT))
            .timeout_recv_body(Some(BODY_TIMEOUT))
            .user_agent(concat!("CherryGit/", env!("CARGO_PKG_VERSION")))
            .build()
            .new_agent();
        Self {
            http,
            agent,
            directory: directory.into(),
        }
    }

    /// The folder downloads are stored in.
    #[must_use]
    pub fn directory(&self) -> &Path {
        &self.directory
    }
}

impl UpdateDownloader for HttpUpdateDownloader {
    fn fetch_text(&self, url: &str) -> Result<String, UpdateError> {
        let response = self
            .http
            .get(url, &[])
            .map_err(|error| UpdateError::Unreachable(error.to_string()))?;
        if !response.is_success() {
            return Err(UpdateError::Unreachable(format!(
                "HTTP status {}",
                response.status
            )));
        }
        String::from_utf8(response.body)
            .map_err(|_| UpdateError::InvalidResponse("not text".to_owned()))
    }

    fn download(
        &self,
        url: &str,
        file_name: &str,
        expected_sha256: &[u8; 32],
        progress: &dyn Fn(DownloadProgress),
        cancel: &CancellationToken,
    ) -> Result<PathBuf, UpdateError> {
        let mut response = self
            .agent
            .get(url)
            .call()
            .map_err(|error| UpdateError::Unreachable(error.to_string()))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(UpdateError::Unreachable(format!("HTTP status {status}")));
        }
        let total = response.body().content_length();
        let reader = response
            .body_mut()
            .with_config()
            .limit(MAX_ARCHIVE_BYTES + 1)
            .reader();
        save_stream(
            reader,
            &StreamTarget {
                directory: &self.directory,
                file_name,
                total,
                expected_sha256,
            },
            progress,
            cancel,
        )
    }

    fn is_intact(&self, path: &Path, sha256: &[u8; 32]) -> bool {
        fs::File::open(path)
            .and_then(hash_reader)
            .is_ok_and(|actual| actual == *sha256)
    }

    fn discard(&self, path: &Path) {
        // Never delete anything outside the update folder, whatever a
        // (possibly edited) pending-update record says.
        if !path.starts_with(&self.directory) {
            tracing::warn!(path = %path.display(), "not deleting a file outside the update folder");
            return;
        }
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => tracing::warn!(%error, "downloaded update could not be deleted"),
        }
    }
}

/// Where and what a download stores.
struct StreamTarget<'a> {
    directory: &'a Path,
    file_name: &'a str,
    total: Option<u64>,
    expected_sha256: &'a [u8; 32],
}

/// Copies `reader` into `target.file_name` inside `target.directory`,
/// keeping it only when its checksum matches. The data is first written to
/// a `.part` file so an interrupted download never looks complete.
fn save_stream(
    mut reader: impl Read,
    target: &StreamTarget<'_>,
    progress: &dyn Fn(DownloadProgress),
    cancel: &CancellationToken,
) -> Result<PathBuf, UpdateError> {
    if Path::new(target.file_name).file_name() != Some(std::ffi::OsStr::new(target.file_name)) {
        return Err(UpdateError::InvalidResponse(format!(
            "unsafe file name {:?}",
            target.file_name
        )));
    }
    if target.total.is_some_and(|total| total > MAX_ARCHIVE_BYTES) {
        return Err(UpdateError::TooLarge);
    }
    fs::create_dir_all(target.directory).map_err(io_error)?;
    let final_path = target.directory.join(target.file_name);
    let part_path = target.directory.join(format!("{}.part", target.file_name));
    let result = copy_verified(&mut reader, &part_path, target, progress, cancel)
        .and_then(|()| fs::rename(&part_path, &final_path).map_err(io_error));
    if result.is_err() {
        let _ = fs::remove_file(&part_path);
    }
    result.map(|()| final_path)
}

fn copy_verified(
    reader: &mut impl Read,
    part_path: &Path,
    target: &StreamTarget<'_>,
    progress: &dyn Fn(DownloadProgress),
    cancel: &CancellationToken,
) -> Result<(), UpdateError> {
    let mut file = fs::File::create(part_path).map_err(io_error)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; CHUNK_BYTES];
    let mut downloaded: u64 = 0;
    progress(DownloadProgress {
        downloaded,
        total: target.total,
    });
    loop {
        if cancel.is_cancelled() {
            return Err(UpdateError::Cancelled);
        }
        let read = match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(UpdateError::Unreachable(error.to_string())),
        };
        downloaded += read as u64;
        if downloaded > MAX_ARCHIVE_BYTES {
            return Err(UpdateError::TooLarge);
        }
        let chunk = &buffer[..read];
        file.write_all(chunk).map_err(io_error)?;
        hasher.update(chunk);
        progress(DownloadProgress {
            downloaded,
            total: target.total,
        });
    }
    if hasher.finalize().as_slice() != target.expected_sha256 {
        return Err(UpdateError::ChecksumMismatch);
    }
    file.sync_all().map_err(io_error)
}

fn hash_reader(mut reader: impl Read) -> io::Result<[u8; 32]> {
    let mut hasher = Sha256::new();
    let mut buffer = vec![0_u8; CHUNK_BYTES];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => return Ok(hasher.finalize().into()),
            Ok(read) => hasher.update(&buffer[..read]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

fn io_error(error: io::Error) -> UpdateError {
    UpdateError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::io::Cursor;

    use super::*;
    use crate::avatars::test_support::{FakeHttp, ok, status};

    fn sha(bytes: &[u8]) -> [u8; 32] {
        Sha256::digest(bytes).into()
    }

    fn downloader(directory: &Path, http: FakeHttp) -> HttpUpdateDownloader {
        HttpUpdateDownloader::new(Arc::new(http), directory)
    }

    fn save(
        directory: &Path,
        data: &[u8],
        expected: &[u8; 32],
        cancel: &CancellationToken,
    ) -> (Result<PathBuf, UpdateError>, Vec<Option<u8>>) {
        let seen = RefCell::new(Vec::new());
        let result = save_stream(
            Cursor::new(data.to_vec()),
            &StreamTarget {
                directory,
                file_name: "update.zip",
                total: Some(data.len() as u64),
                expected_sha256: expected,
            },
            &|progress| seen.borrow_mut().push(progress.percent()),
            cancel,
        );
        (result, seen.into_inner())
    }

    #[test]
    fn a_matching_download_is_kept() {
        let folder = tempfile::tempdir().unwrap();
        let directory = folder.path().join("updates");
        let data = vec![42_u8; CHUNK_BYTES * 2 + 10];
        let (result, progress) = save(&directory, &data, &sha(&data), &CancellationToken::new());
        let path = result.unwrap();
        assert_eq!(path, directory.join("update.zip"));
        assert_eq!(fs::read(&path).unwrap(), data);
        assert!(!directory.join("update.zip.part").exists());
        assert_eq!(progress.first(), Some(&Some(0)));
        assert_eq!(progress.last(), Some(&Some(100)));
        assert_eq!(progress.len(), 4, "start plus one report per chunk");

        let downloader = downloader(&directory, FakeHttp::default());
        assert!(downloader.is_intact(&path, &sha(&data)));
        assert!(!downloader.is_intact(&path, &sha(b"other")));
        assert!(!downloader.is_intact(&directory.join("missing"), &sha(&data)));
    }

    #[test]
    fn a_damaged_download_is_deleted() {
        let folder = tempfile::tempdir().unwrap();
        let (result, _) = save(
            folder.path(),
            b"data",
            &sha(b"other"),
            &CancellationToken::new(),
        );
        assert_eq!(result, Err(UpdateError::ChecksumMismatch));
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_cancelled_download_is_deleted() {
        let folder = tempfile::tempdir().unwrap();
        let cancel = CancellationToken::new();
        cancel.cancel();
        let (result, _) = save(folder.path(), b"data", &sha(b"data"), &cancel);
        assert_eq!(result, Err(UpdateError::Cancelled));
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[test]
    fn oversized_and_unsafe_downloads_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        let expected = sha(b"");
        let target = |file_name, total| StreamTarget {
            directory: folder.path(),
            file_name,
            total,
            expected_sha256: &expected,
        };
        let cancel = CancellationToken::new();
        let too_large = save_stream(
            Cursor::new(Vec::new()),
            &target("a.zip", Some(MAX_ARCHIVE_BYTES + 1)),
            &|_| {},
            &cancel,
        );
        assert_eq!(too_large, Err(UpdateError::TooLarge));
        for name in ["../a.zip", "sub/a.zip", ""] {
            let unsafe_name = save_stream(
                Cursor::new(Vec::new()),
                &target(name, None),
                &|_| {},
                &cancel,
            );
            assert!(matches!(unsafe_name, Err(UpdateError::InvalidResponse(_))));
        }
    }

    #[test]
    fn discard_deletes_only_inside_the_update_folder() {
        let folder = tempfile::tempdir().unwrap();
        let directory = folder.path().join("updates");
        fs::create_dir_all(&directory).unwrap();
        let inside = directory.join("a.zip");
        let outside = folder.path().join("keep.txt");
        fs::write(&inside, b"a").unwrap();
        fs::write(&outside, b"b").unwrap();
        let downloader = downloader(&directory, FakeHttp::default());
        assert_eq!(downloader.directory(), directory);
        downloader.discard(&inside);
        downloader.discard(&inside); // already gone: fine
        downloader.discard(&outside);
        assert!(!inside.exists());
        assert!(outside.exists());
    }

    #[test]
    fn fetch_text_reads_small_files() {
        let folder = tempfile::tempdir().unwrap();
        let http = FakeHttp::with(&[
            ("https://x/SHA256SUMS", ok(b"abc  a.zip\n".to_vec())),
            ("https://x/missing", status(404)),
            ("https://x/binary", ok(vec![0xff, 0xfe])),
        ]);
        let downloader = downloader(folder.path(), http);
        assert_eq!(
            downloader.fetch_text("https://x/SHA256SUMS"),
            Ok("abc  a.zip\n".to_owned())
        );
        assert_eq!(
            downloader.fetch_text("https://x/missing"),
            Err(UpdateError::Unreachable("HTTP status 404".into()))
        );
        assert!(matches!(
            downloader.fetch_text("https://x/binary"),
            Err(UpdateError::InvalidResponse(_))
        ));
        assert!(matches!(
            downloader.fetch_text("https://x/offline"),
            Err(UpdateError::Unreachable(_))
        ));
    }

    #[test]
    fn plain_http_downloads_are_refused() {
        let folder = tempfile::tempdir().unwrap();
        let downloader = downloader(folder.path(), FakeHttp::default());
        let result = downloader.download(
            "http://example.invalid/a.zip",
            "a.zip",
            &[0; 32],
            &|_| {},
            &CancellationToken::new(),
        );
        assert!(matches!(result, Err(UpdateError::Unreachable(_))));
    }
}
