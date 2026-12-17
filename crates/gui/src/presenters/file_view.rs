//! Presents the file view: comparison sides, history rows, blame gutters,
//! the timeline, and picker entries.

use std::collections::HashMap;

use cherry_git_application::SurfaceBlameLine;
use cherry_git_domain::{
    BlameLine, FileChange as DomainFileChange, FileHistoryEntry, FileRevision, FileSide,
    TimelineRange, blame_age_level, format_date, layout_timeline,
};

use crate::presenters::commit_detail::split_path;
use crate::view_models::{
    BlameRowView, FileChange, FileStatus, HistoryRowView, PickerItemView, PickerSection, SideKind,
    SideLabel, TimelineLaneView, TimelinePointView, TimelineTickView,
};

/// One choice a picker offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerChoice {
    /// The section it is listed under (none for commits).
    pub section: Option<PickerSection>,
    /// Name or short id.
    pub label: String,
    /// More about it (commits: subject, author, and date).
    pub detail: String,
}

/// How `side` is titled, given the file's `history` (to name commits) and
/// the path of the other side (`other_path`: a differing path is shown).
#[must_use]
pub fn side_label(
    side: Option<&FileSide>,
    other_path: &str,
    history: &[FileHistoryEntry],
) -> SideLabel {
    let Some(side) = side else {
        return SideLabel::default();
    };
    let detail = if side.path == other_path {
        String::new()
    } else {
        side.path.clone()
    };
    match &side.revision {
        FileRevision::Working => SideLabel {
            kind: SideKind::Working,
            title: String::new(),
            detail,
        },
        FileRevision::Commit(revision) => {
            if let Some(entry) = history.iter().find(|entry| entry.id == *revision) {
                SideLabel {
                    kind: SideKind::Commit,
                    title: format!("{} · {}", entry.short_id, entry.subject),
                    detail,
                }
            } else if is_commit_id(revision) {
                SideLabel {
                    kind: SideKind::Commit,
                    title: revision.chars().take(7).collect(),
                    detail,
                }
            } else {
                SideLabel {
                    kind: SideKind::Reference,
                    title: short_ref_name(revision).to_owned(),
                    detail,
                }
            }
        }
    }
}

/// `revision` without a `refs/heads/`, `refs/remotes/`, or `refs/tags/`
/// prefix.
fn short_ref_name(revision: &str) -> &str {
    ["refs/heads/", "refs/remotes/", "refs/tags/"]
        .iter()
        .find_map(|prefix| revision.strip_prefix(prefix))
        .unwrap_or(revision)
}

fn is_commit_id(revision: &str) -> bool {
    revision.len() >= 40 && revision.chars().all(|c| c.is_ascii_hexdigit())
}

/// The history list: the uncommitted changes first when the file is
/// `dirty`, then `history`; row `selected` is marked.
#[must_use]
pub fn history_rows(
    history: &[FileHistoryEntry],
    dirty: bool,
    selected: Option<usize>,
) -> Vec<HistoryRowView> {
    let uncommitted = dirty.then(|| HistoryRowView {
        uncommitted: true,
        short_id: String::new(),
        subject: String::new(),
        author: String::new(),
        date: String::new(),
        change: cherry_git_domain::ChangeKind::Modified,
        additions: 0,
        deletions: 0,
        renamed_from: String::new(),
        selected: false,
    });
    let mut rows: Vec<HistoryRowView> = uncommitted
        .into_iter()
        .chain(history.iter().map(|entry| HistoryRowView {
            uncommitted: false,
            short_id: entry.short_id.clone(),
            subject: entry.subject.clone(),
            author: entry.author.name.clone(),
            date: format_date(entry.authored),
            change: entry.change,
            additions: entry.additions,
            deletions: entry.deletions,
            renamed_from: entry.old_path.clone().unwrap_or_default(),
            selected: false,
        }))
        .collect();
    if let Some(row) = selected.and_then(|index| rows.get_mut(index)) {
        row.selected = true;
    }
    rows
}

/// The history row of commit `id`: its position in `history`, after the
/// uncommitted row when `dirty`.
#[must_use]
pub fn history_row_of(history: &[FileHistoryEntry], dirty: bool, id: &str) -> Option<usize> {
    history
        .iter()
        .position(|entry| entry.id == id)
        .map(|index| index + usize::from(dirty))
}

