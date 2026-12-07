//! [`FileHistorySource`] for [`GitCli`]: a file's commits (`git log
//! --follow`), its content in a commit (`git cat-file`), and its blame
//! (`git blame --line-porcelain`).
//!
//! Paths are passed after `--` with `GIT_LITERAL_PATHSPECS=1`, so names
//! with `*`, `?`, or `:` are read as names, not patterns. Revisions are
//! checked by the application to be safe arguments; they are checked here
//! again before use.

use std::ffi::OsString;
use std::path::Path;

use cherry_git_application::{CancellationToken, FileHistorySource, GitError};
use cherry_git_domain::{
    BlameLine, ChangeKind, FileHistoryEntry, Identity, LocalTime, is_safe_revision,
};

use super::GitCli;
use super::insights_parse::parse_offset;
use super::parse::ParseError;
use super::runner::RunOptions;

/// Start of each commit record in [`LOG_FORMAT`] output.
const RECORD: u8 = 0x1e;
/// Separator of the header fields in [`LOG_FORMAT`] output.
const FIELD: u8 = 0x1f;

/// `git log --format` of [`parse_file_log`]: id, short id, author name and
/// email (after `.mailmap`), author time, author date with offset, and
/// subject; then `--raw --numstat -z` entries.
const LOG_FORMAT: &str = "--format=%x1e%H%x1f%h%x1f%aN%x1f%aE%x1f%at%x1f%ai%x1f%s%x1f";

/// Commit id git uses in a blame for lines not committed yet.
const UNCOMMITTED: &str = "0000000000000000000000000000000000000000";

impl GitCli {
    fn literal_bytes(
        &self,
        root: &Path,
        args: &[&str],
        cancel: Option<&CancellationToken>,
    ) -> Result<Vec<u8>, GitError> {
        let env = [("GIT_LITERAL_PATHSPECS", OsString::from("1"))];
        self.runner
            .run_with(
                root,
                args,
                RunOptions {
                    env: &env,
                    cancel,
                    input: None,
                },
            )
            .map(|output| output.stdout)
    }
}

fn bad_revision(revision: &str) -> GitError {
    GitError::UnexpectedOutput {
        command: "rev-parse".to_owned(),
        detail: format!("unusable revision {revision:?}"),
    }
}

