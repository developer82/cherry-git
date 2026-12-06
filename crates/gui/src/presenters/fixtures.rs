//! Test fixtures: the sample repository of the design reference
//! (`docs/Git Client Design Mock.html`), as history entries, a repository
//! snapshot, and change details.

use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use cherry_git_domain::{
    AheadBehind, ChangeDetails, ChangeKind, ChangeTarget, Commit, DiffLine, Head, LocalBranch,
    RemoteBranch, RepositorySnapshot, Stash, Submodule, Tag, UpstreamState, WorkingTreeStatus,
    Worktree,
};

use crate::view_models::{DiffLineKind, FileStatus, RefKind};

use super::history::HistoryEntry;

/// Name of the sample repository.
pub const FIXTURE_REPO_NAME: &str = "orbit-api";
/// Checked-out branch of the sample repository.
pub const FIXTURE_BRANCH: &str = "main";
/// Uncommitted changed and staged files.
pub const FIXTURE_CHANGED_FILES: u32 = 3;
pub const FIXTURE_STAGED_FILES: u32 = 2;

/// Index of the history row selected at startup (the `main` merge commit).
pub const FIXTURE_SELECTED_ROW: usize = 2;

const fn commit(
    id: &'static str,
    message: &'static str,
    author: &'static str,
    date: &'static str,
    parents: &'static [&'static str],
    refs: &'static [(RefKind, &'static str)],
) -> HistoryEntry<'static> {
    HistoryEntry {
        id,
        short_id: id,
        working_tree_files: None,
        message,
        author,
        author_email: "",
        date,
        parents,
        refs,
        unpushed: false,
        upstream: None,
    }
}

/// Placeholder history, newest first. The first entry is the working tree.
pub const FIXTURE_HISTORY: [HistoryEntry<'static>; 19] = [
    HistoryEntry {
        id: "WORK",
        short_id: "",
        working_tree_files: Some(FIXTURE_CHANGED_FILES),
        message: "",
        author: "You",
        author_email: "",
        date: "now",
        parents: &["5d02e7a"],
        refs: &[],
        unpushed: false,
        upstream: None,
    },
    commit(
        "a1f3c92",
        "Stream agent responses into side panel",
        "Maya Chen",
        "12 min ago",
        &["e90c4b1"],
        &[(RefKind::Branch, "feature/agent-panel")],
    ),
    commit(
        "5d02e7a",
        "Merge branch 'fix/rebase-conflict'",
        "Jonas Weber",
        "1 hr ago",
        &["c41a8f0", "9f2b6d3"],
        &[(RefKind::Head, "main"), (RefKind::Remote, "origin/main")],
    ),
    commit(
        "9f2b6d3",
        "Handle detached HEAD during interactive rebase",
        "Priya Raman",
        "3 hr ago",
        &["3ac7e15"],
        &[(RefKind::Branch, "fix/rebase-conflict")],
    ),
    commit(
        "e90c4b1",
        "Agent: propose git commands with dry-run preview",
        "Maya Chen",
        "5 hr ago",
        &["b77d215"],
        &[],
    ),
    commit(
        "c41a8f0",
        "Bump libgit2 to 1.8.1",
        "Leo Martins",
        "Yesterday",
        &["08d9e44"],
        &[],
    ),
    commit(
        "3ac7e15",
        "Detect rebase conflicts before applying patches",
        "Priya Raman",
        "Yesterday",
        &["08d9e44"],
        &[],
    ),
    commit(
        "b77d215",
        "Scaffold agent side panel and context chips",
        "Maya Chen",
        "2 days ago",
        &["08d9e44"],
        &[],
    ),
    commit(
        "08d9e44",
        "Release 2.4.0",
        "Jonas Weber",
        "Nov 14",
        &["d1c6f20"],
        &[(RefKind::Tag, "v2.4.0")],
    ),
    commit(
        "d1c6f20",
        "Merge pull request #212 from release/2.4",
        "Jonas Weber",
        "Nov 14",
        &["6e4a0b8", "f53c1aa"],
        &[],
    ),
    commit(
        "f53c1aa",
        "Update changelog for 2.4",
        "Leo Martins",
        "Nov 13",
        &["2b9e7c4"],
        &[(RefKind::Branch, "release/2.4")],
    ),
    commit(
        "6e4a0b8",
        "Speed up log rendering with virtualized rows",
        "Maya Chen",
        "Nov 13",
        &["2b9e7c4"],
        &[],
    ),
    commit(
        "2b9e7c4",
        "Fix diff gutter alignment on HiDPI displays",
        "Priya Raman",
        "Nov 12",
        &["aa31f6e"],
        &[],
    ),
    commit(
        "aa31f6e",
        "Add worktree support to sidebar",
        "Leo Martins",
        "Nov 11",
        &["41d7b02"],
        &[],
    ),
    commit(
        "41d7b02",
        "Merge branch 'feature/stash-ui'",
        "Jonas Weber",
        "Nov 10",
        &["0c9e3d5", "7d5512a"],
        &[],
    ),
    commit(
        "7d5512a",
        "Stash: apply, pop and drop from context menu",
        "Maya Chen",
        "Nov 9",
        &["0c9e3d5"],
        &[],
    ),
    commit(
        "0c9e3d5",
        "Release 2.3.1",
        "Jonas Weber",
        "Nov 6",
        &["e1b4a77"],
        &[(RefKind::Tag, "v2.3.1")],
    ),
    commit(
        "e1b4a77",
        "Introduce command palette",
        "Leo Martins",
        "Nov 4",
        &["c0ffee1"],
        &[],
    ),
    commit(
        "c0ffee1",
        "Persist window layout between sessions",
        "Priya Raman",
        "Nov 2",
        &[],
        &[],
    ),
];

