//! Parsers for the machine-readable output of the git commands used by
//! [`super::GitCli`]. Pure functions over bytes or text, so every format is
//! unit-tested without running git.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use cherry_git_domain::{
    AheadBehind, ChangeKind, Commit, DiffLine, DiffLineKind, EntryState, FileChange, Head, HunkId,
    LineCounts, LocalBranch, RemoteBranch, Stash, Tag, UpstreamState, WorkingDiff,
    WorkingTreeChanges, WorkingTreeEntry, WorkingTreeStatus, Worktree,
};

/// Field separator used in `--format` strings (`%x1f` / `%1f`).
pub(crate) const FIELD_SEPARATOR: char = '\u{1f}';

/// Most diff lines kept for one file; longer diffs are cut off.
pub(crate) const MAX_DIFF_LINES: usize = 5000;

/// Unchanged lines git shows around each change to show the whole file:
/// more than any diff keeps ([`MAX_DIFF_LINES`] cuts it off first).
pub(crate) const FULL_FILE_CONTEXT: &str = "--unified=1000000";

/// A parse failure: what was wrong with the output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParseError(pub String);

impl ParseError {
    fn new(detail: impl Into<String>) -> Self {
        Self(detail.into())
    }
}

/// Splits `-z` output into its NUL-terminated records (no empty trailer).
fn nul_records(output: &str) -> impl Iterator<Item = &str> {
    output.split('\0').filter(|record| !record.is_empty())
}

// ── status ───────────────────────────────────────────────────────────────

/// Result of `git status --porcelain=v2 --branch -z`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Status {
    pub head: Head,
    pub head_commit: Option<String>,
    pub upstream: Option<AheadBehind>,
    pub working_tree: WorkingTreeStatus,
    /// The changed files the counts were made from.
    pub changes: WorkingTreeChanges,
}

/// Parses `git status --porcelain=v2 --branch -z` output.
pub(crate) fn parse_status(output: &str) -> Result<Status, ParseError> {
    let mut oid = None;
    let mut branch = None;
    let mut upstream = None;
    let mut has_upstream = false;
    let mut working_tree = WorkingTreeStatus::default();
    let mut entries = Vec::new();

    let mut records = nul_records(output);
    while let Some(record) = records.next() {
        if let Some(header) = record.strip_prefix("# ") {
            let (key, value) = header.split_once(' ').unwrap_or((header, ""));
            match key {
                "branch.oid" => oid = Some(value.to_owned()),
                "branch.head" => branch = Some(value.to_owned()),
                "branch.upstream" => has_upstream = true,
                "branch.ab" => upstream = Some(parse_ahead_behind(value)?),
                _ => {}
            }
            continue;
        }
        let (kind, rest) = record.split_once(' ').unwrap_or((record, ""));
        match kind {
            "1" | "2" => {
                let codes = rest.as_bytes();
                let fields = if kind == "1" { 8 } else { 9 };
                let path = rest.splitn(fields, ' ').nth(fields - 1);
                let path = path.ok_or_else(|| ParseError::new("status entry without a path"))?;
                // Renames are followed by a record with the original path.
                let old_path = if kind == "2" {
                    records.next().map(str::to_owned)
                } else {
                    None
                };
                let entry = WorkingTreeEntry {
                    path: path.to_owned(),
                    old_path,
                    staged: entry_state(codes.first().copied()),
                    unstaged: entry_state(codes.get(1).copied()),
                    conflicted: false,
                };
                working_tree.changed += 1;
                if entry.staged.is_changed() {
                    working_tree.staged += 1;
                }
                entries.push(entry);
            }
            "u" => {
                let path = rest
                    .splitn(10, ' ')
                    .nth(9)
                    .ok_or_else(|| ParseError::new("conflict entry without a path"))?;
                working_tree.changed += 1;
                working_tree.conflicted += 1;
                entries.push(WorkingTreeEntry::conflict(path));
            }
            "?" => {
                working_tree.changed += 1;
                working_tree.untracked += 1;
                entries.push(WorkingTreeEntry::untracked(rest));
            }
            _ => {}
        }
    }

    let branch = branch.ok_or_else(|| ParseError::new("missing branch.head"))?;
    let oid = oid.ok_or_else(|| ParseError::new("missing branch.oid"))?;
    let head_commit = (oid != "(initial)").then_some(oid);
    let head = match (branch.as_str(), &head_commit) {
        ("(detached)", Some(commit)) => Head::Detached(commit.clone()),
        ("(detached)", None) => return Err(ParseError::new("detached HEAD without a commit")),
        (_, None) => Head::Unborn(branch),
        (_, Some(_)) => Head::Branch(branch),
    };
    // `branch.ab` is missing when the upstream is gone.
    let upstream = if has_upstream { upstream } else { None };
    Ok(Status {
        head,
        head_commit,
        upstream,
        working_tree,
        changes: WorkingTreeChanges::new(entries),
    })
}

/// One side of a porcelain v2 `XY` status code.
fn entry_state(code: Option<u8>) -> EntryState {
    match code {
        Some(b'M') => EntryState::Modified,
        Some(b'T') => EntryState::TypeChanged,
        // Copies are new files as far as the index is concerned.
        Some(b'A' | b'C') => EntryState::Added,
        Some(b'D') => EntryState::Deleted,
        Some(b'R') => EntryState::Renamed,
        _ => EntryState::Unchanged,
    }
}

/// Parses `+A -B`.
fn parse_ahead_behind(value: &str) -> Result<AheadBehind, ParseError> {
    let mut parts = value.split_whitespace();
    let ahead = parts
        .next()
        .and_then(|part| part.strip_prefix('+'))
        .and_then(|count| count.parse().ok());
    let behind = parts
        .next()
        .and_then(|part| part.strip_prefix('-'))
        .and_then(|count| count.parse().ok());
    match (ahead, behind) {
        (Some(ahead), Some(behind)) => Ok(AheadBehind { ahead, behind }),
        _ => Err(ParseError::new(format!("bad branch.ab value {value:?}"))),
    }
}

// ── refs ─────────────────────────────────────────────────────────────────

