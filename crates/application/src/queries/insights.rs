//! Queries behind the repository dashboard: reading the raw facts once,
//! summarizing them per range, and measuring code ownership on demand.

use std::path::Path;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use cherry_git_domain::{
    BlameRecord, DashboardReport, InsightData, InsightRange, LocalTime, TrackedFile, build_report,
    language_for_path,
    services::insights::{Ownership, ownership::ownership},
};

use crate::errors::ApplicationError;
use crate::ports::cancellation::CancellationToken;
use crate::ports::git_repository::GitError;
use crate::ports::local_clock::LocalClock;
use crate::ports::repository_insights::RepositoryInsightsSource;
use crate::ports::wall_clock::WallClock;

/// Most commits loaded for the statistics; older ones are left out (the
/// dashboard says so) to bound time and memory on very large histories.
pub const INSIGHT_COMMIT_LIMIT: usize = 50_000;
/// Newest commits whose signatures are checked (each check may start gpg).
pub const SIGNATURE_SAMPLE: usize = 500;
/// Largest historic file versions listed.
pub const LARGEST_BLOBS: usize = 20;
/// Most files blamed for code ownership.
pub const OWNERSHIP_FILE_LIMIT: usize = 5_000;
/// Larger files are not blamed (generated or data files).
pub const OWNERSHIP_MAX_FILE_BYTES: u64 = 512 * 1024;

/// Returns the value of an optional section, or its default when git
/// failed for a reason other than cancellation (the section shows empty).
fn optional<T: Default>(result: Result<T, GitError>, section: &str) -> Result<T, ApplicationError> {
    match result {
        Ok(value) => Ok(value),
        Err(GitError::Cancelled) => Err(GitError::Cancelled.into()),
        Err(error) => {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                section,
                "could not read a dashboard section"
            );
            Ok(T::default())
        }
    }
}

fn check(cancel: &CancellationToken) -> Result<(), ApplicationError> {
    if cancel.is_cancelled() {
        Err(GitError::Cancelled.into())
    } else {
        Ok(())
    }
}

/// Reads everything the dashboard summarizes from a repository.
///
/// Blocks on git, possibly for seconds; run it off the UI thread.
#[derive(Clone)]
pub struct LoadInsightData {
    source: Arc<dyn RepositoryInsightsSource>,
}

impl LoadInsightData {
    /// Creates the query with an injected insights port.
    #[must_use]
    pub fn new(source: Arc<dyn RepositoryInsightsSource>) -> Self {
        Self { source }
    }

    /// Reads the repository at `root`, stopping early when `cancel` is set.
    /// Sections that are only nice to have (signatures, historic blobs,
    /// branches, tags, object totals) are left empty if git fails on them.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] if the history cannot be read or the
    /// query is cancelled ([`GitError::Cancelled`]).
    pub fn execute(
        &self,
        root: &Path,
        cancel: &CancellationToken,
    ) -> Result<InsightData, ApplicationError> {
        let source = &self.source;
        let commits = source.history(root, INSIGHT_COMMIT_LIMIT, cancel)?;
        check(cancel)?;
        let total_commits =
            optional(source.commit_count(root), "commit count")?.max(commits.len() as u64);
        let files = optional(source.tracked_files(root, cancel), "files")?;
        check(cancel)?;
        let signatures = optional(
            source.signatures(root, SIGNATURE_SAMPLE, cancel),
            "signatures",
        )?;
        check(cancel)?;
        let largest_blobs = optional(source.largest_blobs(root, LARGEST_BLOBS, cancel), "blobs")?;
        check(cancel)?;
        let default_branch = optional(source.default_branch(root), "default branch")?;
        let branches = optional(
            source.branches(root, default_branch.as_deref(), cancel),
            "branches",
        )?;
        check(cancel)?;
        Ok(InsightData {
            commits,
            total_commits,
            signatures,
            files,
            largest_blobs,
            branches,
            default_branch,
            tags: optional(source.tags(root), "tags")?,
            latest_tag: optional(source.latest_tag(root), "latest tag")?,
            objects: optional(source.object_stats(root), "objects")?,
        })
    }
}

