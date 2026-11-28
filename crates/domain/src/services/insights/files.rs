//! Code and files: languages, large files, hotspots, churn, and files that
//! change together.

use std::collections::{HashMap, HashSet};

use super::ReportWindow;
use crate::entities::insights::{BlobRecord, InsightData, TrackedFile};
use crate::value_objects::code_language::language_for_path;

/// Entries kept in each ranked list.
const TOP: usize = 10;
/// Commits changing more files are ignored for change coupling (mass
/// renames and formatting would pair every file with every other).
const MAX_COUPLING_FILES: usize = 20;
/// Fewest shared commits for a coupling to be reported.
const MIN_COUPLING_COMMITS: u32 = 3;
/// Files unchanged for longer are stale.
const STALE_FILE_DAYS: i64 = 365;
/// Binary files at least this large should usually be in Git LFS.
const LARGE_BINARY_BYTES: u64 = 512 * 1024;

/// Files and bytes of one language in the `HEAD` tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageShare {
    /// Language name; `None` for unrecognized files.
    pub language: Option<&'static str>,
    /// Files.
    pub files: u32,
    /// Bytes.
    pub bytes: u64,
}

/// How often a file changed in the report window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileActivity {
    /// Repository path.
    pub path: String,
    /// Commits changing it.
    pub commits: u32,
    /// Lines added plus lines deleted.
    pub churn: u64,
}

/// Two files that often change in the same commit.
#[derive(Debug, Clone, PartialEq)]
pub struct Coupling {
    /// One file.
    pub first: String,
    /// The other file.
    pub second: String,
    /// Commits changing both.
    pub together: u32,
    /// `together` over the commits of the less often changed file, 0 to 1.
    pub strength: f64,
}

/// Code and file statistics.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FileInsights {
    /// Languages of the `HEAD` tree, most bytes first.
    pub languages: Vec<LanguageShare>,
    /// Largest files in the `HEAD` tree.
    pub largest_files: Vec<TrackedFile>,
    /// Largest file versions anywhere in the history.
    pub largest_blobs: Vec<BlobRecord>,
    /// Files changed in the most commits in the window (still tracked).
    pub hotspots: Vec<FileActivity>,
    /// Files with the most changed lines in the window (still tracked).
    pub churn: Vec<FileActivity>,
    /// File pairs that change together in the window.
    pub coupling: Vec<Coupling>,
    /// Tracked files not changed for a year.
    pub stale_files: usize,
    /// Files stored in Git LFS.
    pub lfs_files: usize,
    /// Large binary files not stored in Git LFS, largest first.
    pub large_binaries: Vec<TrackedFile>,
}

/// Summarizes the files of the repository.
#[must_use]
pub fn file_insights(data: &InsightData, window: &ReportWindow) -> FileInsights {
    let tracked: HashSet<&str> = data.files.iter().map(|file| file.path.as_str()).collect();
    let mut activity: HashMap<&str, (u32, u64)> = HashMap::new();
    let mut last_change: HashMap<&str, i64> = HashMap::new();
    let mut binary: HashSet<&str> = HashSet::new();
    for commit in &data.commits {
        let in_window = window.contains(commit);
        for file in &commit.files {
            let path = file.path.as_str();
            let last = last_change.entry(path).or_insert(commit.authored.unix);
            *last = (*last).max(commit.authored.unix);
            if file.is_binary() {
                binary.insert(path);
            }
            if in_window && tracked.contains(path) {
                let entry = activity.entry(path).or_default();
                entry.0 += 1;
                entry.1 +=
                    u64::from(file.added.unwrap_or(0)) + u64::from(file.deleted.unwrap_or(0));
            }
        }
    }

    let ranked = |key: fn(&(u32, u64)) -> u64| {
        let mut files: Vec<FileActivity> = activity
            .iter()
            .map(|(path, counts)| FileActivity {
                path: (*path).to_owned(),
                commits: counts.0,
                churn: counts.1,
            })
            .filter(|file| key(&(file.commits, file.churn)) > 0)
            .collect();
        files.sort_by(|a, b| {
            key(&(b.commits, b.churn))
                .cmp(&key(&(a.commits, a.churn)))
                .then_with(|| a.path.cmp(&b.path))
        });
        files.truncate(TOP);
        files
    };

    let stale_before = window.today - STALE_FILE_DAYS;
    let truncated = data.is_truncated();
    let stale_files = data
        .files
        .iter()
        .filter(|file| match last_change.get(file.path.as_str()) {
            Some(&time) => window.day_of_time(time) < stale_before,
            // Not changed in the loaded history: stale only if the whole
            // history was loaded.
            None => !truncated && !data.commits.is_empty(),
        })
        .count();

    let mut largest_files = data.files.clone();
    largest_files.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    largest_files.truncate(TOP);

    let mut large_binaries: Vec<TrackedFile> = data
        .files
        .iter()
        .filter(|file| {
            !file.lfs && file.size >= LARGE_BINARY_BYTES && binary.contains(file.path.as_str())
        })
        .cloned()
        .collect();
    large_binaries.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    large_binaries.truncate(TOP);

    let mut largest_blobs = data.largest_blobs.clone();
    largest_blobs.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    largest_blobs.truncate(TOP);

    FileInsights {
        languages: languages(&data.files),
        largest_files,
        largest_blobs,
        hotspots: ranked(|counts| u64::from(counts.0)),
        churn: ranked(|counts| counts.1),
        coupling: coupling(data, window, &tracked),
        stale_files,
        lfs_files: data.files.iter().filter(|file| file.lfs).count(),
        large_binaries,
    }
}