/// `--format` for [`parse_refs`]: refname, objectname, peeled objectname,
/// upstream, upstream tracking state, creator date.
pub(crate) const REFS_FORMAT: &str = "%(refname)%1f%(objectname)%1f%(*objectname)%1f%(upstream)%1f%(upstream:track)%1f%(creatordate:short)";

/// Branches and tags from `git for-each-ref`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Refs {
    pub local: Vec<LocalBranch>,
    pub remote: Vec<RemoteBranch>,
    pub tags: Vec<Tag>,
}

/// Parses `git for-each-ref --format=REFS_FORMAT refs/heads refs/remotes
/// refs/tags`. Remote `HEAD` aliases are skipped; tags are sorted newest
/// first.
pub(crate) fn parse_refs(output: &str) -> Result<Refs, ParseError> {
    let mut refs = Refs::default();
    for line in output.lines().filter(|line| !line.is_empty()) {
        let fields: Vec<&str> = line.split(FIELD_SEPARATOR).collect();
        let [refname, object, peeled, upstream, track, date] = fields[..] else {
            return Err(ParseError::new(format!("bad ref line {line:?}")));
        };
        if let Some(name) = refname.strip_prefix("refs/heads/") {
            refs.local.push(LocalBranch {
                name: name.to_owned(),
                tip: object.to_owned(),
                upstream: upstream_state(upstream, track),
            });
        } else if let Some(name) = refname.strip_prefix("refs/remotes/") {
            if !name.ends_with("/HEAD") {
                refs.remote.push(RemoteBranch {
                    name: name.to_owned(),
                    tip: object.to_owned(),
                });
            }
        } else if let Some(name) = refname.strip_prefix("refs/tags/") {
            let target = if peeled.is_empty() { object } else { peeled };
            refs.tags.push(Tag {
                name: name.to_owned(),
                target: target.to_owned(),
                date: date.to_owned(),
            });
        }
    }
    refs.tags
        .sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.name.cmp(&b.name)));
    Ok(refs)
}

/// Upstream state from `%(upstream)` and `%(upstream:track)` (e.g.
/// `[ahead 1, behind 2]`, `[gone]`, or empty when in sync).
fn upstream_state(upstream: &str, track: &str) -> UpstreamState {
    if upstream.is_empty() {
        return UpstreamState::None;
    }
    let track = track.trim_start_matches('[').trim_end_matches(']');
    if track == "gone" {
        return UpstreamState::Gone;
    }
    let mut counts = AheadBehind::default();
    for part in track.split(", ") {
        if let Some((word, count)) = part.split_once(' ') {
            let count = count.parse().unwrap_or(0);
            match word {
                "ahead" => counts.ahead = count,
                "behind" => counts.behind = count,
                _ => {}
            }
        }
    }
    UpstreamState::Tracking(counts)
}

// ── log ──────────────────────────────────────────────────────────────────

/// `--format` for [`parse_log`] (with `-z`): full id, short id, parents,
/// author name, author email, author date, subject.
pub(crate) const LOG_FORMAT: &str = "--format=%H%x1f%h%x1f%P%x1f%an%x1f%ae%x1f%ad%x1f%s";

/// `--date` option producing the `YYYY-MM-DD HH:MM` local dates.
pub(crate) const LOG_DATE: &str = "--date=format-local:%Y-%m-%d %H:%M";

/// Parses `git log -z LOG_FORMAT` output.
pub(crate) fn parse_log(output: &str) -> Result<Vec<Commit>, ParseError> {
    nul_records(output)
        .map(|record| {
            // Records after the first start with the newline git puts
            // between entries in some versions.
            let record = record.trim_start_matches('\n');
            let fields: Vec<&str> = record.splitn(7, FIELD_SEPARATOR).collect();
            let [id, short_id, parents, author, author_email, date, subject] = fields[..] else {
                return Err(ParseError::new(format!("bad log record {record:?}")));
            };
            Ok(Commit {
                id: id.to_owned(),
                short_id: short_id.to_owned(),
                parents: parents.split_whitespace().map(str::to_owned).collect(),
                author: author.to_owned(),
                author_email: author_email.to_owned(),
                date: date.to_owned(),
                subject: subject.trim_end_matches('\n').to_owned(),
            })
        })
        .collect()
}

/// The main remote among `git remote` output (one name per line):
/// `origin` if present, otherwise the first.
pub(crate) fn main_remote(output: &str) -> Option<&str> {
    let mut remotes = output
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty());
    let first = remotes.clone().next()?;
    Some(remotes.find(|name| *name == "origin").unwrap_or(first))
}

// ── stash, submodules, worktrees ─────────────────────────────────────────

/// `git stash list` format read by [`parse_stashes`]: commit id, commit
/// time (Unix seconds), and message, separated by spaces.
pub(crate) const STASH_FORMAT: &str = "--format=%H %ct %s";

/// Parses `git stash list -z` with [`STASH_FORMAT`]: one entry per record,
/// newest first. An unreadable time leaves `created` empty.
pub(crate) fn parse_stashes(output: &str) -> Vec<Stash> {
    nul_records(output)
        .map(|record| record.trim_matches('\n'))
        .filter(|record| !record.is_empty())
        .zip(0..)
        .map(|(record, index)| {
            let (id, rest) = record.split_once(' ').unwrap_or((record, ""));
            let (time, message) = rest.split_once(' ').unwrap_or((rest, ""));
            Stash {
                index,
                id: id.to_owned(),
                created: time
                    .parse()
                    .ok()
                    .map(|seconds| UNIX_EPOCH + Duration::from_secs(seconds)),
                message: message.to_owned(),
            }
        })
        .collect()
}

/// The `stash@{n}` reference of the stash whose commit id is `id`, given
/// `git stash list -z` output in [`STASH_FORMAT`]; `None` when it is gone.
pub(crate) fn stash_ref(output: &str, id: &str) -> Option<String> {
    parse_stashes(output)
        .into_iter()
        .find(|stash| !id.is_empty() && stash.id == id)
        .map(|stash| format!("stash@{{{}}}", stash.index))
}

/// Parses `git config -z --get-regexp ^submodule\..*\.path$` output into
/// submodule paths (records are `key\nvalue`).
pub(crate) fn parse_submodule_paths(output: &str) -> Vec<String> {
    nul_records(output)
        .filter_map(|record| record.split_once('\n').map(|(_, path)| path.to_owned()))
        .collect()
}