/// The blame gutter: each run of lines from one commit names it on its
/// first line; shades spread from the file's oldest to newest change.
#[must_use]
pub fn blame_rows(
    lines: &[BlameLine],
    history: &[FileHistoryEntry],
    dirty: bool,
) -> Vec<BlameRowView> {
    let committed = lines.iter().filter(|line| line.commit_id.is_some());
    let oldest = committed
        .clone()
        .map(|line| line.authored.unix)
        .min()
        .unwrap_or(0);
    let newest = committed.map(|line| line.authored.unix).max().unwrap_or(0);
    let rows: HashMap<&str, usize> = history
        .iter()
        .enumerate()
        .map(|(index, entry)| (entry.id.as_str(), index + usize::from(dirty)))
        .collect();
    let mut previous: Option<Option<&str>> = None;
    lines
        .iter()
        .map(|line| {
            let id = line.commit_id.as_deref();
            let first = previous != Some(id);
            previous = Some(id);
            BlameRowView {
                number: line.line,
                text: line.text.clone(),
                first,
                short_id: id
                    .map(|id| id.chars().take(7).collect())
                    .unwrap_or_default(),
                author: line.author.name.clone(),
                date: if id.is_some() {
                    format_date(line.authored)
                } else {
                    String::new()
                },
                summary: line.summary.clone(),
                age: blame_age_level(line.authored.unix, oldest, newest),
                uncommitted: id.is_none(),
                row: match id {
                    Some(id) => rows.get(id).copied(),
                    None if dirty => Some(0),
                    None => None,
                },
            }
        })
        .collect()
}

/// The gutter of the embedded code editor for `rows`: commit, author, and
/// date on the first line of each run (`uncommitted` for lines not
/// committed yet).
#[must_use]
pub fn blame_labels(rows: &[BlameRowView], uncommitted: &str) -> Vec<SurfaceBlameLine> {
    rows.iter()
        .map(|row| SurfaceBlameLine {
            label: if !row.first {
                String::new()
            } else if row.uncommitted {
                uncommitted.to_owned()
            } else {
                format!("{}  {}  {}", row.short_id, row.author, row.date)
            },
            row: row.row,
            age: row.age,
            uncommitted: row.uncommitted,
        })
        .collect()
}

/// The timeline of `history` for `range`, ending at `now`; point rows
/// follow the history list (after the uncommitted row when `dirty`).
#[must_use]
pub fn timeline_view(
    history: &[FileHistoryEntry],
    range: TimelineRange,
    now: i64,
    dirty: bool,
) -> (
    Vec<TimelineLaneView>,
    Vec<TimelinePointView>,
    Vec<TimelineTickView>,
) {
    let timeline = layout_timeline(history, range, now);
    let lanes = timeline
        .lanes
        .iter()
        .map(|lane| TimelineLaneView {
            author: lane.author.clone(),
            commits: lane.commits,
            others: lane.others,
        })
        .collect();
    let points = timeline
        .points
        .iter()
        .map(|point| {
            let entry = &history[point.entry];
            TimelinePointView {
                x: point.x,
                lane: point.lane,
                size: point.size,
                added: point.added,
                deleted: point.deleted,
                short_id: entry.short_id.clone(),
                subject: entry.subject.clone(),
                author: entry.author.name.clone(),
                date: format_date(entry.authored),
                additions: entry.additions,
                deletions: entry.deletions,
                row: point.entry + usize::from(dirty),
            }
        })
        .collect();
    let ticks = timeline
        .ticks
        .iter()
        .map(|tick| TimelineTickView {
            x: tick.x,
            label: tick.label.clone(),
        })
        .collect();
    (lanes, points, ticks)
}

/// The commits of `history` as picker choices.
#[must_use]
pub fn commit_choices(history: &[FileHistoryEntry]) -> Vec<PickerChoice> {
    history
        .iter()
        .map(|entry| PickerChoice {
            section: None,
            label: entry.short_id.clone(),
            detail: format!(
                "{} · {} · {}",
                entry.subject,
                entry.author.name,
                format_date(entry.authored)
            ),
        })
        .collect()
}

/// The picker entries for `choices` matching `filter` (case-insensitive,
/// in the label or detail), with a heading before each section that has
/// matches.
#[must_use]
pub fn picker_items(choices: &[PickerChoice], filter: &str) -> Vec<PickerItemView> {
    let filter = filter.trim().to_lowercase();
    let mut items = Vec::new();
    let mut section = None;
    for (index, choice) in choices.iter().enumerate() {
        let matches = filter.is_empty()
            || choice.label.to_lowercase().contains(&filter)
            || choice.detail.to_lowercase().contains(&filter);
        if !matches {
            continue;
        }
        if choice.section.is_some() && choice.section != section {
            section = choice.section;
            items.push(PickerItemView {
                heading: choice.section,
                label: String::new(),
                detail: String::new(),
                item: 0,
            });
        }
        items.push(PickerItemView {
            heading: None,
            label: choice.label.clone(),
            detail: choice.detail.clone(),
            item: index,
        });
    }
    items
}

