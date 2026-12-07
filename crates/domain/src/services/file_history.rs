//! Rules over a file's history: which two versions "Open Changes with
//! Previous Revision" compares, and how old a blamed line looks.

use crate::entities::change_details::ChangeKind;
use crate::entities::file_history::{FileComparison, FileHistoryEntry, FileSide};
use crate::services::insights::calendar::{LocalTime, civil_from_days};

/// Shades a blame gutter uses, from the oldest change (0) to the newest.
pub const BLAME_AGE_LEVELS: u8 = 5;

/// The two versions of the file at `path` that "Open Changes with Previous
/// Revision" compares, given whether the file has uncommitted changes
/// (`dirty`) and its `history` (newest first, following renames).
///
/// - With uncommitted changes: the file in its last commit against the
///   file on disk.
/// - Without: the file in its last commit against the version before it
///   (under its earlier name when that commit renamed it); a file added in
///   its last commit is compared with nothing (all added).
///
/// `None` when the file was never committed (nothing to compare with).
#[must_use]
pub fn previous_revision(
    path: &str,
    dirty: bool,
    history: &[FileHistoryEntry],
) -> Option<FileComparison> {
    let last = history.first()?;
    if dirty {
        return Some(FileComparison::new(
            FileSide::commit(&last.id, &last.path),
            FileSide::working(path),
        ));
    }
    let right = FileSide::commit(&last.id, &last.path);
    match history.get(1) {
        Some(before) if last.change != ChangeKind::Added => {
            let before_path = last.old_path.as_deref().unwrap_or(&before.path);
            Some(FileComparison::new(
                FileSide::commit(&before.id, before_path),
                right,
            ))
        }
        _ => Some(FileComparison { left: None, right }),
    }
}

/// How old a change at `time` is among the changes of one file, from 0 (as
/// old as the oldest, `oldest`) to `BLAME_AGE_LEVELS - 1` (as new as the
/// newest, `newest`), on a linear scale. A file whose changes all share
/// one time shows them as newest.
#[must_use]
pub fn blame_age_level(time: i64, oldest: i64, newest: i64) -> u8 {
    let top = BLAME_AGE_LEVELS - 1;
    if newest <= oldest {
        return top;
    }
    let span = i128::from(newest) - i128::from(oldest);
    let offset = (i128::from(time) - i128::from(oldest)).clamp(0, span);
    let level = offset * i128::from(top) / span;
    u8::try_from(level).unwrap_or(top)
}

/// `time` as a local date, `YYYY-MM-DD` (the same in every language).
#[must_use]
pub fn format_date(time: LocalTime) -> String {
    let date = civil_from_days(time.day());
    format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::file_history::FileRevision;
    use crate::entities::insights::Identity;

    fn entry(id: &str, path: &str, change: ChangeKind, old_path: Option<&str>) -> FileHistoryEntry {
        FileHistoryEntry {
            id: id.into(),
            short_id: id.into(),
            subject: String::new(),
            author: Identity::new("A", "a@x"),
            authored: LocalTime::new(0, 0),
            path: path.into(),
            old_path: old_path.map(Into::into),
            change,
            additions: 1,
            deletions: 0,
        }
    }

    #[test]
    fn uncommitted_changes_compare_the_last_commit_with_the_disk() {
        let history = [
            entry("b", "a.rs", ChangeKind::Modified, None),
            entry("a", "a.rs", ChangeKind::Added, None),
        ];
        assert_eq!(
            previous_revision("a.rs", true, &history),
            Some(FileComparison::new(
                FileSide::commit("b", "a.rs"),
                FileSide::working("a.rs")
            ))
        );
    }

    #[test]
    fn a_clean_file_compares_its_last_two_versions() {
        let history = [
            entry("b", "a.rs", ChangeKind::Modified, None),
            entry("a", "a.rs", ChangeKind::Added, None),
        ];
        let comparison = previous_revision("a.rs", false, &history).unwrap();
        assert_eq!(comparison.left, Some(FileSide::commit("a", "a.rs")));
        assert_eq!(comparison.right, FileSide::commit("b", "a.rs"));
    }

    #[test]
    fn a_rename_compares_with_the_earlier_name() {
        let history = [
            entry("b", "new.rs", ChangeKind::Renamed, Some("old.rs")),
            entry("a", "old.rs", ChangeKind::Added, None),
        ];
        let comparison = previous_revision("new.rs", false, &history).unwrap();
        assert_eq!(comparison.left, Some(FileSide::commit("a", "old.rs")));
        assert_eq!(comparison.right.path, "new.rs");
    }

    #[test]
    fn a_file_added_last_is_compared_with_nothing() {
        let history = [entry("a", "a.rs", ChangeKind::Added, None)];
        let comparison = previous_revision("a.rs", false, &history).unwrap();
        assert_eq!(comparison.left, None);
        assert_eq!(
            comparison.right.revision,
            FileRevision::Commit("a".to_owned())
        );
        // Re-added after a deletion: also nothing before it.
        let history = [
            entry("c", "a.rs", ChangeKind::Added, None),
            entry("b", "a.rs", ChangeKind::Deleted, None),
        ];
        assert_eq!(
            previous_revision("a.rs", false, &history).unwrap().left,
            None
        );
    }

    #[test]
    fn a_file_never_committed_has_no_previous_revision() {
        assert_eq!(previous_revision("a.rs", true, &[]), None);
        assert_eq!(previous_revision("a.rs", false, &[]), None);
    }

    #[test]
    fn age_levels_spread_between_oldest_and_newest() {
        assert_eq!(blame_age_level(100, 100, 200), 0);
        assert_eq!(blame_age_level(200, 100, 200), BLAME_AGE_LEVELS - 1);
        assert_eq!(blame_age_level(150, 100, 200), 2);
        // Out of range is clamped.
        assert_eq!(blame_age_level(50, 100, 200), 0);
        assert_eq!(blame_age_level(500, 100, 200), BLAME_AGE_LEVELS - 1);
        // One moment only: newest.
        assert_eq!(blame_age_level(7, 7, 7), BLAME_AGE_LEVELS - 1);
        assert_eq!(blame_age_level(i64::MIN, i64::MIN, i64::MAX), 0);
    }

    #[test]
    fn dates_are_local_and_padded() {
        // 2024-03-01 00:30 UTC is still February 29 at UTC-1.
        let time = LocalTime::new(1_709_253_000, 0);
        assert_eq!(format_date(time), "2024-03-01");
        assert_eq!(
            format_date(LocalTime::new(1_709_253_000, -60)),
            "2024-02-29"
        );
    }
}