/// Summarizes loaded [`InsightData`] for one range as of now.
///
/// Pure computation over the data; cheap enough to run again whenever the
/// range changes, but still meant for a worker thread on large histories.
#[derive(Clone)]
pub struct BuildDashboard {
    wall_clock: Arc<dyn WallClock>,
    local_clock: Arc<dyn LocalClock>,
}

impl BuildDashboard {
    /// Creates the query with injected clocks.
    #[must_use]
    pub fn new(wall_clock: Arc<dyn WallClock>, local_clock: Arc<dyn LocalClock>) -> Self {
        Self {
            wall_clock,
            local_clock,
        }
    }

    /// The current time in the viewer's time zone.
    #[must_use]
    pub fn now(&self) -> LocalTime {
        let unix = self
            .wall_clock
            .now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| {
                i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
            });
        LocalTime::new(unix, self.local_clock.utc_offset_minutes())
    }

    /// Summarizes `data` over `range`; `habits_author` (an identity key)
    /// limits the working-hours section to one person.
    #[must_use]
    pub fn execute(
        &self,
        data: &InsightData,
        range: InsightRange,
        habits_author: Option<&str>,
    ) -> DashboardReport {
        build_report(data, range, self.now(), habits_author)
    }
}

/// Measures who owns the current lines of code, with `git blame`.
///
/// Blocks for a long time on large repositories (one git process per
/// file); run it off the UI thread and let the user cancel it.
#[derive(Clone)]
pub struct LoadCodeOwnership {
    source: Arc<dyn RepositoryInsightsSource>,
}

impl LoadCodeOwnership {
    /// Creates the query with an injected insights port.
    #[must_use]
    pub fn new(source: Arc<dyn RepositoryInsightsSource>) -> Self {
        Self { source }
    }

    /// The files worth blaming: text files of a reasonable size outside
    /// Git LFS, at most [`OWNERSHIP_FILE_LIMIT`] of them.
    #[must_use]
    pub fn candidates(files: &[TrackedFile]) -> Vec<&TrackedFile> {
        files
            .iter()
            .filter(|file| {
                !file.lfs
                    && file.size > 0
                    && file.size <= OWNERSHIP_MAX_FILE_BYTES
                    && !matches!(language_for_path(&file.path), Some("Image" | "Font"))
            })
            .take(OWNERSHIP_FILE_LIMIT)
            .collect()
    }

