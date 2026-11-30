//! Commit details presenter: the summary, changed files, and diff of the
//! commit (or uncommitted changes) selected in the history.

use cherry_git_domain::{self as domain, ChangeDetails, ChangeKind, ChangeTarget, normalize_email};

use super::history::{avatar_index, initials};
use crate::view_models::{
    CommitDetailViewModel, DiffEditorNotes, DiffLine, DiffLineKind, FileChange, FileStatus,
};

/// Builds the details pane for `details`, with the file at `selected_file`
/// highlighted and `diff` shown as its diff.
#[must_use]
pub fn present_change_details(
    details: &ChangeDetails,
    selected_file: Option<usize>,
    diff: &[domain::DiffLine],
) -> CommitDetailViewModel {
    let files: Vec<FileChange> = details
        .files
        .iter()
        .enumerate()
        .map(|(index, file)| {
            let (dir, name) = split_path(&file.path);
            FileChange {
                status: file_status(file.kind),
                dir: dir.to_owned(),
                name: name.to_owned(),
                additions: file.additions,
                deletions: file.deletions,
                selected: selected_file == Some(index),
            }
        })
        .collect();
    let diff_path = selected_file
        .and_then(|index| details.files.get(index))
        .map(|file| file.path.clone())
        .unwrap_or_default();

    CommitDetailViewModel {
        working_tree: details.target == ChangeTarget::WorkingTree,
        title: details.subject.clone(),
        author: details.author.clone(),
        author_email: normalize_email(&details.author_email).unwrap_or_default(),
        initials: initials(&details.author),
        avatar: avatar_index(&details.author),
        date: details.date.clone(),
        sha: details.short_id.clone(),
        is_merge: details.is_merge(),
        stash: matches!(details.target, ChangeTarget::Stash(_)),
        comparison: matches!(details.target, ChangeTarget::Comparison(_)),
        additions: details.additions(),
        deletions: details.deletions(),
        files,
        diff_path,
        diff: diff.iter().map(present_diff_line).collect(),
        editor: DiffEditorNotes::default(),
    }
}

/// How a change is shown: renames show as modifications of the new path.
fn file_status(kind: ChangeKind) -> FileStatus {
    match kind {
        ChangeKind::Added => FileStatus::Added,
        ChangeKind::Deleted => FileStatus::Deleted,
        ChangeKind::Modified | ChangeKind::Renamed => FileStatus::Modified,
    }
}

/// A domain diff line as shown (without EditorConfig notes).
pub(crate) fn present_diff_line(line: &domain::DiffLine) -> DiffLine {
    DiffLine {
        kind: match line.kind {
            domain::DiffLineKind::Hunk => DiffLineKind::Hunk,
            domain::DiffLineKind::Context => DiffLineKind::Context,
            domain::DiffLineKind::Added => DiffLineKind::Added,
            domain::DiffLineKind::Deleted => DiffLineKind::Deleted,
        },
        old_line: line.old_line,
        new_line: line.new_line,
        text: line.text.clone(),
        trailing_whitespace: false,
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
    use crate::presenters::fixtures::{FIXTURE_DIFF, fixture_details, fixture_diff};

    #[test]
    fn split_path_keeps_trailing_separator_on_dir() {
        assert_eq!(split_path("src/ui/Diff.tsx"), ("src/ui/", "Diff.tsx"));
        assert_eq!(split_path("Cargo.toml"), ("", "Cargo.toml"));
        assert_eq!(split_path(""), ("", ""));
    }

    #[test]
    fn detail_describes_selected_merge_commit() {
        let detail = present_change_details(&fixture_details(), Some(0), &fixture_diff());
        assert!(!detail.working_tree);
        assert_eq!(detail.title, "Merge branch 'fix/rebase-conflict'");
        assert_eq!(detail.author, "Jonas Weber");
        assert_eq!(detail.initials, "JW");
        assert_eq!(detail.sha, "5d02e7a");
        assert!(detail.is_merge);
        assert_eq!(detail.date, "1 hr ago");
    }

    #[test]
    fn totals_sum_all_files() {
        let detail = present_change_details(&fixture_details(), Some(0), &[]);
        assert_eq!(detail.files.len(), 4);
        assert_eq!(detail.additions, 29);
        assert_eq!(detail.deletions, 129);
    }

    #[test]
    fn diff_path_is_the_selected_file() {
        let detail = present_change_details(&fixture_details(), Some(0), &fixture_diff());
        assert!(detail.files[0].selected);
        assert!(detail.files.iter().skip(1).all(|file| !file.selected));
        assert_eq!(detail.files[0].status, FileStatus::Deleted);
        assert_eq!(detail.files[0].dir, "src/legacy/");
        assert_eq!(detail.diff_path, "src/legacy/oldLog.tsx");
        assert_eq!(detail.diff.len(), FIXTURE_DIFF.len());
        assert_eq!(detail.diff[0].kind, DiffLineKind::Hunk);
        assert_eq!(detail.diff[3].kind, DiffLineKind::Deleted);
        assert_eq!(detail.diff[3].old_line, Some(40));
        assert_eq!(detail.diff[3].new_line, None);
        assert_eq!(detail.diff[5].kind, DiffLineKind::Added);
        assert_eq!(detail.diff[1].kind, DiffLineKind::Context);
    }

    #[test]
    fn no_diff_path_without_selected_file() {
        let detail = present_change_details(&fixture_details(), None, &[]);
        assert_eq!(detail.diff_path, "");
        assert!(detail.files.iter().all(|file| !file.selected));
        let detail = present_change_details(&fixture_details(), Some(99), &[]);
        assert_eq!(detail.diff_path, "");
    }

    #[test]
    fn working_tree_and_renames() {
        let mut details = fixture_details();
        details.target = ChangeTarget::WorkingTree;
        details.files[1].kind = ChangeKind::Renamed;
        details.files[2].kind = ChangeKind::Added;
        let detail = present_change_details(&details, None, &[]);
        assert!(detail.working_tree);
        assert_eq!(detail.files[1].status, FileStatus::Modified);
        assert_eq!(detail.files[2].status, FileStatus::Added);
    }

    #[test]
    fn stash_is_marked_and_never_a_merge() {
        let mut details = fixture_details();
        details.target = ChangeTarget::Stash("5ta5h".into());
        details.parent_count = 3;
        let detail = present_change_details(&details, None, &[]);
        assert!(detail.stash);
        assert!(!detail.is_merge);
        assert!(!detail.working_tree);
        assert!(!present_change_details(&fixture_details(), None, &[]).stash);
    }
}