/// Parses `git ls-files --stage -z` output, keeping gitlinks (mode 160000)
/// as `(path, commit)`.
pub(crate) fn parse_gitlinks(output: &str) -> HashMap<String, String> {
    nul_records(output)
        .filter_map(|record| {
            let (info, path) = record.split_once('\t')?;
            let mut parts = info.split(' ');
            let mode = parts.next()?;
            let object = parts.next()?;
            (mode == "160000").then(|| (path.to_owned(), object.to_owned()))
        })
        .collect()
}

/// Parses `git worktree list --porcelain`, skipping the first (main)
/// worktree and bare entries.
pub(crate) fn parse_worktrees(output: &str) -> Vec<Worktree> {
    let mut worktrees = Vec::new();
    for block in output.split("\n\n").skip(1) {
        let mut path = None;
        let mut branch = None;
        let mut bare = false;
        for line in block.lines() {
            if let Some(value) = line.strip_prefix("worktree ") {
                path = Some(PathBuf::from(value));
            } else if let Some(value) = line.strip_prefix("branch ") {
                branch = Some(
                    value
                        .strip_prefix("refs/heads/")
                        .unwrap_or(value)
                        .to_owned(),
                );
            } else if line == "bare" {
                bare = true;
            }
        }
        if let (Some(path), false) = (path, bare) {
            worktrees.push(Worktree { path, branch });
        }
    }
    worktrees
}

// ── changed files ────────────────────────────────────────────────────────

/// Parses `git diff --name-status -z` (also `diff-tree`) output into
/// changed files with zero line counts, in git's order.
pub(crate) fn parse_name_status(output: &str) -> Result<Vec<FileChange>, ParseError> {
    let mut files = Vec::new();
    let mut records = nul_records(output);
    while let Some(status) = records.next() {
        let letter = status
            .chars()
            .next()
            .ok_or_else(|| ParseError::new("empty status"))?;
        let mut path = || {
            records
                .next()
                .map(str::to_owned)
                .ok_or_else(|| ParseError::new(format!("missing path after {status:?}")))
        };
        let (kind, old_path, path) = match letter {
            'A' => (ChangeKind::Added, None, path()?),
            'D' => (ChangeKind::Deleted, None, path()?),
            'R' => {
                let old = path()?;
                (ChangeKind::Renamed, Some(old), path()?)
            }
            'C' => {
                // A copy: the new file is an addition.
                let _source = path()?;
                (ChangeKind::Added, None, path()?)
            }
            _ => (ChangeKind::Modified, None, path()?),
        };
        files.push(FileChange {
            path,
            old_path,
            kind,
            additions: 0,
            deletions: 0,
        });
    }
    Ok(files)
}

/// Parses `git diff --numstat -z` output into `path → (additions,
/// deletions)`. Binary files count as zero lines. Renames are keyed by the
/// new path.
pub(crate) fn parse_numstat(output: &str) -> HashMap<String, (u32, u32)> {
    let mut stats = HashMap::new();
    let mut records = nul_records(output);
    while let Some(record) = records.next() {
        let mut fields = record.splitn(3, '\t');
        let additions = fields.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let deletions = fields.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let path = match fields.next() {
            Some("") => {
                // Rename: old and new path follow as separate records.
                records.next();
                records.next()
            }
            other => other,
        };
        if let Some(path) = path {
            stats.insert(path.to_owned(), (additions, deletions));
        }
    }
    stats
}

/// Total lines added and deleted across `numstat` entries (binary files
/// count none).
pub(crate) fn numstat_totals(stats: &HashMap<String, (u32, u32)>) -> LineCounts {
    stats
        .values()
        .fold(LineCounts::default(), |total, &(added, deleted)| {
            LineCounts {
                added: total.added.saturating_add(added),
                deleted: total.deleted.saturating_add(deleted),
            }
        })
}

/// Fills line counts from `numstat` into `files`.
pub(crate) fn apply_numstat(files: &mut [FileChange], stats: &HashMap<String, (u32, u32)>) {
    for file in files {
        if let Some(&(additions, deletions)) = stats.get(&file.path) {
            file.additions = additions;
            file.deletions = deletions;
        }
    }
}

// ── diff ─────────────────────────────────────────────────────────────────

/// Parses unified diff output of a single file into lines, starting at the
/// first hunk. Binary diffs give no lines. At most [`MAX_DIFF_LINES`] lines
/// are kept.
pub(crate) fn parse_unified_diff(output: &str) -> Vec<DiffLine> {
    parse_diff_lines(output, MAX_DIFF_LINES)
}

/// [`parse_unified_diff`] keeping at most `limit` lines.
fn parse_diff_lines(output: &str, limit: usize) -> Vec<DiffLine> {
    let mut lines: Vec<DiffLine> = Vec::new();
    let mut old_line = 0u32;
    let mut new_line = 0u32;
    let mut in_hunk = false;
    for (line, crlf) in split_lines(output) {
        if lines.len() == limit {
            break;
        }
        if line.starts_with('\\') {
            // `\ No newline at end of file` belongs to the line before.
            if in_hunk && let Some(last) = lines.last_mut() {
                last.missing_newline = true;
            }
            continue;
        }
        if line.starts_with("@@") {
            in_hunk = true;
            let (old_start, new_start) = hunk_starts(line);
            old_line = old_start;
            new_line = new_start;
            lines.push(diff_line(DiffLineKind::Hunk, None, None, line));
            continue;
        }
        if line.starts_with("diff --git ") {
            in_hunk = false;
        }
        if !in_hunk {
            continue;
        }
        let parsed = if let Some(text) = line.strip_prefix('+') {
            new_line += 1;
            diff_line(DiffLineKind::Added, None, Some(new_line - 1), text)
        } else if let Some(text) = line.strip_prefix('-') {
            old_line += 1;
            diff_line(DiffLineKind::Deleted, Some(old_line - 1), None, text)
        } else if let Some(text) = line.strip_prefix(' ').or((line.is_empty()).then_some("")) {
            old_line += 1;
            new_line += 1;
            diff_line(
                DiffLineKind::Context,
                Some(old_line - 1),
                Some(new_line - 1),
                text,
            )
        } else {
            // Anything else is skipped.
            continue;
        };
        lines.push(DiffLine { crlf, ..parsed });
    }
    lines
}

