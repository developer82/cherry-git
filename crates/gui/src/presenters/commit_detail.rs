//! Commit details presenter.
//!
//! Repositories cannot be opened yet, so [`mock_commit_detail`] describes
//! the placeholder commit selected in the history.

use super::history::{HistoryEntry, avatar_index, initials};
use super::mock_data::{MOCK_COMMIT_FILES, MOCK_DIFF, MOCK_HISTORY, MOCK_SELECTED_ROW};
use crate::view_models::{CommitDetailViewModel, DiffLine, DiffLineKind, FileChange, FileStatus};

/// Builds the details of the placeholder commit selected at startup.
#[must_use]
pub fn mock_commit_detail() -> CommitDetailViewModel {
    present_commit_detail(
        &MOCK_HISTORY[MOCK_SELECTED_ROW],
        &MOCK_COMMIT_FILES,
        0,
        &MOCK_DIFF,
    )
}

/// Builds commit details from a history entry, its changed files
/// (status, path, added, deleted), the index of the file whose diff is
/// shown, and that diff (kind, old line, new line, text).
#[must_use]
pub fn present_commit_detail(
    entry: &HistoryEntry<'_>,
    files: &[(FileStatus, &str, u32, u32)],
    selected_file: usize,
    diff: &[(DiffLineKind, Option<u32>, Option<u32>, &str)],
) -> CommitDetailViewModel {
    let files: Vec<FileChange> = files
        .iter()
        .enumerate()
        .map(|(index, &(status, path, additions, deletions))| {
            let (dir, name) = split_path(path);
            FileChange {
                status,
                dir: dir.to_owned(),
                name: name.to_owned(),
                additions,
                deletions,
                selected: index == selected_file,
            }
        })
        .collect();
    let diff_path = files
        .iter()
        .find(|file| file.selected)
        .map(|file| format!("{}{}", file.dir, file.name))
        .unwrap_or_default();

    CommitDetailViewModel {
        title: entry.message.to_owned(),
        author: entry.author.to_owned(),
        initials: initials(entry.author),
        avatar: avatar_index(entry.author),
        date: entry.date.to_owned(),
        sha: entry.id.to_owned(),
        is_merge: entry.parents.len() > 1,
        additions: files.iter().map(|file| file.additions).sum(),
        deletions: files.iter().map(|file| file.deletions).sum(),
        files,
        diff_path,
        diff: diff
            .iter()
            .map(|&(kind, old_line, new_line, text)| DiffLine {
                kind,
                old_line,
                new_line,
                text: text.to_owned(),
            })
            .collect(),
    }
}

/// Splits a repository path into its directory (with trailing `/`) and
/// file name. Repository paths always use `/`, whatever the OS.
#[must_use]
pub fn split_path(path: &str) -> (&str, &str) {
    match path.rfind('/') {
        Some(index) => path.split_at(index + 1),
        None => ("", path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_path_keeps_trailing_separator_on_dir() {
        assert_eq!(split_path("src/ui/Diff.tsx"), ("src/ui/", "Diff.tsx"));
        assert_eq!(split_path("Cargo.toml"), ("", "Cargo.toml"));
        assert_eq!(split_path(""), ("", ""));
    }

    #[test]
    fn mock_detail_describes_selected_merge_commit() {
        let detail = mock_commit_detail();
        assert_eq!(detail.title, "Merge branch 'fix/rebase-conflict'");
        assert_eq!(detail.author, "Jonas Weber");
        assert_eq!(detail.initials, "JW");
        assert_eq!(detail.sha, "5d02e7a");
        assert!(detail.is_merge);
        assert_eq!(detail.date, "1 hr ago");
    }

    #[test]
    fn totals_sum_all_files() {
        let detail = mock_commit_detail();
        assert_eq!(detail.files.len(), 4);
        assert_eq!(detail.additions, 29);
        assert_eq!(detail.deletions, 129);
    }

    #[test]
    fn diff_path_is_the_selected_file() {
        let detail = mock_commit_detail();
        assert!(detail.files[0].selected);
        assert!(detail.files.iter().skip(1).all(|file| !file.selected));
        assert_eq!(detail.diff_path, "src/legacy/oldLog.tsx");
        assert_eq!(detail.diff.len(), MOCK_DIFF.len());
        assert_eq!(detail.diff[0].kind, DiffLineKind::Hunk);
        assert_eq!(detail.diff[3].old_line, Some(40));
        assert_eq!(detail.diff[3].new_line, None);
    }

    #[test]
    fn no_diff_path_without_selected_file() {
        let detail = present_commit_detail(&MOCK_HISTORY[1], &MOCK_COMMIT_FILES, 99, &[]);
        assert_eq!(detail.diff_path, "");
        assert!(!detail.is_merge);
        assert!(detail.diff.is_empty());
    }
}