    /// Blames the [`Self::candidates`] among `files` of the repository at
    /// `root`, calling `progress(done, total)` after each file. Files git
    /// cannot blame are skipped.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::Repository`] with [`GitError::Cancelled`] when
    /// `cancel` is set.
    pub fn execute(
        &self,
        root: &Path,
        files: &[TrackedFile],
        progress: &dyn Fn(usize, usize),
        cancel: &CancellationToken,
    ) -> Result<Ownership, ApplicationError> {
        let candidates = Self::candidates(files);
        let total = candidates.len();
        let mut blames: Vec<BlameRecord> = Vec::with_capacity(total);
        for (index, file) in candidates.into_iter().enumerate() {
            check(cancel)?;
            match self.source.blame(root, &file.path, cancel) {
                Ok(blame) => blames.push(blame),
                Err(GitError::Cancelled) => return Err(GitError::Cancelled.into()),
                Err(error) => tracing::debug!(
                    error = &error as &dyn std::error::Error,
                    "skipped a file git could not blame"
                ),
            }
            progress(index + 1, total);
        }
        Ok(ownership(&blames))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::time::{Duration, SystemTime};

    use cherry_git_domain::{
        BlobRecord, BranchRecord, CommitRecord, Identity, LatestTag, ObjectStats, SignatureState,
        TagRecord,
    };

    use super::*;

    /// Fake insights source returning fixed data and recording calls.
    #[derive(Default)]
    struct FakeSource {
        commits: Vec<CommitRecord>,
        count: Option<u64>,
        fail_history: bool,
        fail_signatures: bool,
        cancel_in_files: bool,
        files: Vec<TrackedFile>,
        blamed: Mutex<Vec<String>>,
    }

    impl RepositoryInsightsSource for FakeSource {
        fn history(
            &self,
            _: &Path,
            limit: usize,
            _: &CancellationToken,
        ) -> Result<Vec<CommitRecord>, GitError> {
            assert_eq!(limit, INSIGHT_COMMIT_LIMIT);
            if self.fail_history {
                return Err(GitError::GitNotFound);
            }
            Ok(self.commits.clone())
        }
        fn commit_count(&self, _: &Path) -> Result<u64, GitError> {
            self.count.ok_or(GitError::GitNotFound)
        }
        fn signatures(
            &self,
            _: &Path,
            sample: usize,
            _: &CancellationToken,
        ) -> Result<Vec<SignatureState>, GitError> {
            assert_eq!(sample, SIGNATURE_SAMPLE);
            if self.fail_signatures {
                return Err(GitError::CommandFailed {
                    command: "log".to_owned(),
                    message: "gpg".to_owned(),
                });
            }
            Ok(vec![SignatureState::Good])
        }
        fn tracked_files(
            &self,
            _: &Path,
            cancel: &CancellationToken,
        ) -> Result<Vec<TrackedFile>, GitError> {
            if self.cancel_in_files {
                cancel.cancel();
                return Err(GitError::Cancelled);
            }
            Ok(self.files.clone())
        }
        fn largest_blobs(
            &self,
            _: &Path,
            limit: usize,
            _: &CancellationToken,
        ) -> Result<Vec<BlobRecord>, GitError> {
            assert_eq!(limit, LARGEST_BLOBS);
            Ok(vec![BlobRecord {
                path: "big.bin".to_owned(),
                size: 9,
            }])
        }
        fn default_branch(&self, _: &Path) -> Result<Option<String>, GitError> {
            Ok(Some("main".to_owned()))
        }
        fn branches(
            &self,
            _: &Path,
            default_branch: Option<&str>,
            _: &CancellationToken,
        ) -> Result<Vec<BranchRecord>, GitError> {
            assert_eq!(default_branch, Some("main"));
            Ok(Vec::new())
        }
        fn tags(&self, _: &Path) -> Result<Vec<TagRecord>, GitError> {
            Ok(vec![TagRecord {
                name: "v1".to_owned(),
                time: 1,
            }])
        }
        fn latest_tag(&self, _: &Path) -> Result<Option<LatestTag>, GitError> {
            Ok(None)
        }
        fn object_stats(&self, _: &Path) -> Result<ObjectStats, GitError> {
            Ok(ObjectStats {
                packs: 2,
                ..ObjectStats::default()
            })
        }
        fn blame(
            &self,
            _: &Path,
            path: &str,
            cancel: &CancellationToken,
        ) -> Result<BlameRecord, GitError> {
            self.blamed
                .lock()
                .map_err(|_| GitError::GitNotFound)?
                .push(path.to_owned());
            match path {
                "broken.rs" => Err(GitError::GitNotFound),
                "stop.rs" => {
                    cancel.cancel();
                    Err(GitError::Cancelled)
                }
                _ => Ok(BlameRecord {
                    path: path.to_owned(),
                    authors: vec![(Identity::new("Ada", "ada@x"), 10)],
                }),
            }
        }
    }

    fn file(path: &str, size: u64, lfs: bool) -> TrackedFile {
        TrackedFile {
            path: path.to_owned(),
            size,
            lfs,
        }
    }

    #[test]
    fn loads_every_section() {
        let source = FakeSource {
            commits: vec![CommitRecord::default()],
            count: Some(10),
            files: vec![file("a.rs", 1, false)],
            ..FakeSource::default()
        };
        let data = LoadInsightData::new(Arc::new(source))
            .execute(Path::new("/repo"), &CancellationToken::new())
            .unwrap();
        assert_eq!(data.commits.len(), 1);
        assert_eq!(data.total_commits, 10);
        assert!(data.is_truncated());
        assert_eq!(data.signatures, vec![SignatureState::Good]);
        assert_eq!(data.files.len(), 1);
        assert_eq!(data.largest_blobs.len(), 1);
        assert_eq!(data.default_branch.as_deref(), Some("main"));
        assert_eq!(data.tags.len(), 1);
        assert_eq!(data.objects.packs, 2);
    }

    #[test]
    fn optional_sections_fall_back_to_empty() {
        let source = FakeSource {
            commits: vec![CommitRecord::default(), CommitRecord::default()],
            count: None,
            fail_signatures: true,
            ..FakeSource::default()
        };
        let data = LoadInsightData::new(Arc::new(source))
            .execute(Path::new("/repo"), &CancellationToken::new())
            .unwrap();
        // Without a count, the loaded commits are the total.
        assert_eq!(data.total_commits, 2);
        assert!(data.signatures.is_empty());
    }

    #[test]
    fn history_failures_and_cancellation_are_errors() {
        let failing = FakeSource {
            fail_history: true,
            ..FakeSource::default()
        };
        let error = LoadInsightData::new(Arc::new(failing))
            .execute(Path::new("/repo"), &CancellationToken::new())
            .unwrap_err();
        assert!(matches!(error.git_error(), Some(GitError::GitNotFound)));

        let cancelled = FakeSource {
            cancel_in_files: true,
            count: Some(0),
            ..FakeSource::default()
        };
        let error = LoadInsightData::new(Arc::new(cancelled))
            .execute(Path::new("/repo"), &CancellationToken::new())
            .unwrap_err();
        assert!(matches!(error.git_error(), Some(GitError::Cancelled)));
    }

    struct Clocks(i32);

    impl WallClock for Clocks {
        fn now(&self) -> SystemTime {
            UNIX_EPOCH + Duration::from_secs(86_400 * 10 + 3_600)
        }
    }

    impl LocalClock for Clocks {
        fn local_hour(&self) -> u8 {
            1
        }
        fn utc_offset_minutes(&self) -> i32 {
            self.0
        }
    }

    #[test]
    fn dashboards_are_built_as_of_now_in_the_local_time_zone() {
        let clocks = Arc::new(Clocks(-120));
        let query = BuildDashboard::new(clocks.clone(), clocks);
        assert_eq!(query.now(), LocalTime::new(86_400 * 10 + 3_600, -120));
        let report = query.execute(&InsightData::default(), InsightRange::Days30, None);
        // 01:00 UTC on day 10 is still day 9 two hours west.
        assert_eq!(report.window.today, 9);
        assert_eq!(report.window.range, InsightRange::Days30);
    }

    #[test]
    fn ownership_blames_text_files_and_reports_progress() {
        let source = Arc::new(FakeSource::default());
        let files = [
            file("a.rs", 10, false),
            file("broken.rs", 10, false),
            file("video.mp4", 10, true),
            file("logo.png", 10, false),
            file("empty.rs", 0, false),
            file("huge.json", OWNERSHIP_MAX_FILE_BYTES + 1, false),
        ];
        let steps = Mutex::new(Vec::new());
        let ownership = LoadCodeOwnership::new(source.clone())
            .execute(
                Path::new("/repo"),
                &files,
                &|done, total| steps.lock().unwrap().push((done, total)),
                &CancellationToken::new(),
            )
            .unwrap();
        assert_eq!(*source.blamed.lock().unwrap(), ["a.rs", "broken.rs"]);
        assert_eq!(*steps.lock().unwrap(), [(1, 2), (2, 2)]);
        assert_eq!(ownership.files, 1);
        assert_eq!(ownership.lines, 10);
        assert_eq!(ownership.bus_factor, 1);
    }

    #[test]
    fn ownership_stops_when_cancelled() {
        let source = Arc::new(FakeSource::default());
        let files = [file("stop.rs", 1, false), file("after.rs", 1, false)];
        let error = LoadCodeOwnership::new(source.clone())
            .execute(
                Path::new("/repo"),
                &files,
                &|_, _| {},
                &CancellationToken::new(),
            )
            .unwrap_err();
        assert!(matches!(error.git_error(), Some(GitError::Cancelled)));
        assert_eq!(*source.blamed.lock().unwrap(), ["stop.rs"]);

        let cancel = CancellationToken::new();
        cancel.cancel();
        let error = LoadCodeOwnership::new(source)
            .execute(Path::new("/repo"), &files, &|_, _| {}, &cancel)
            .unwrap_err();
        assert!(matches!(error.git_error(), Some(GitError::Cancelled)));
    }
}