/// Files changed by the selected commit: status, path, added, deleted.
pub const FIXTURE_COMMIT_FILES: [(FileStatus, &str, u32, u32); 4] = [
    (FileStatus::Deleted, "src/legacy/oldLog.tsx", 0, 120),
    (FileStatus::Modified, "CHANGELOG.md", 18, 0),
    (FileStatus::Modified, "Cargo.toml", 2, 2),
    (FileStatus::Modified, "src/ui/Diff.tsx", 9, 7),
];

/// Diff shown for the selected file: kind, old line, new line, text.
pub const FIXTURE_DIFF: [(DiffLineKind, Option<u32>, Option<u32>, &str); 21] = [
    (
        DiffLineKind::Hunk,
        None,
        None,
        "@@ -38,9 +38,14 @@ export function AgentPanel()",
    ),
    (
        DiffLineKind::Context,
        Some(38),
        Some(38),
        "  const [messages, setMessages] = useState([]);",
    ),
    (
        DiffLineKind::Context,
        Some(39),
        Some(39),
        "  const scrollRef = useRef(null);",
    ),
    (
        DiffLineKind::Deleted,
        Some(40),
        None,
        "  const reply = await agent.complete(prompt);",
    ),
    (
        DiffLineKind::Deleted,
        Some(41),
        None,
        "  setMessages(m => [...m, reply]);",
    ),
    (
        DiffLineKind::Added,
        None,
        Some(40),
        "  const stream = agent.stream(prompt, { context });",
    ),
    (
        DiffLineKind::Added,
        None,
        Some(41),
        "  for await (const chunk of stream) {",
    ),
    (
        DiffLineKind::Added,
        None,
        Some(42),
        "    setMessages(m => appendChunk(m, chunk));",
    ),
    (
        DiffLineKind::Added,
        None,
        Some(43),
        "    scrollRef.current?.scrollTo({ top: 1e9 });",
    ),
    (DiffLineKind::Added, None, Some(44), "  }"),
    (DiffLineKind::Context, Some(42), Some(45), ""),
    (
        DiffLineKind::Context,
        Some(43),
        Some(46),
        "  if (reply.commands?.length) {",
    ),
    (
        DiffLineKind::Added,
        None,
        Some(47),
        "    // never execute without approval",
    ),
    (
        DiffLineKind::Context,
        Some(44),
        Some(48),
        "    setPending(reply.commands);",
    ),
    (DiffLineKind::Context, Some(45), Some(49), "  }"),
    (
        DiffLineKind::Hunk,
        None,
        None,
        "@@ -71,6 +76,7 @@ function ContextChip({ ref })",
    ),
    (DiffLineKind::Context, Some(71), Some(76), "  return ("),
    (
        DiffLineKind::Deleted,
        Some(72),
        None,
        "    <Chip icon=\"commit\">{ref.sha}</Chip>",
    ),
    (
        DiffLineKind::Added,
        None,
        Some(77),
        "    <Chip icon=\"commit\" onRemove={onRemove}>",
    ),
    (
        DiffLineKind::Added,
        None,
        Some(78),
        "      {ref.sha.slice(0, 7)}</Chip>",
    ),
    (DiffLineKind::Context, Some(73), Some(79), "  );"),
];