/// The first pickable entry of `items`.
#[must_use]
pub fn first_pickable(items: &[PickerItemView]) -> Option<usize> {
    items.iter().position(|item| item.heading.is_none())
}

/// The numbered lines of `text` (the File view).
#[must_use]
pub fn numbered_lines(text: &str) -> Vec<(u32, String)> {
    let body = text.strip_suffix('\n').unwrap_or(text);
    if body.is_empty() {
        return Vec::new();
    }
    body.split('\n')
        .zip(1u32..)
        .map(|(line, number)| (number, line.to_owned()))
        .collect()
}

/// The files of a commit inside `folder` (all files for the repository
/// root, `""`), with file `selected` marked.
#[must_use]
pub fn folder_files(
    files: &[DomainFileChange],
    folder: &str,
    selected: Option<usize>,
) -> Vec<FileChange> {
    inside_folder(files, folder)
        .enumerate()
        .map(|(index, file)| {
            let (dir, name) = split_path(&file.path);
            FileChange {
                status: match file.kind {
                    cherry_git_domain::ChangeKind::Added => FileStatus::Added,
                    cherry_git_domain::ChangeKind::Deleted => FileStatus::Deleted,
                    _ => FileStatus::Modified,
                },
                dir: dir.to_owned(),
                name: name.to_owned(),
                additions: file.additions,
                deletions: file.deletions,
                selected: Some(index) == selected,
            }
        })
        .collect()
}