/// The raw parts of a single file's unified diff: everything before the
/// first hunk (the `diff --git`, mode, index, and `---`/`+++` lines) and
/// each hunk exactly as git printed it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct RawDiff {
    /// File header, with line endings.
    pub header: String,
    /// The hunks, in order.
    pub hunks: Vec<HunkId>,
}

impl RawDiff {
    /// A patch with the file header and only `hunk`, for `git apply`.
    pub fn patch(&self, hunk: &HunkId) -> String {
        format!("{}{}\n{}", self.header, hunk.header, hunk.body)
    }
}

/// Splits unified diff output of a single file into its file header and
/// raw hunks. Binary diffs have no hunks.
pub(crate) fn split_hunks(output: &str) -> RawDiff {
    let mut diff = RawDiff::default();
    for line in output.split_inclusive('\n') {
        if line.starts_with("@@") {
            diff.hunks.push(HunkId {
                header: line.trim_end_matches(['\n', '\r']).to_owned(),
                body: String::new(),
            });
        } else if let Some(hunk) = diff.hunks.last_mut() {
            hunk.body.push_str(line);
        } else {
            diff.header.push_str(line);
        }
    }
    diff
}

/// The hunks of `diff` that [`parse_unified_diff`] shows completely: a hunk
/// cut off by [`MAX_DIFF_LINES`], and any after it, cannot be applied from
/// what is shown.
pub(crate) fn complete_hunks(diff: &RawDiff) -> Vec<HunkId> {
    let mut shown = 0usize;
    let mut complete = Vec::new();
    for hunk in &diff.hunks {
        // The header plus every line except `\ No newline at end of file`.
        shown += 1 + hunk
            .body
            .split_inclusive('\n')
            .filter(|line| !line.starts_with('\\'))
            .count();
        if shown > MAX_DIFF_LINES {
            break;
        }
        complete.push(hunk.clone());
    }
    complete
}

/// The whole file with its changes: `full` is the file's diff with full
/// context (see [`FULL_FILE_CONTEXT`]) and `changes` its usual diff. The
/// lines are those of `full`, with its single hunk header replaced by the
/// headers of `changes`, each placed before the lines its hunk covers; the
/// hunks are those of `changes` shown completely, so they apply one by one
/// as usual. If the two diffs do not line up, the usual diff is returned.
pub(crate) fn full_file_diff(changes: &str, full: &str) -> WorkingDiff {
    let raw = split_hunks(changes);
    let mut starts = raw
        .hunks
        .iter()
        .map(|hunk| hunk_position(&hunk.header))
        .peekable();
    let mut headers: Vec<&HunkId> = raw.hunks.iter().collect();
    headers.reverse();
    let mut lines = Vec::new();
    let mut header_at = Vec::with_capacity(raw.hunks.len());
    let (mut old, mut new) = (0u32, 0u32);
    let body = parse_diff_lines(full, usize::MAX)
        .into_iter()
        .filter(|line| line.kind != DiffLineKind::Hunk);
    for line in body {
        while starts.next_if_eq(&(old, new)).is_some() {
            if let Some(hunk) = headers.pop() {
                header_at.push(lines.len());
                lines.push(diff_line(DiffLineKind::Hunk, None, None, &hunk.header));
            }
        }
        match line.kind {
            DiffLineKind::Deleted => old += 1,
            DiffLineKind::Added => new += 1,
            _ => {
                old += 1;
                new += 1;
            }
        }
        lines.push(line);
    }
    if header_at.len() != raw.hunks.len() {
        return WorkingDiff {
            lines: parse_unified_diff(changes),
            hunks: complete_hunks(&raw),
        };
    }
    lines.truncate(MAX_DIFF_LINES);
    // A hunk is complete when its header and every line of its body fit.
    let hunks = raw
        .hunks
        .iter()
        .zip(header_at)
        .take_while(|(hunk, at)| {
            let body = hunk
                .body
                .split_inclusive('\n')
                .filter(|line| !line.starts_with('\\'))
                .count();
            at + body < MAX_DIFF_LINES
        })
        .map(|(hunk, _)| hunk.clone())
        .collect();
    WorkingDiff { lines, hunks }
}

/// Old and new lines that come before the first line of a hunk, from its
/// header `@@ -a,b +c,d @@` (a range with no lines, `b` or `d` 0, names the
/// line before it; an omitted count is 1).
fn hunk_position(header: &str) -> (u32, u32) {
    let mut old = 0;
    let mut new = 0;
    for part in header.split_whitespace().skip(1).take(2) {
        let lines_before = |range: &str| {
            let mut numbers = range.split(',').map(|number| number.parse::<u32>().ok());
            let start = numbers.next().flatten().unwrap_or(0);
            let count = numbers.next().flatten().unwrap_or(1);
            if count == 0 {
                start
            } else {
                start.saturating_sub(1)
            }
        };
        if let Some(range) = part.strip_prefix('-') {
            old = lines_before(range);
        } else if let Some(range) = part.strip_prefix('+') {
            new = lines_before(range);
        }
    }
    (old, new)
}

/// The lines of `output` like [`str::lines`], with whether each ended in
/// `\r\n` (the `\r` removed).
fn split_lines(output: &str) -> impl Iterator<Item = (&str, bool)> {
    let output = output.strip_suffix('\n').unwrap_or(output);
    output
        .split('\n')
        .filter(move |_| !output.is_empty())
        .map(|line| match line.strip_suffix('\r') {
            Some(line) => (line, true),
            None => (line, false),
        })
}