fn languages(files: &[TrackedFile]) -> Vec<LanguageShare> {
    let mut shares: HashMap<Option<&'static str>, (u32, u64)> = HashMap::new();
    for file in files {
        let entry = shares.entry(language_for_path(&file.path)).or_default();
        entry.0 += 1;
        entry.1 += file.size;
    }
    let mut shares: Vec<LanguageShare> = shares
        .into_iter()
        .map(|(language, (files, bytes))| LanguageShare {
            language,
            files,
            bytes,
        })
        .collect();
    shares.sort_by(|a, b| {
        // Unrecognized files go last.
        a.language
            .is_none()
            .cmp(&b.language.is_none())
            .then_with(|| b.bytes.cmp(&a.bytes))
            .then_with(|| a.language.cmp(&b.language))
    });
    shares
}

fn coupling(data: &InsightData, window: &ReportWindow, tracked: &HashSet<&str>) -> Vec<Coupling> {
    let mut ids: HashMap<&str, usize> = HashMap::new();
    let mut paths: Vec<&str> = Vec::new();
    let mut commits_per_file: Vec<u32> = Vec::new();
    let mut pairs: HashMap<(usize, usize), u32> = HashMap::new();
    for commit in window.commits(data) {
        let mut files: Vec<usize> = commit
            .files
            .iter()
            .map(|file| file.path.as_str())
            .filter(|path| tracked.contains(path))
            .map(|path| {
                *ids.entry(path).or_insert_with(|| {
                    paths.push(path);
                    commits_per_file.push(0);
                    paths.len() - 1
                })
            })
            .collect();
        files.sort_unstable();
        files.dedup();
        for &file in &files {
            commits_per_file[file] += 1;
        }
        if files.len() < 2 || files.len() > MAX_COUPLING_FILES {
            continue;
        }
        for (index, &first) in files.iter().enumerate() {
            for &second in &files[index + 1..] {
                *pairs.entry((first, second)).or_default() += 1;
            }
        }
    }
    let mut couplings: Vec<Coupling> = pairs
        .into_iter()
        .filter(|&(_, together)| together >= MIN_COUPLING_COMMITS)
        .map(|((first, second), together)| {
            let fewest = commits_per_file[first].min(commits_per_file[second]).max(1);
            Coupling {
                first: paths[first].to_owned(),
                second: paths[second].to_owned(),
                together,
                strength: f64::from(together) / f64::from(fewest),
            }
        })
        .collect();
    couplings.sort_by(|a, b| {
        b.together
            .cmp(&a.together)
            .then_with(|| b.strength.total_cmp(&a.strength))
            .then_with(|| a.first.cmp(&b.first))
            .then_with(|| a.second.cmp(&b.second))
    });
    couplings.truncate(TOP);
    couplings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::insights::FileStat;
    use crate::services::insights::test_support::{commit, days_ago, now};
    use crate::value_objects::insight_range::InsightRange;

    fn file(path: &str, size: u64, lfs: bool) -> TrackedFile {
        TrackedFile {
            path: path.to_owned(),
            size,
            lfs,
        }
    }

    fn window(data: &InsightData) -> ReportWindow {
        ReportWindow::new(InsightRange::Days30, now(), data)
    }

    #[test]
    fn languages_are_ranked_by_bytes_with_unknown_files_last() {
        let shares = languages(&[
            file("a.rs", 100, false),
            file("b.rs", 50, false),
            file("ui.slint", 200, false),
            file("LICENSE", 1_000, false),
        ]);
        assert_eq!(
            shares,
            vec![
                LanguageShare {
                    language: Some("Slint"),
                    files: 1,
                    bytes: 200
                },
                LanguageShare {
                    language: Some("Rust"),
                    files: 2,
                    bytes: 150
                },
                LanguageShare {
                    language: None,
                    files: 1,
                    bytes: 1_000
                },
            ]
        );
    }

    #[test]
    fn hotspots_and_churn_rank_tracked_files_in_the_window() {
        let data = InsightData {
            commits: vec![
                commit(
                    "a@x",
                    days_ago(1),
                    "1",
                    &[("hot.rs", 1, 1), ("big.rs", 500, 0)],
                ),
                commit("a@x", days_ago(2), "2", &[("hot.rs", 1, 0)]),
                commit(
                    "a@x",
                    days_ago(3),
                    "3",
                    &[("hot.rs", 2, 2), ("deleted.rs", 9, 9)],
                ),
                commit("a@x", days_ago(90), "old", &[("big.rs", 9_000, 0)]),
            ],
            total_commits: 4,
            files: vec![file("hot.rs", 10, false), file("big.rs", 10, false)],
            ..InsightData::default()
        };
        let insights = file_insights(&data, &window(&data));
        assert_eq!(insights.hotspots[0].path, "hot.rs");
        assert_eq!(insights.hotspots[0].commits, 3);
        assert_eq!(insights.hotspots[0].churn, 7);
        assert_eq!(insights.hotspots.len(), 2);
        assert_eq!(insights.churn[0].path, "big.rs");
        assert_eq!(insights.churn[0].churn, 500);
        assert!(
            insights
                .hotspots
                .iter()
                .all(|file| file.path != "deleted.rs")
        );
    }

    #[test]
    fn files_changed_together_are_coupled() {
        let pair = &[("model.rs", 1, 0), ("view.rs", 1, 0)];
        let data = InsightData {
            commits: vec![
                commit("a@x", days_ago(1), "1", pair),
                commit("a@x", days_ago(2), "2", pair),
                commit("a@x", days_ago(3), "3", pair),
                commit("a@x", days_ago(4), "4", &[("model.rs", 1, 0)]),
                commit(
                    "a@x",
                    days_ago(5),
                    "5",
                    &[("model.rs", 1, 0), ("other.rs", 1, 0)],
                ),
            ],
            files: vec![
                file("model.rs", 1, false),
                file("view.rs", 1, false),
                file("other.rs", 1, false),
            ],
            ..InsightData::default()
        };
        let couplings = file_insights(&data, &window(&data)).coupling;
        assert_eq!(couplings.len(), 1);
        assert_eq!(
            (couplings[0].first.as_str(), couplings[0].second.as_str()),
            ("model.rs", "view.rs")
        );
        assert_eq!(couplings[0].together, 3);
        // view.rs changed 3 times, always with model.rs.
        assert!((couplings[0].strength - 1.0).abs() < 1e-9);
    }

    #[test]
    fn huge_commits_do_not_couple_files() {
        let many: Vec<(String, u32, u32)> = (0..=MAX_COUPLING_FILES)
            .map(|index| (format!("f{index}.rs"), 1, 0))
            .collect();
        let many: Vec<(&str, u32, u32)> =
            many.iter().map(|(p, a, d)| (p.as_str(), *a, *d)).collect();
        let data = InsightData {
            commits: (1..=3)
                .map(|day| commit("a@x", days_ago(day), "fmt", &many))
                .collect(),
            files: many
                .iter()
                .map(|(path, _, _)| file(path, 1, false))
                .collect(),
            ..InsightData::default()
        };
        assert!(file_insights(&data, &window(&data)).coupling.is_empty());
    }

    #[test]
    fn stale_files_were_not_changed_for_a_year() {
        let data = InsightData {
            commits: vec![
                commit("a@x", days_ago(1), "new", &[("fresh.rs", 1, 0)]),
                commit(
                    "a@x",
                    days_ago(500),
                    "old",
                    &[("old.rs", 1, 0), ("fresh.rs", 1, 0)],
                ),
            ],
            total_commits: 2,
            files: vec![
                file("fresh.rs", 1, false),
                file("old.rs", 1, false),
                file("never.rs", 1, false),
            ],
            ..InsightData::default()
        };
        assert_eq!(file_insights(&data, &window(&data)).stale_files, 2);
        // With older commits missing, untouched files might have changed.
        let truncated = InsightData {
            total_commits: 10,
            ..data
        };
        assert_eq!(
            file_insights(&truncated, &window(&truncated)).stale_files,
            1
        );
    }

    #[test]
    fn large_binaries_outside_lfs_are_listed() {
        let mut image = commit("a@x", days_ago(1), "art", &[]);
        image.files = vec![
            FileStat {
                path: "art.psd".to_owned(),
                added: None,
                deleted: None,
            },
            FileStat {
                path: "video.mp4".to_owned(),
                added: None,
                deleted: None,
            },
            FileStat {
                path: "tiny.png".to_owned(),
                added: None,
                deleted: None,
            },
        ];
        let data = InsightData {
            commits: vec![image],
            files: vec![
                file("art.psd", 2_000_000, false),
                file("video.mp4", 9_000_000, true),
                file("tiny.png", 100, false),
                file("huge.json", 5_000_000, false),
            ],
            largest_blobs: vec![
                BlobRecord {
                    path: "small".to_owned(),
                    size: 1,
                },
                BlobRecord {
                    path: "big".to_owned(),
                    size: 9,
                },
            ],
            ..InsightData::default()
        };
        let insights = file_insights(&data, &window(&data));
        assert_eq!(insights.lfs_files, 1);
        assert_eq!(
            insights.large_binaries,
            vec![file("art.psd", 2_000_000, false)]
        );
        assert_eq!(insights.largest_files[0].path, "video.mp4");
        assert_eq!(insights.largest_blobs[0].path, "big");
    }
}