/// The files of `files` inside `folder`.
pub fn inside_folder<'a>(
    files: &'a [DomainFileChange],
    folder: &'a str,
) -> impl Iterator<Item = &'a DomainFileChange> + 'a {
    files.iter().filter(move |file| {
        folder.is_empty()
            || file
                .path
                .strip_prefix(folder)
                .is_some_and(|rest| rest.starts_with('/'))
            || file.old_path.as_deref().is_some_and(|old| {
                old.strip_prefix(folder)
                    .is_some_and(|rest| rest.starts_with('/'))
            })
    })
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::{ChangeKind, Identity, LocalTime};

    use super::*;

    fn entry(id: &str, unix: i64) -> FileHistoryEntry {
        FileHistoryEntry {
            id: id.into(),
            short_id: id.chars().take(7).collect(),
            subject: format!("subject {id}"),
            author: Identity::new("Ann", "ann@x"),
            authored: LocalTime::new(unix, 0),
            path: "a.rs".into(),
            old_path: None,
            change: ChangeKind::Modified,
            additions: 2,
            deletions: 1,
        }
    }

    fn blame(id: Option<&str>, line: u32, unix: i64) -> BlameLine {
        BlameLine {
            line,
            commit_id: id.map(Into::into),
            author: Identity::new("Ann", "ann@x"),
            authored: LocalTime::new(unix, 0),
            summary: "s".into(),
            text: format!("line {line}"),
        }
    }

    #[test]
    fn sides_are_titled_by_what_they_are() {
        let history = [entry("aaaaaaaaaa", 0)];
        let working = side_label(Some(&FileSide::working("a.rs")), "a.rs", &history);
        assert_eq!(working.kind, SideKind::Working);
        assert_eq!(working.detail, "");
        let commit = side_label(
            Some(&FileSide::commit("aaaaaaaaaa", "old.rs")),
            "a.rs",
            &history,
        );
        assert_eq!(commit.kind, SideKind::Commit);
        assert_eq!(commit.title, "aaaaaaa · subject aaaaaaaaaa");
        assert_eq!(commit.detail, "old.rs");
        let unknown = "b".repeat(40);
        let other = side_label(Some(&FileSide::commit(&unknown, "a.rs")), "a.rs", &history);
        assert_eq!(
            (other.kind, other.title.as_str()),
            (SideKind::Commit, "bbbbbbb")
        );
        let tag = side_label(
            Some(&FileSide::commit("refs/tags/v1.0", "a.rs")),
            "a.rs",
            &history,
        );
        assert_eq!(
            (tag.kind, tag.title.as_str()),
            (SideKind::Reference, "v1.0")
        );
        let branch = side_label(
            Some(&FileSide::commit("refs/remotes/origin/main", "a.rs")),
            "a.rs",
            &history,
        );
        assert_eq!(branch.title, "origin/main");
        let plain = side_label(Some(&FileSide::commit("HEAD~2", "a.rs")), "a.rs", &history);
        assert_eq!(plain.title, "HEAD~2");
        assert_eq!(side_label(None, "a.rs", &history).kind, SideKind::None);
    }

    #[test]
    fn history_rows_put_uncommitted_changes_first() {
        let history = [entry("a1", 86_400), entry("b2", 0)];
        let rows = history_rows(&history, true, Some(1));
        assert_eq!(rows.len(), 3);
        assert!(rows[0].uncommitted);
        assert!(rows[1].selected);
        assert_eq!(rows[1].date, "1970-01-02");
        assert_eq!(history_row_of(&history, true, "b2"), Some(2));
        assert_eq!(history_row_of(&history, false, "b2"), Some(1));
        assert_eq!(history_row_of(&history, false, "zz"), None);
        assert!(!history_rows(&history, false, None)[0].uncommitted);
    }

    #[test]
    fn blame_runs_name_their_commit_once_and_link_to_rows() {
        let history = [entry("new", 200), entry("old", 100)];
        let lines = [
            blame(Some("old"), 1, 100),
            blame(Some("old"), 2, 100),
            blame(Some("new"), 3, 200),
            blame(None, 4, 300),
        ];
        let rows = blame_rows(&lines, &history, true);
        assert!(rows[0].first);
        assert!(!rows[1].first);
        assert!(rows[2].first);
        assert_eq!(rows[0].age, 0);
        assert_eq!(rows[2].age, 4);
        assert_eq!(rows[0].row, Some(2));
        assert_eq!(rows[2].row, Some(1));
        assert!(rows[3].uncommitted);
        assert_eq!(rows[3].row, Some(0));
        assert_eq!(rows[3].date, "");
        assert_eq!(blame_rows(&lines, &history, false)[3].row, None);
    }

    #[test]
    fn timeline_points_link_to_history_rows() {
        let history = [entry("a", 1_000_000), entry("b", 900_000)];
        let (lanes, points, ticks) = timeline_view(&history, TimelineRange::All, 1_000_000, true);
        assert_eq!(lanes.len(), 1);
        assert_eq!(points.len(), 2);
        // Oldest first.
        assert_eq!(points[0].row, 2);
        assert_eq!(points[1].row, 1);
        assert_eq!(points[1].short_id, "a");
        assert!(!ticks.is_empty());
    }

    #[test]
    fn pickers_filter_and_head_sections() {
        let choices = [
            PickerChoice {
                section: Some(PickerSection::Branches),
                label: "main".into(),
                detail: String::new(),
            },
            PickerChoice {
                section: Some(PickerSection::Branches),
                label: "feature".into(),
                detail: String::new(),
            },
            PickerChoice {
                section: Some(PickerSection::Tags),
                label: "v1".into(),
                detail: String::new(),
            },
        ];
        let all = picker_items(&choices, "");
        assert_eq!(all.len(), 5);
        assert_eq!(all[0].heading, Some(PickerSection::Branches));
        assert_eq!(all[3].heading, Some(PickerSection::Tags));
        assert_eq!(all[4].item, 2);
        assert_eq!(first_pickable(&all), Some(1));
        let filtered = picker_items(&choices, " FEAT ");
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[1].label, "feature");
        assert!(picker_items(&choices, "zzz").is_empty());
        assert_eq!(first_pickable(&[]), None);
        let commits = commit_choices(&[entry("abcdef12", 0)]);
        assert_eq!(commits[0].label, "abcdef1");
        assert!(commits[0].detail.contains("Ann"));
        assert_eq!(picker_items(&commits, "subject")[0].heading, None);
    }

    #[test]
    fn file_lines_are_numbered() {
        assert_eq!(
            numbered_lines("a\nb\n"),
            [(1, "a".to_owned()), (2, "b".to_owned())]
        );
        assert!(numbered_lines("").is_empty());
        assert_eq!(numbered_lines("x").len(), 1);
    }

    #[test]
    fn folder_files_keep_only_the_folder() {
        let file = |path: &str, old: Option<&str>, kind| DomainFileChange {
            path: path.into(),
            old_path: old.map(Into::into),
            kind,
            additions: 1,
            deletions: 0,
        };
        let files = [
            file("docs/a.md", None, ChangeKind::Added),
            file("docsx/b.md", None, ChangeKind::Modified),
            file("src/c.rs", Some("docs/c.rs"), ChangeKind::Renamed),
            file("docs/d.md", None, ChangeKind::Deleted),
        ];
        let shown = folder_files(&files, "docs", Some(1));
        assert_eq!(shown.len(), 3);
        assert_eq!(shown[0].status, FileStatus::Added);
        assert_eq!(
            (shown[0].dir.as_str(), shown[0].name.as_str()),
            ("docs/", "a.md")
        );
        assert!(shown[1].selected);
        assert_eq!(shown[2].status, FileStatus::Deleted);
        assert_eq!(folder_files(&files, "", None).len(), 4);
    }
}
