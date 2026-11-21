//! Placeholder repository content shown until real repositories can be
//! opened. Mirrors the sample repository of the design reference
//! (`docs/Git Client Design Mock.html`).

use crate::view_models::{DiffLineKind, FileStatus, RefKind, TerminalLineKind};

use super::history::HistoryEntry;

/// Path of the placeholder repository, as shown in the sidebar.
pub const MOCK_REPO_PATH: &str = "~/code/orbit-api";

/// Index of the history row selected at startup (the `main` merge commit).
pub const MOCK_SELECTED_ROW: usize = 2;

/// Authors in the order of the avatar palette.
pub const MOCK_AUTHORS: [&str; 5] = [
    "Maya Chen",
    "Jonas Weber",
    "Priya Raman",
    "Leo Martins",
    "You",
];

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
        working_tree_files: None,
        message,
        author,
        date,
        parents,
        refs,
    }
}

/// Placeholder history, newest first. The first entry is the working tree.
pub const MOCK_HISTORY: [HistoryEntry<'static>; 19] = [
    HistoryEntry {
        id: "WORK",
        working_tree_files: Some(super::status_bar::MOCK_CHANGED_FILES),
        message: "",
        author: "You",
        date: "now",
        parents: &["5d02e7a"],
        refs: &[],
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
pub const MOCK_COMMIT_FILES: [(FileStatus, &str, u32, u32); 4] = [
    (FileStatus::Deleted, "src/legacy/oldLog.tsx", 0, 120),
    (FileStatus::Modified, "CHANGELOG.md", 18, 0),
    (FileStatus::Modified, "Cargo.toml", 2, 2),
    (FileStatus::Modified, "src/ui/Diff.tsx", 9, 7),
];

/// Diff shown for the selected file: kind, old line, new line, text.
pub const MOCK_DIFF: [(DiffLineKind, Option<u32>, Option<u32>, &str); 21] = [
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

/// Terminal scrollback: kind and text.
pub const MOCK_TERMINAL_LINES: [(TerminalLineKind, &str); 4] = [
    (TerminalLineKind::Command, "git fetch --all --prune"),
    (TerminalLineKind::Output, "From github.com:orbit/orbit-api"),
    (
        TerminalLineKind::Success,
        "   9f2b6d3..5d02e7a  main -> origin/main",
    ),
    (
        TerminalLineKind::Output,
        " - [deleted]         (none)     -> origin/fix/old-graph",
    ),
];

/// Shell name shown on the terminal tab.
pub const MOCK_SHELL: &str = "zsh";