/// The sample repository: [`FIXTURE_HISTORY`] without the working-tree row,
/// with the design's branches, remotes, tags, stashes, submodules, and a
/// worktree. `main` is checked out, one commit ahead of `origin/main`.
#[must_use]
pub fn fixture_snapshot() -> RepositorySnapshot {
    let local = |name: &str, tip: &str, upstream| LocalBranch {
        name: name.to_owned(),
        tip: tip.to_owned(),
        upstream,
    };
    let remote = |name: &str, tip: &str| RemoteBranch {
        name: name.to_owned(),
        tip: tip.to_owned(),
    };
    let tag = |name: &str, target: &str, date: &str| Tag {
        name: name.to_owned(),
        target: target.to_owned(),
        date: date.to_owned(),
    };
    RepositorySnapshot {
        root: PathBuf::from("/home/me/code").join(FIXTURE_REPO_NAME),
        head: Head::Branch(FIXTURE_BRANCH.to_owned()),
        head_commit: Some("5d02e7a".to_owned()),
        upstream: Some(AheadBehind {
            ahead: 1,
            behind: 0,
        }),
        unpublished_commits: None,
        unpushed_commit_ids: vec!["5d02e7a".to_owned()],
        local_branches: vec![
            local(
                "feature/agent-panel",
                "a1f3c92",
                UpstreamState::Tracking(AheadBehind {
                    ahead: 3,
                    behind: 1,
                }),
            ),
            local("fix/rebase-conflict", "9f2b6d3", UpstreamState::Gone),
            local(
                FIXTURE_BRANCH,
                "5d02e7a",
                UpstreamState::Tracking(AheadBehind {
                    ahead: 1,
                    behind: 0,
                }),
            ),
            local("release/2.4", "f53c1aa", UpstreamState::None),
        ],
        remote_branches: vec![
            remote("origin/develop", "0000001"),
            remote("origin/feature/agent-panel", "0000002"),
            remote("origin/main", "5d02e7a"),
        ],
        tags: vec![
            tag("v2.4.0", "08d9e44", "2026-11-14"),
            tag("v2.3.1", "0c9e3d5", "2026-11-06"),
        ],
        stashes: vec![
            Stash {
                index: 0,
                id: "5ta5h00000000000000000000000000000000000".to_owned(),
                created: Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000)),
                message: "tweak lane colors".to_owned(),
            },
            Stash {
                index: 1,
                id: "5ta5h11111111111111111111111111111111111".to_owned(),
                created: None,
                message: "spike markdown".to_owned(),
            },
        ],
        submodules: vec![Submodule {
            path: "vendor/libgit2".to_owned(),
            commit: "a3c91e0aa3c91e0aa3c91e0aa3c91e0aa3c91e0a".to_owned(),
        }],
        worktrees: vec![Worktree {
            path: PathBuf::from("/home/me/code/orbit-api-hotfix"),
            branch: Some("hotfix".to_owned()),
        }],
        commits: FIXTURE_HISTORY[1..]
            .iter()
            .map(|entry| Commit {
                id: entry.id.to_owned(),
                short_id: entry.short_id.to_owned(),
                parents: entry.parents.iter().map(|&p| p.to_owned()).collect(),
                author: entry.author.to_owned(),
                author_email: fixture_email(entry.author),
                date: entry.date.to_owned(),
                subject: entry.message.to_owned(),
            })
            .collect(),
        working_tree: WorkingTreeStatus {
            changed: FIXTURE_CHANGED_FILES,
            staged: FIXTURE_STAGED_FILES,
            lines: cherry_git_domain::LineCounts {
                added: 42,
                deleted: 7,
            },
            ..WorkingTreeStatus::default()
        },
        last_fetch: None,
        remote_url: Some("git@github.com:orbit/orbit-api.git".to_owned()),
        remotes: vec!["origin".to_owned()],
        operation: None,
    }
}

/// Email address of a fixture author, e.g. `jonas.weber@example.com`.
#[must_use]
pub fn fixture_email(author: &str) -> String {
    format!("{}@example.com", author.to_lowercase().replace(' ', "."))
}

/// Details of the selected merge commit (`5d02e7a`).
#[must_use]
pub fn fixture_details() -> ChangeDetails {
    let entry = &FIXTURE_HISTORY[FIXTURE_SELECTED_ROW];
    ChangeDetails {
        target: ChangeTarget::Commit(entry.id.to_owned()),
        short_id: entry.short_id.to_owned(),
        subject: entry.message.to_owned(),
        body: String::new(),
        author: entry.author.to_owned(),
        author_email: fixture_email(entry.author),
        date: entry.date.to_owned(),
        parent_count: entry.parents.len(),
        files: FIXTURE_COMMIT_FILES
            .iter()
            .map(
                |&(status, path, additions, deletions)| cherry_git_domain::FileChange {
                    path: path.to_owned(),
                    old_path: None,
                    kind: match status {
                        FileStatus::Added => ChangeKind::Added,
                        FileStatus::Deleted => ChangeKind::Deleted,
                        FileStatus::Modified => ChangeKind::Modified,
                    },
                    additions,
                    deletions,
                },
            )
            .collect(),
    }
}

/// Diff of the first changed file of [`fixture_details`].
#[must_use]
pub fn fixture_diff() -> Vec<DiffLine> {
    FIXTURE_DIFF
        .iter()
        .map(|&(kind, old_line, new_line, text)| DiffLine {
            kind: match kind {
                DiffLineKind::Hunk => cherry_git_domain::DiffLineKind::Hunk,
                DiffLineKind::Context => cherry_git_domain::DiffLineKind::Context,
                DiffLineKind::Added => cherry_git_domain::DiffLineKind::Added,
                DiffLineKind::Deleted => cherry_git_domain::DiffLineKind::Deleted,
            },
            old_line,
            new_line,
            text: text.to_owned(),
            crlf: false,
            missing_newline: false,
        })
        .collect()
}