impl FileHistorySource for GitCli {
    fn file_history(
        &self,
        root: &Path,
        path: &str,
        folder: bool,
        skip: usize,
        limit: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<FileHistoryEntry>, GitError> {
        if limit == 0 || self.head_id(root).is_none() {
            return Ok(Vec::new());
        }
        let skip = format!("--skip={skip}");
        let max_count = format!("--max-count={limit}");
        let mut args = vec![
            "log",
            "HEAD",
            "--use-mailmap",
            "-M",
            "--raw",
            "--numstat",
            "-z",
            "--no-color",
            "--no-abbrev",
            LOG_FORMAT,
            &skip,
            &max_count,
        ];
        if !folder {
            args.push("--follow");
        }
        args.extend(["--", path]);
        let output = self.literal_bytes(root, &args, Some(cancel))?;
        parse_file_log(&output, path, folder).map_err(|error| GitError::UnexpectedOutput {
            command: "log".to_owned(),
            detail: error.0,
        })
    }

    fn file_at(
        &self,
        root: &Path,
        revision: &str,
        path: &str,
    ) -> Result<Option<Vec<u8>>, GitError> {
        if !is_safe_revision(revision) {
            return Err(bad_revision(revision));
        }
        // An unknown revision is an error; a revision without the file is
        // not (the file is missing there).
        let commit = format!("{revision}^{{commit}}");
        let found = self
            .runner
            .run_raw(root, ["rev-parse", "--verify", "--quiet", commit.as_str()])?;
        if !found.success() {
            return Err(GitError::CommandFailed {
                command: "rev-parse".to_owned(),
                message: format!("unknown revision {revision}"),
            });
        }
        let commit = found.text();
        // `./` makes the path relative to `root`, not to the top of the
        // repository.
        let object = format!("{}:./{path}", commit.trim());
        let blob = self
            .runner
            .run_raw(root, ["rev-parse", "--verify", "--quiet", object.as_str()])?;
        if !blob.success() {
            return Ok(None);
        }
        let id = blob.text();
        let content = self.runner.run(root, ["cat-file", "blob", id.trim()])?;
        Ok(Some(content.stdout))
    }

    fn blame(
        &self,
        root: &Path,
        revision: Option<&str>,
        path: &str,
        cancel: &CancellationToken,
    ) -> Result<Vec<BlameLine>, GitError> {
        let mut args = vec!["blame", "--line-porcelain"];
        if let Some(revision) = revision {
            if !is_safe_revision(revision) {
                return Err(bad_revision(revision));
            }
            args.push(revision);
        }
        args.extend(["--", path]);
        let output = self.literal_bytes(root, &args, Some(cancel))?;
        Ok(parse_line_porcelain(&output))
    }
}

/// Parses `git log` output in [`LOG_FORMAT`] with `--raw --numstat -z` for
/// `path` (a folder when `folder`).
fn parse_file_log(
    output: &[u8],
    path: &str,
    folder: bool,
) -> Result<Vec<FileHistoryEntry>, ParseError> {
    output
        .split(|&byte| byte == RECORD)
        .filter(|record| {
            !record
                .iter()
                .all(|byte| byte.is_ascii_whitespace() || *byte == 0)
        })
        .map(|record| parse_record(record, path, folder))
        .collect()
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn parse_record(record: &[u8], path: &str, folder: bool) -> Result<FileHistoryEntry, ParseError> {
    let mut fields = record.splitn(8, |&byte| byte == FIELD);
    let mut next = |name: &str| {
        fields
            .next()
            .map(lossy)
            .ok_or_else(|| ParseError(format!("commit without {name}")))
    };
    let id = next("id")?;
    let short_id = next("short id")?;
    let author_name = next("author name")?;
    let author_email = next("author email")?;
    let time = next("time")?;
    let date = next("date")?;
    let subject = next("subject")?;
    let changes = fields.next().unwrap_or_default();
    let unix: i64 = time
        .trim()
        .parse()
        .map_err(|_| ParseError(format!("bad commit time {time:?}")))?;
    let mut entry = FileHistoryEntry {
        id,
        short_id,
        subject,
        author: Identity::new(author_name, author_email),
        authored: LocalTime::new(unix, parse_offset(&date)),
        path: path.to_owned(),
        old_path: None,
        change: ChangeKind::Modified,
        additions: 0,
        deletions: 0,
    };
    apply_changes(&mut entry, changes, folder);
    Ok(entry)
}

/// Fills in the path, change, and line counts from a commit's `--raw` and
/// `--numstat` entries (NUL-separated).
fn apply_changes(entry: &mut FileHistoryEntry, changes: &[u8], folder: bool) {
    let mut tokens = changes
        .split(|&byte| byte == 0)
        .map(|token| {
            let start = token
                .iter()
                .position(|byte| *byte != b'\n')
                .unwrap_or(token.len());
            &token[start..]
        })
        .filter(|token| !token.is_empty());
    let mut raw_seen = false;
    while let Some(token) = tokens.next() {
        if let Some(raw) = token.strip_prefix(b":") {
            // `:<mode> <mode> <id> <id> <status>`, then one path, or two
            // for renames and copies.
            let status = raw.rsplit(|&byte| byte == b' ').next().unwrap_or_default();
            let kind = status.first().copied().unwrap_or(b'M');
            let first = tokens.next().map(lossy);
            let (old, new) = if matches!(kind, b'R' | b'C') {
                (first, tokens.next().map(lossy))
            } else {
                (None, first)
            };
            if !folder && !raw_seen {
                raw_seen = true;
                entry.change = match kind {
                    b'A' => ChangeKind::Added,
                    b'D' => ChangeKind::Deleted,
                    b'R' => ChangeKind::Renamed,
                    _ => ChangeKind::Modified,
                };
                if let Some(new) = new {
                    entry.path = new;
                }
                if kind == b'R' {
                    entry.old_path = old;
                }
            }
            continue;
        }
        // `<added>\t<deleted>\t<path>`, or with an empty path a rename's
        // old and new paths in the next two tokens.
        let mut parts = token.splitn(3, |&byte| byte == b'\t');
        let (Some(added), Some(deleted), Some(rest)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if rest.is_empty() {
            tokens.next();
            tokens.next();
        }
        // Binary files count no lines (`-`).
        let count = |bytes: &[u8]| -> u32 { lossy(bytes).parse().unwrap_or(0) };
        entry.additions = entry.additions.saturating_add(count(added));
        entry.deletions = entry.deletions.saturating_add(count(deleted));
        if !folder {
            // A single file has one entry; ignore anything after it.
            break;
        }
    }
}

/// Parses `git blame --line-porcelain` output.
fn parse_line_porcelain(output: &[u8]) -> Vec<BlameLine> {
    let mut lines = Vec::new();
    let mut commit = String::new();
    let mut line = 0u32;
    let mut name = String::new();
    let mut email = String::new();
    let mut time = 0i64;
    let mut zone = String::new();
    let mut summary = String::new();
    let mut header = true;
    for raw in output.split(|&byte| byte == b'\n') {
        if let Some(text) = raw.strip_prefix(b"\t") {
            let text = lossy(text);
            let committed = commit != UNCOMMITTED;
            lines.push(BlameLine {
                line,
                commit_id: committed.then(|| commit.clone()),
                author: Identity::new(name.clone(), email.clone()),
                authored: LocalTime::new(time, parse_offset(&format!("x {zone}"))),
                summary: if committed {
                    summary.clone()
                } else {
                    String::new()
                },
                text: text.strip_suffix('\r').map(str::to_owned).unwrap_or(text),
            });
            header = true;
            continue;
        }
        let raw = lossy(raw);
        if header {
            // `<id> <original line> <final line> [<lines in group>]`.
            let mut parts = raw.split(' ');
            if let (Some(id), Some(_), Some(final_line)) =
                (parts.next(), parts.next(), parts.next())
                && id.len() >= 40
                && id.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                commit = id.to_owned();
                line = final_line.parse().unwrap_or(0);
                header = false;
            }
            continue;
        }
        if let Some(value) = raw.strip_prefix("author ") {
            value.clone_into(&mut name);
        } else if let Some(value) = raw.strip_prefix("author-mail ") {
            value
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .clone_into(&mut email);
        } else if let Some(value) = raw.strip_prefix("author-time ") {
            time = value.trim().parse().unwrap_or(0);
        } else if let Some(value) = raw.strip_prefix("author-tz ") {
            value.trim().clone_into(&mut zone);
        } else if let Some(value) = raw.strip_prefix("summary ") {
            value.clone_into(&mut summary);
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(id: &str, author: &str, time: &str, subject: &str) -> Vec<u8> {
        format!(
            "\x1e{id}\x1f{}\x1f{author}\x1f{author}@x\x1f{time}\x1f2023-11-14 22:13:20 +0200\x1f{subject}\x1f",
            &id[..7]
        )
        .into_bytes()
    }

    #[test]
    fn file_log_reads_changes_renames_and_counts() {
        let mut output = header("bbbbbbbbbb", "Bob", "1700000000", "Rename");
        output.extend_from_slice(b"\n:100644 100644 aaa bbb R090\0old.rs\0new.rs\0");
        output.extend_from_slice(b"3\t1\t\0old.rs\0new.rs\0");
        output.extend_from_slice(&header("aaaaaaaaaa", "Ada", "1699990000", "Add"));
        output.extend_from_slice(b"\n:000000 100644 000 aaa A\0old.rs\0");
        output.extend_from_slice(b"10\t0\told.rs\0");
        let entries = parse_file_log(&output, "new.rs", false).unwrap();
        assert_eq!(entries.len(), 2);
        let rename = &entries[0];
        assert_eq!(rename.id, "bbbbbbbbbb");
        assert_eq!(rename.short_id, "bbbbbbb");
        assert_eq!(rename.change, ChangeKind::Renamed);
        assert_eq!(rename.path, "new.rs");
        assert_eq!(rename.old_path.as_deref(), Some("old.rs"));
        assert_eq!((rename.additions, rename.deletions), (3, 1));
        assert_eq!(rename.authored, LocalTime::new(1_700_000_000, 120));
        assert_eq!(rename.author, Identity::new("Bob", "Bob@x"));
        let added = &entries[1];
        assert_eq!(added.change, ChangeKind::Added);
        assert_eq!(added.path, "old.rs");
        assert_eq!(added.old_path, None);
        assert_eq!(added.additions, 10);
    }

    #[test]
    fn folder_log_sums_every_file_inside() {
        let mut output = header("cccccccccc", "Cy", "1700000000", "Docs");
        output.extend_from_slice(
            b"\n:100644 100644 a b M\0docs/a.md\0:000000 100644 0 c A\0docs/b.md\0",
        );
        output.extend_from_slice(b"2\t1\tdocs/a.md\0-\t-\tdocs/logo.png\0");
        output.extend_from_slice(b"5\t0\tdocs/b.md\0");
        let entries = parse_file_log(&output, "docs", true).unwrap();
        let entry = &entries[0];
        assert_eq!(entry.path, "docs");
        assert_eq!(entry.change, ChangeKind::Modified);
        assert_eq!((entry.additions, entry.deletions), (7, 1));
    }

    #[test]
    fn merges_without_changes_still_count() {
        let output = header("dddddddddd", "Di", "1700000000", "Merge");
        let entries = parse_file_log(&output, "a.rs", false).unwrap();
        assert_eq!(entries[0].change, ChangeKind::Modified);
        assert_eq!(entries[0].additions, 0);
    }

    #[test]
    fn bad_times_are_reported() {
        let output = header("eeeeeeeeee", "Ed", "soon", "x");
        assert!(parse_file_log(&output, "a", false).is_err());
        assert!(parse_file_log(b"\x1eabc", "a", false).is_err());
        assert!(parse_file_log(b"\n\0", "a", false).unwrap().is_empty());
    }

    #[test]
    fn blame_reads_every_line_with_its_commit() {
        let id = "a".repeat(40);
        let output = format!(
            "{id} 1 1 2\nauthor Ada\nauthor-mail <ada@x>\nauthor-time 1700000000\nauthor-tz -0130\nsummary Add\nfilename a.rs\n\tfirst\r\n\
             {id} 2 2\nauthor Ada\nauthor-mail <ada@x>\nauthor-time 1700000000\nauthor-tz -0130\nsummary Add\nfilename a.rs\n\tsecond\n\
             {UNCOMMITTED} 3 3 1\nauthor Not Committed Yet\nauthor-mail <not.committed.yet>\nauthor-time 1700000500\nauthor-tz +0000\nsummary Version of a.rs from a.rs\nfilename a.rs\n\tthird\n"
        );
        let lines = parse_line_porcelain(output.as_bytes());
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].line, 1);
        assert_eq!(lines[0].text, "first");
        assert_eq!(lines[0].commit_id.as_deref(), Some(id.as_str()));
        assert_eq!(lines[0].author, Identity::new("Ada", "ada@x"));
        assert_eq!(lines[0].authored, LocalTime::new(1_700_000_000, -90));
        assert_eq!(lines[1].summary, "Add");
        assert_eq!(lines[1].line, 2);
        assert_eq!(lines[2].commit_id, None);
        assert_eq!(lines[2].summary, "");
        assert_eq!(lines[2].text, "third");
    }
}