/// Diff lines showing `content` as an entirely new file (for untracked
/// files, which git has no diff for). Binary content gives no lines.
pub(crate) fn added_file_diff(content: &[u8]) -> Vec<DiffLine> {
    if is_binary(content) {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(content);
    let count = text.lines().count();
    let mut lines = Vec::with_capacity(count.min(MAX_DIFF_LINES) + 1);
    lines.push(diff_line(
        DiffLineKind::Hunk,
        None,
        None,
        &format!("@@ -0,0 +1,{count} @@"),
    ));
    lines.extend(
        text.lines()
            .zip(1..)
            .take(MAX_DIFF_LINES - 1)
            .map(|(line, number)| diff_line(DiffLineKind::Added, None, Some(number), line)),
    );
    lines
}

/// Number of lines in `content` (0 for binary content).
pub(crate) fn line_count(content: &[u8]) -> u32 {
    if is_binary(content) {
        0
    } else {
        u32::try_from(String::from_utf8_lossy(content).lines().count()).unwrap_or(u32::MAX)
    }
}

/// git's heuristic: a NUL byte in the first 8000 bytes means binary.
fn is_binary(content: &[u8]) -> bool {
    content.iter().take(8000).any(|&byte| byte == 0)
}

fn diff_line(
    kind: DiffLineKind,
    old_line: Option<u32>,
    new_line: Option<u32>,
    text: &str,
) -> DiffLine {
    DiffLine::new(kind, old_line, new_line, text)
}

/// Start line numbers from a hunk header `@@ -a,b +c,d @@`.
fn hunk_starts(header: &str) -> (u32, u32) {
    let mut old_start = 0;
    let mut new_start = 0;
    for part in header.split_whitespace() {
        let start = |range: &str| {
            range
                .split(',')
                .next()
                .and_then(|number| number.parse().ok())
                .unwrap_or(0)
        };
        if let Some(range) = part.strip_prefix('-') {
            old_start = start(range);
        } else if let Some(range) = part.strip_prefix('+') {
            new_start = start(range);
        }
    }
    (old_start, new_start)
}

/// A value printed by `git config --get`: the text without its trailing
/// line break; `None` when empty.
pub(crate) fn parse_config_value(output: &str) -> Option<String> {
    let value = output.trim_end_matches(['\n', '\r']);
    (!value.is_empty()).then(|| value.to_owned())
}

/// Commit messages printed by `git log -z --format=%B`: each without its
/// trailing whitespace, blank ones dropped.
pub(crate) fn parse_messages(output: &str) -> Vec<String> {
    nul_records(output)
        .map(str::trim_end)
        .filter(|message| !message.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_keep_their_bodies_and_lose_trailing_whitespace() {
        let output = "Newest\n\0Second\n\nWith a body\n  more\n\0\n\0Last\n";
        assert_eq!(
            parse_messages(output),
            vec![
                "Newest".to_owned(),
                "Second\n\nWith a body\n  more".to_owned(),
                "Last".to_owned(),
            ]
        );
        assert!(parse_messages("").is_empty());
    }

    #[test]
    fn config_values_lose_their_line_break() {
        assert_eq!(
            parse_config_value("Ada Lovelace\n").as_deref(),
            Some("Ada Lovelace")
        );
        assert_eq!(parse_config_value("Ada\r\n").as_deref(), Some("Ada"));
    }

    #[test]
    fn empty_config_values_are_missing() {
        assert_eq!(parse_config_value(""), None);
        assert_eq!(parse_config_value("\n"), None);
    }

    // ── status ──

    #[test]
    fn status_reads_branch_upstream_and_counts() {
        let output = "# branch.oid 1234\0# branch.head main\0# branch.upstream origin/main\0\
                      # branch.ab +2 -1\0\
                      1 M. N... 100644 100644 100644 a b src/a.rs\0\
                      1 .M N... 100644 100644 100644 a b src/b.rs\0\
                      2 R. N... 100644 100644 100644 a b R100 new.rs\0old.rs\0\
                      u UU N... 1 2 3 4 a b c conflict.rs\0\
                      ? untracked.txt\0! ignored.txt\0";
        let status = parse_status(output).unwrap();
        assert_eq!(status.head, Head::Branch("main".into()));
        assert_eq!(status.head_commit.as_deref(), Some("1234"));
        assert_eq!(
            status.upstream,
            Some(AheadBehind {
                ahead: 2,
                behind: 1
            })
        );
        assert_eq!(
            status.working_tree,
            WorkingTreeStatus {
                changed: 5,
                staged: 2,
                untracked: 1,
                conflicted: 1,
                ..WorkingTreeStatus::default()
            }
        );
        let entries = &status.changes.entries;
        assert_eq!(
            entries[0],
            WorkingTreeEntry::tracked("src/a.rs", EntryState::Modified, EntryState::Unchanged)
        );
        assert_eq!(
            entries[1],
            WorkingTreeEntry::tracked("src/b.rs", EntryState::Unchanged, EntryState::Modified)
        );
        assert_eq!(entries[2].path, "new.rs");
        assert_eq!(entries[2].old_path.as_deref(), Some("old.rs"));
        assert_eq!(entries[2].staged, EntryState::Renamed);
        assert_eq!(entries[3], WorkingTreeEntry::conflict("conflict.rs"));
        assert_eq!(entries[4], WorkingTreeEntry::untracked("untracked.txt"));
        assert_eq!(entries.len(), 5, "ignored files are not listed");
    }

    #[test]
    fn status_paths_may_contain_spaces() {
        let output = "# branch.oid 1\0# branch.head main\0\
                      1 AD N... 000000 100644 000000 a b dir/my file.txt\0\
                      1 .T N... 100644 100644 120000 a b link\0\
                      2 C. N... 100644 100644 100644 a b C75 copy name\0orig name\0";
        let entries = parse_status(output).unwrap().changes.entries;
        assert_eq!(entries[0].path, "dir/my file.txt");
        assert_eq!(entries[0].staged, EntryState::Added);
        assert_eq!(entries[0].unstaged, EntryState::Deleted);
        assert_eq!(entries[1].unstaged, EntryState::TypeChanged);
        assert_eq!(entries[2].path, "copy name");
        assert_eq!(entries[2].staged, EntryState::Added);
        assert_eq!(entries[2].old_path.as_deref(), Some("orig name"));
    }

    #[test]
    fn status_rejects_entries_without_paths() {
        let head = "# branch.oid 1\0# branch.head main\0";
        assert!(parse_status(&format!("{head}1 M. N... 100644\0")).is_err());
        assert!(parse_status(&format!("{head}u UU N... 1 2\0")).is_err());
    }

    #[test]
    fn status_detects_detached_head() {
        let status = parse_status("# branch.oid abcd\0# branch.head (detached)\0").unwrap();
        assert_eq!(status.head, Head::Detached("abcd".into()));
        assert_eq!(status.upstream, None);
        assert!(status.working_tree.is_clean());
    }

    #[test]
    fn status_detects_unborn_branch() {
        let status = parse_status("# branch.oid (initial)\0# branch.head trunk\0").unwrap();
        assert_eq!(status.head, Head::Unborn("trunk".into()));
        assert_eq!(status.head_commit, None);
    }

    #[test]
    fn status_without_ahead_behind_has_no_upstream_counts() {
        let output = "# branch.oid 1\0# branch.head main\0# branch.upstream origin/main\0";
        assert_eq!(parse_status(output).unwrap().upstream, None);
    }

    #[test]
    fn status_rejects_incomplete_output() {
        assert!(parse_status("").is_err());
        assert!(parse_status("# branch.head main\0").is_err());
        assert!(parse_status("# branch.oid (initial)\0# branch.head (detached)\0").is_err());
        assert!(parse_status("# branch.oid 1\0# branch.head m\0# branch.ab x y\0").is_err());
    }

    // ── refs ──

    fn ref_line(fields: [&str; 6]) -> String {
        fields.join("\u{1f}")
    }

    #[test]
    fn refs_split_into_local_remote_and_tags() {
        let output = [
            ref_line([
                "refs/heads/main",
                "c1",
                "",
                "refs/remotes/origin/main",
                "[ahead 1, behind 2]",
                "2026-01-01",
            ]),
            ref_line([
                "refs/heads/old",
                "c2",
                "",
                "refs/remotes/origin/old",
                "[gone]",
                "",
            ]),
            ref_line([
                "refs/heads/synced",
                "c3",
                "",
                "refs/remotes/origin/synced",
                "",
                "",
            ]),
            ref_line(["refs/heads/local", "c4", "", "", "", ""]),
            ref_line(["refs/remotes/origin/HEAD", "c1", "", "", "", ""]),
            ref_line(["refs/remotes/origin/main", "c1", "", "", "", ""]),
            ref_line(["refs/tags/v1", "c5", "", "", "", "2025-01-01"]),
            ref_line(["refs/tags/v2", "t6", "c6", "", "", "2026-02-02"]),
            ref_line(["refs/notes/x", "c7", "", "", "", ""]),
        ]
        .join("\n");
        let refs = parse_refs(&output).unwrap();
        let upstreams: Vec<_> = refs.local.iter().map(|b| b.upstream).collect();
        assert_eq!(
            upstreams,
            [
                UpstreamState::Tracking(AheadBehind {
                    ahead: 1,
                    behind: 2
                }),
                UpstreamState::Gone,
                UpstreamState::Tracking(AheadBehind::default()),
                UpstreamState::None,
            ]
        );
        assert_eq!(refs.local[0].tip, "c1");
        assert_eq!(
            refs.remote,
            [RemoteBranch {
                name: "origin/main".into(),
                tip: "c1".into()
            }]
        );
        let tags: Vec<_> = refs
            .tags
            .iter()
            .map(|tag| (tag.name.as_str(), tag.target.as_str()))
            .collect();
        assert_eq!(tags, [("v2", "c6"), ("v1", "c5")]);
    }

    #[test]
    fn refs_reject_malformed_lines() {
        assert!(parse_refs("refs/heads/main").is_err());
        assert_eq!(parse_refs("").unwrap(), Refs::default());
    }

    // ── log ──

    #[test]
    fn log_reads_commits_and_parents() {
        let output = "aaaa\u{1f}aa\u{1f}bbbb cccc\u{1f}Ann Lee\u{1f}ann@example.com\u{1f}2026-11-21 10:00\u{1f}Merge x\0\
                      \nbbbb\u{1f}bb\u{1f}\u{1f}Bo\u{1f}\u{1f}2026-11-20 09:00\u{1f}Root \u{1f} odd\n\0";
        let commits = parse_log(output).unwrap();
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].parents, ["bbbb", "cccc"]);
        assert_eq!(commits[0].author, "Ann Lee");
        assert_eq!(commits[0].author_email, "ann@example.com");
        assert_eq!(commits[1].author_email, "");
        assert_eq!(commits[0].date, "2026-11-21 10:00");
        assert!(commits[1].parents.is_empty());
        assert_eq!(commits[1].subject, "Root \u{1f} odd");
    }

    #[test]
    fn log_rejects_short_records_and_accepts_empty_output() {
        assert!(parse_log("aaaa\u{1f}aa\0").is_err());
        assert_eq!(parse_log("").unwrap(), []);
    }

    #[test]
    fn origin_is_the_main_remote() {
        assert_eq!(main_remote("upstream\norigin\n"), Some("origin"));
        assert_eq!(main_remote("upstream\nfork\n"), Some("upstream"));
        assert_eq!(main_remote("\n"), None);
        assert_eq!(main_remote(""), None);
    }

    // ── stash, submodules, worktrees ──

    #[test]
    fn stashes_are_numbered_newest_first() {
        let stashes = parse_stashes("aaa 60 WIP on main: a\0\nbbb x On dev: b\0ccc\0");
        assert_eq!(
            stashes,
            [
                Stash {
                    index: 0,
                    id: "aaa".into(),
                    created: Some(UNIX_EPOCH + Duration::from_secs(60)),
                    message: "WIP on main: a".into()
                },
                Stash {
                    index: 1,
                    id: "bbb".into(),
                    created: None,
                    message: "On dev: b".into()
                },
                Stash {
                    index: 2,
                    id: "ccc".into(),
                    created: None,
                    message: String::new()
                }
            ]
        );
    }

    #[test]
    fn stash_refs_are_found_by_commit_id() {
        let output = "aaa 1 On main: a\0bbb 2 On dev: b\0";
        assert_eq!(stash_ref(output, "bbb").as_deref(), Some("stash@{1}"));
        assert_eq!(stash_ref(output, "aaa").as_deref(), Some("stash@{0}"));
        assert_eq!(stash_ref(output, "zzz"), None);
        assert_eq!(stash_ref(output, ""), None);
    }

    #[test]
    fn submodule_paths_and_gitlinks() {
        assert_eq!(
            parse_submodule_paths("submodule.lib.path\nvendor/lib\0submodule.x.path\ndocs\0"),
            ["vendor/lib", "docs"]
        );
        let links = parse_gitlinks("100644 aaa 0\tsrc/main.rs\x00160000 bbb 0\tvendor/lib\0");
        assert_eq!(links.len(), 1);
        assert_eq!(links["vendor/lib"], "bbb");
    }

    #[test]
    fn worktrees_skip_main_and_bare_entries() {
        let output = "worktree /repo\nHEAD 1\nbranch refs/heads/main\n\n\
                      worktree /repo-hotfix\nHEAD 2\nbranch refs/heads/hotfix\n\n\
                      worktree /repo-detached\nHEAD 3\ndetached\n\n\
                      worktree /bare\nbare\n";
        assert_eq!(
            parse_worktrees(output),
            [
                Worktree {
                    path: "/repo-hotfix".into(),
                    branch: Some("hotfix".into())
                },
                Worktree {
                    path: "/repo-detached".into(),
                    branch: None
                }
            ]
        );
    }

    // ── changed files ──

    #[test]
    fn numstat_totals_sum_every_file_including_renames_and_binaries() {
        let stats = parse_numstat(
            "3\t1\tsrc/a.rs\0-\t-\timage.png\0\
             0\t4\tgone.txt\x002\t2\t\0old.rs\0renamed.rs\0",
        );
        assert_eq!(
            numstat_totals(&stats),
            LineCounts {
                added: 5,
                deleted: 7,
            }
        );
    }

    #[test]
    fn numstat_totals_of_nothing_are_zero() {
        assert_eq!(numstat_totals(&parse_numstat("")), LineCounts::default());
    }

    #[test]
    fn numstat_totals_saturate() {
        let stats = HashMap::from([("a".to_owned(), (u32::MAX, 1)), ("b".to_owned(), (1, 1))]);
        assert_eq!(
            numstat_totals(&stats),
            LineCounts {
                added: u32::MAX,
                deleted: 2,
            }
        );
    }

    #[test]
    fn name_status_and_numstat_combine() {
        let mut files = parse_name_status(
            "M\0src/a.rs\0A\0new.txt\0D\0gone.txt\0R087\0old.rs\0renamed.rs\0C100\0x\0copy\0T\0link\0",
        )
        .unwrap();
        let stats = parse_numstat(
            "3\t1\tsrc/a.rs\0-\t-\tnew.txt\0\
             0\t4\tgone.txt\x002\t2\t\0old.rs\0renamed.rs\0",
        );
        apply_numstat(&mut files, &stats);
        let summary: Vec<_> = files
            .iter()
            .map(|f| (f.path.as_str(), f.kind, f.additions, f.deletions))
            .collect();
        assert_eq!(
            summary,
            [
                ("src/a.rs", ChangeKind::Modified, 3, 1),
                ("new.txt", ChangeKind::Added, 0, 0),
                ("gone.txt", ChangeKind::Deleted, 0, 4),
                ("renamed.rs", ChangeKind::Renamed, 2, 2),
                ("copy", ChangeKind::Added, 0, 0),
                ("link", ChangeKind::Modified, 0, 0),
            ]
        );
        assert_eq!(files[3].old_path.as_deref(), Some("old.rs"));
    }

    #[test]
    fn name_status_rejects_missing_paths() {
        assert!(parse_name_status("M\0").is_err());
        assert!(parse_name_status("R100\0old\0").is_err());
        assert_eq!(parse_name_status("").unwrap(), []);
    }

    // ── diff ──

    #[test]
    fn unified_diff_records_line_endings() {
        let lines = parse_unified_diff(
            "@@ -1,2 +1,2 @@\n-old\r\n+new\r\n ctx\n\\ No newline at end of file\n",
        );
        assert_eq!(lines.len(), 4);
        assert!(lines[1].crlf && !lines[1].missing_newline);
        assert_eq!(lines[1].text, "old");
        assert!(lines[2].crlf);
        assert_eq!(lines[2].text, "new");
        assert!(!lines[3].crlf && lines[3].missing_newline);
        // A marker outside a hunk is ignored.
        assert!(parse_unified_diff("\\ No newline at end of file\n").is_empty());
    }

    #[test]
    fn unified_diff_numbers_lines() {
        let output = "diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n\
                      @@ -10,3 +10,3 @@ fn x()\n ctx\n-old\n+new\n\n\\ No newline at end of file\n";
        let lines = parse_unified_diff(output);
        let summary: Vec<_> = lines
            .iter()
            .map(|l| (l.kind, l.old_line, l.new_line, l.text.as_str()))
            .collect();
        assert_eq!(
            summary,
            [
                (DiffLineKind::Hunk, None, None, "@@ -10,3 +10,3 @@ fn x()"),
                (DiffLineKind::Context, Some(10), Some(10), "ctx"),
                (DiffLineKind::Deleted, Some(11), None, "old"),
                (DiffLineKind::Added, None, Some(11), "new"),
                (DiffLineKind::Context, Some(12), Some(12), ""),
            ]
        );
    }

    #[test]
    fn binary_or_empty_diff_has_no_lines() {
        assert!(
            parse_unified_diff("diff --git a/x b/x\nBinary files a/x and b/x differ\n").is_empty()
        );
        assert!(parse_unified_diff("").is_empty());
    }

    #[test]
    fn long_diffs_are_cut_off() {
        let output = format!("@@ -1 +1 @@\n{}", "+x\n".repeat(MAX_DIFF_LINES * 2));
        assert_eq!(parse_unified_diff(&output).len(), MAX_DIFF_LINES);
    }

    /// Summary of diff lines: kind, line numbers, and text.
    fn summary(lines: &[DiffLine]) -> Vec<(DiffLineKind, Option<u32>, Option<u32>, &str)> {
        lines
            .iter()
            .map(|l| (l.kind, l.old_line, l.new_line, l.text.as_str()))
            .collect()
    }

    #[test]
    fn full_file_diff_places_each_hunk_header_before_its_change() {
        // 8 lines; line 2 changed, line 7 deleted (1 line of context).
        let changes = "--- a/f\n+++ b/f\n@@ -1,3 +1,3 @@\n 1\n-2\n+two\n 3\n\
                       @@ -6,3 +6,2 @@ fn x\n 6\n-7\n 8\n";
        let full = "--- a/f\n+++ b/f\n@@ -1,8 +1,7 @@\n 1\n-2\n+two\n 3\n 4\n 5\n 6\n-7\n 8\n";
        let diff = full_file_diff(changes, full);
        use DiffLineKind::{Added, Context, Deleted, Hunk};
        assert_eq!(
            summary(&diff.lines),
            [
                (Hunk, None, None, "@@ -1,3 +1,3 @@"),
                (Context, Some(1), Some(1), "1"),
                (Deleted, Some(2), None, "2"),
                (Added, None, Some(2), "two"),
                (Context, Some(3), Some(3), "3"),
                (Context, Some(4), Some(4), "4"),
                (Context, Some(5), Some(5), "5"),
                (Hunk, None, None, "@@ -6,3 +6,2 @@ fn x"),
                (Context, Some(6), Some(6), "6"),
                (Deleted, Some(7), None, "7"),
                (Context, Some(8), Some(7), "8"),
            ]
        );
        assert_eq!(diff.hunks, split_hunks(changes).hunks);
    }

    #[test]
    fn full_file_diff_places_pure_insertions_and_deletions() {
        // Line inserted after line 2 of 3 with no context, then the last
        // line deleted: `-2,0` and `+3,0` name the line before.
        let changes = "@@ -2,0 +3 @@\n+new\n@@ -3 +3,0 @@\n-c\n\\ No newline at end of file\n";
        let full = "@@ -1,3 +1,3 @@\n a\n b\n+new\n-c\n\\ No newline at end of file\n";
        let diff = full_file_diff(changes, full);
        let kinds: Vec<_> = diff.lines.iter().map(|line| line.kind).collect();
        use DiffLineKind::{Added, Context, Deleted, Hunk};
        assert_eq!(kinds, [Context, Context, Hunk, Added, Hunk, Deleted]);
        assert!(diff.lines[5].missing_newline);
        assert_eq!(diff.hunks.len(), 2);
    }

    #[test]
    fn full_file_diff_falls_back_when_the_diffs_do_not_line_up() {
        let changes = "@@ -40 +40 @@\n-x\n+y\n";
        let full = "@@ -1,2 +1,2 @@\n-x\n+y\n z\n";
        let diff = full_file_diff(changes, full);
        assert_eq!(diff.lines, parse_unified_diff(changes));
        assert_eq!(diff.hunks.len(), 1);
    }

    #[test]
    fn full_file_diff_is_cut_off_with_only_complete_hunks() {
        let context = " same\n".repeat(MAX_DIFF_LINES);
        let last = MAX_DIFF_LINES + 2;
        let changes = format!("@@ -1 +1 @@\n-a\n+b\n@@ -{last} +{last} @@\n-y\n+z\n");
        let full = format!("@@ -1,9 +1,9 @@\n-a\n+b\n{context}-y\n+z\n");
        let diff = full_file_diff(&changes, &full);
        assert_eq!(diff.lines.len(), MAX_DIFF_LINES);
        assert_eq!(diff.hunks, split_hunks(&changes).hunks[..1]);
        assert!(full_file_diff("", "").lines.is_empty());
    }

    #[test]
    fn hunk_positions_name_the_lines_before_the_hunk() {
        assert_eq!(hunk_position("@@ -10,3 +12,4 @@ fn x"), (9, 11));
        assert_eq!(hunk_position("@@ -0,0 +1 @@"), (0, 0));
        assert_eq!(hunk_position("@@ -5,0 +6,2 @@"), (5, 5));
        assert_eq!(hunk_position("@@ junk"), (0, 0));
    }

    #[test]
    fn hunk_header_without_counts() {
        assert_eq!(hunk_starts("@@ -0,0 +1 @@"), (0, 1));
        assert_eq!(hunk_starts("@@ junk @@"), (0, 0));
    }

    #[test]
    fn hunks_are_split_with_their_exact_text() {
        let output = "diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n\
                      @@ -1,2 +1,2 @@ fn a()\n-old\r\n+new\r\n ctx\n\
                      @@ -9 +9 @@\n-x\n+y\n\\ No newline at end of file\n";
        let diff = split_hunks(output);
        assert_eq!(
            diff.header,
            "diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n"
        );
        assert_eq!(diff.hunks.len(), 2);
        assert_eq!(diff.hunks[0].header, "@@ -1,2 +1,2 @@ fn a()");
        assert_eq!(diff.hunks[0].body, "-old\r\n+new\r\n ctx\n");
        assert_eq!(diff.hunks[1].body, "-x\n+y\n\\ No newline at end of file\n");
        assert_eq!(
            diff.patch(&diff.hunks[1]),
            "diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n\
             @@ -9 +9 @@\n-x\n+y\n\\ No newline at end of file\n"
        );
        assert_eq!(complete_hunks(&diff), diff.hunks);
    }

    #[test]
    fn binary_diffs_have_no_hunks() {
        let diff = split_hunks("diff --git a/b b/b\nBinary files a/b and b/b differ\n");
        assert!(diff.hunks.is_empty());
        assert!(complete_hunks(&diff).is_empty());
    }

    #[test]
    fn hunks_cut_off_by_the_line_limit_are_not_complete() {
        let small = "@@ -1 +1 @@\n-a\n+b\n";
        let big_body = "+x\n".repeat(MAX_DIFF_LINES);
        let output = format!("--- a/f\n+++ b/f\n{small}@@ -5,0 +5,9 @@\n{big_body}{small}");
        let diff = split_hunks(&output);
        assert_eq!(diff.hunks.len(), 3);
        assert_eq!(complete_hunks(&diff), diff.hunks[..1]);
    }

    #[test]
    fn untracked_file_shows_as_all_added() {
        let lines = added_file_diff(b"one\ntwo\n");
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "@@ -0,0 +1,2 @@");
        assert_eq!(lines[2].new_line, Some(2));
        assert_eq!(lines[2].kind, DiffLineKind::Added);
        assert_eq!(line_count(b"one\ntwo\n"), 2);
    }

    #[test]
    fn binary_untracked_file_has_no_lines() {
        assert!(added_file_diff(b"a\0b").is_empty());
        assert_eq!(line_count(b"a\0b"), 0);
    }
}
