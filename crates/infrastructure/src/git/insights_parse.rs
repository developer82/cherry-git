//! Parsers for the git output the repository dashboard reads.
//!
//! Each parser takes raw bytes (paths may not be UTF-8; they are decoded
//! lossily for display) and is unit-tested with fixture output.

use std::collections::HashMap;

use cherry_git_domain::{
    AheadBehind, BlameRecord, BlobRecord, CommitRecord, FileStat, Identity, LocalTime, ObjectStats,
    SignatureState, TagRecord, TrackedFile, UpstreamState,
};

use super::parse::ParseError;

/// Start of each commit record in [`HISTORY_FORMAT`] output.
const RECORD: u8 = 0x1e;
/// Separator of the header fields in [`HISTORY_FORMAT`] output.
const FIELD: u8 = 0x1f;
/// Separator of co-authors in [`HISTORY_FORMAT`] output.
const CO_AUTHOR: char = '\u{1d}';

/// `git log --format` of [`parse_history`]: id, parents, author name and
/// email (after `.mailmap`), committer email, author time, author date with
/// offset, subject, and co-authors; then `--numstat -z` entries.
pub(crate) const HISTORY_FORMAT: &str = "--format=%x1e%H%x1f%P%x1f%aN%x1f%aE%x1f%cE%x1f%at%x1f%ai%x1f%s%x1f%(trailers:key=Co-authored-by,valueonly,separator=%x1d)%x1f";

/// `git for-each-ref --format` of [`parse_refs`]: full name, short name,
/// tip time, tip author, upstream track, upstream name, `*` if checked out.
pub(crate) const BRANCH_FORMAT: &str = "--format=%(refname)%00%(refname:short)%00%(committerdate:unix)%00%(authorname)%00%(upstream:track)%00%(upstream)%00%(HEAD)";

/// `git for-each-ref --format` of [`parse_tags`].
pub(crate) const TAG_FORMAT: &str = "--format=%(refname:short)%00%(creatordate:unix)";

fn error(detail: impl Into<String>) -> ParseError {
    ParseError(detail.into())
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Parses `git log` output in [`HISTORY_FORMAT`] with `--numstat -z`.
pub(crate) fn parse_history(output: &[u8]) -> Result<Vec<CommitRecord>, ParseError> {
    output
        .split(|&byte| byte == RECORD)
        .filter(|record| {
            !record
                .iter()
                .all(|byte| byte.is_ascii_whitespace() || *byte == 0)
        })
        .map(parse_commit)
        .collect()
}

fn parse_commit(record: &[u8]) -> Result<CommitRecord, ParseError> {
    let mut fields = record.splitn(10, |&byte| byte == FIELD);
    let mut next = |name: &str| {
        fields
            .next()
            .map(lossy)
            .ok_or_else(|| error(format!("commit without {name}")))
    };
    let id = next("id")?;
    let parents = next("parents")?;
    let author_name = next("author name")?;
    let author_email = next("author email")?;
    let committer_email = next("committer email")?;
    let time = next("time")?;
    let date = next("date")?;
    let subject = next("subject")?;
    let co_authors = next("co-authors")?;
    let stats = fields.next().unwrap_or_default();

    let unix: i64 = time
        .trim()
        .parse()
        .map_err(|_| error(format!("bad commit time {time:?}")))?;
    Ok(CommitRecord {
        id,
        parent_count: parents.split_whitespace().count(),
        author: Identity::new(author_name, author_email),
        committer_email,
        authored: LocalTime::new(unix, parse_offset(&date)),
        subject,
        co_authors: co_authors
            .split(CO_AUTHOR)
            .filter_map(parse_person)
            .collect(),
        files: parse_numstat(stats)?,
    })
}

/// The UTC offset in minutes at the end of a `%ai` date
/// (`2026-11-27 20:25:52 +0200`); 0 when missing.
pub(crate) fn parse_offset(date: &str) -> i32 {
    let Some(zone) = date.trim().rsplit(' ').next() else {
        return 0;
    };
    let (sign, digits) = match zone.split_at_checked(1) {
        Some(("+", digits)) => (1, digits),
        Some(("-", digits)) => (-1, digits),
        _ => return 0,
    };
    if digits.len() != 4 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return 0;
    }
    let hours: i32 = digits[..2].parse().unwrap_or(0);
    let minutes: i32 = digits[2..].parse().unwrap_or(0);
    sign * (hours * 60 + minutes)
}

/// `Name <email>` (as in trailers) as an identity.
fn parse_person(text: &str) -> Option<Identity> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    Some(match text.rsplit_once('<') {
        Some((name, email)) => Identity::new(name.trim(), email.trim_end_matches('>').trim()),
        None => Identity::new(text, ""),
    })
}

/// `--numstat -z` entries: `added\tdeleted\tpath\0`, or for renames
/// `added\tdeleted\t\0old\0new\0`. Binary files have `-` counts.
fn parse_numstat(stats: &[u8]) -> Result<Vec<FileStat>, ParseError> {
    let mut tokens = stats.split(|&byte| byte == 0).map(|token| {
        let start = token
            .iter()
            .position(|byte| *byte != b'\n')
            .unwrap_or(token.len());
        &token[start..]
    });
    let mut files = Vec::new();
    while let Some(token) = tokens.next() {
        if token.is_empty() {
            continue;
        }
        let mut parts = token.splitn(3, |&byte| byte == b'\t');
        let (Some(added), Some(deleted), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(error(format!("bad numstat entry {:?}", lossy(token))));
        };
        let path = if path.is_empty() {
            // A rename: the old and the new path follow.
            tokens.next();
            tokens
                .next()
                .ok_or_else(|| error("rename without a new path"))?
        } else {
            path
        };
        files.push(FileStat {
            path: lossy(path),
            added: parse_count(added)?,
            deleted: parse_count(deleted)?,
        });
    }
    Ok(files)
}

fn parse_count(text: &[u8]) -> Result<Option<u32>, ParseError> {
    if text == b"-" {
        return Ok(None);
    }
    std::str::from_utf8(text)
        .ok()
        .and_then(|text| text.parse().ok())
        .map(Some)
        .ok_or_else(|| error(format!("bad line count {:?}", lossy(text))))
}

/// `git log --format=%G?` output, one state per line.
pub(crate) fn parse_signatures(output: &str) -> Vec<SignatureState> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| match line {
            "G" | "U" => SignatureState::Good,
            "B" => SignatureState::Bad,
            "N" => SignatureState::Unsigned,
            // X/Y (expired), R (revoked), E (cannot be checked).
            _ => SignatureState::Unverified,
        })
        .collect()
}

/// `git ls-tree -r -l -z HEAD` output: blobs with their sizes (submodules
/// and other entries are skipped).
pub(crate) fn parse_tree(output: &[u8]) -> Result<Vec<TrackedFile>, ParseError> {
    let mut files = Vec::new();
    for entry in output
        .split(|&byte| byte == 0)
        .filter(|entry| !entry.is_empty())
    {
        let tab = entry
            .iter()
            .position(|&byte| byte == b'\t')
            .ok_or_else(|| error(format!("bad tree entry {:?}", lossy(entry))))?;
        let meta = lossy(&entry[..tab]);
        let mut parts = meta.split_whitespace();
        let kind = parts.nth(1);
        let size = parts.nth(1);
        if kind != Some("blob") {
            continue;
        }
        let size = size
            .and_then(|size| size.parse().ok())
            .ok_or_else(|| error(format!("bad tree entry size {meta:?}")))?;
        files.push(TrackedFile {
            path: lossy(&entry[tab + 1..]),
            size,
            lfs: false,
        });
    }
    Ok(files)
}

/// Paths `git check-attr -z filter` reports with `filter=lfs`
/// (`path\0filter\0value\0` triples).
pub(crate) fn parse_lfs_paths(output: &[u8]) -> Vec<String> {
    let tokens: Vec<&[u8]> = output.split(|&byte| byte == 0).collect();
    tokens
        .chunks_exact(3)
        .filter(|triple| triple[1] == b"filter" && triple[2] == b"lfs")
        .map(|triple| lossy(triple[0]))
        .collect()
}

/// `git cat-file --batch-check='%(objecttype) %(objectsize) %(rest)'`
/// output: the `limit` largest blobs that have a path, largest first.
pub(crate) fn parse_blobs(output: &[u8], limit: usize) -> Vec<BlobRecord> {
    let mut blobs: Vec<BlobRecord> = output
        .split(|&byte| byte == b'\n')
        .filter_map(|line| {
            let line = lossy(line);
            let mut parts = line.splitn(3, ' ');
            if parts.next() != Some("blob") {
                return None;
            }
            let size = parts.next()?.parse().ok()?;
            let path = parts.next().filter(|path| !path.is_empty())?;
            Some(BlobRecord {
                path: path.to_owned(),
                size,
            })
        })
        .collect();
    blobs.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    blobs.truncate(limit);
    blobs
}

/// One ref of [`BRANCH_FORMAT`] output, before merging and comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RawBranch {
    pub full_name: String,
    pub name: String,
    pub time: i64,
    pub author: String,
    pub upstream: UpstreamState,
    pub is_head: bool,
}

/// Parses `git for-each-ref` output in [`BRANCH_FORMAT`], skipping
/// symbolic remote `HEAD` refs.
pub(crate) fn parse_refs(output: &str) -> Vec<RawBranch> {
    output
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\0').collect();
            let [full_name, name, time, author, track, upstream, head] = fields[..] else {
                return None;
            };
            if full_name.starts_with("refs/remotes/") && full_name.ends_with("/HEAD") {
                return None;
            }
            Some(RawBranch {
                full_name: full_name.to_owned(),
                name: name.to_owned(),
                time: time.trim().parse().unwrap_or(0),
                author: author.to_owned(),
                upstream: parse_track(track, upstream),
                is_head: head.trim() == "*",
            })
        })
        .collect()
}

/// `%(upstream:track)` (`[ahead 1, behind 2]`, `[gone]`, or empty).
fn parse_track(track: &str, upstream: &str) -> UpstreamState {
    if upstream.trim().is_empty() {
        return UpstreamState::None;
    }
    let track = track.trim().trim_start_matches('[').trim_end_matches(']');
    if track == "gone" {
        return UpstreamState::Gone;
    }
    let mut counts = AheadBehind::default();
    for part in track.split(',').map(str::trim) {
        if let Some(count) = part.strip_prefix("ahead ") {
            counts.ahead = count.parse().unwrap_or(0);
        } else if let Some(count) = part.strip_prefix("behind ") {
            counts.behind = count.parse().unwrap_or(0);
        }
    }
    UpstreamState::Tracking(counts)
}

/// `git rev-list --left-right --count base...branch` output
/// (`behind\tahead`).
pub(crate) fn parse_divergence(output: &str) -> Option<AheadBehind> {
    let mut parts = output.split_whitespace();
    let behind = parts.next()?.parse().ok()?;
    let ahead = parts.next()?.parse().ok()?;
    Some(AheadBehind { ahead, behind })
}

/// Parses `git for-each-ref` output in [`TAG_FORMAT`].
pub(crate) fn parse_tags(output: &str) -> Vec<TagRecord> {
    output
        .lines()
        .filter_map(|line| {
            let (name, time) = line.split_once('\0')?;
            Some(TagRecord {
                name: name.to_owned(),
                time: time.trim().parse().unwrap_or(0),
            })
        })
        .filter(|tag| !tag.name.is_empty())
        .collect()
}

/// `git count-objects -v` output (sizes in KiB) as bytes.
pub(crate) fn parse_object_stats(output: &str) -> ObjectStats {
    let values: HashMap<&str, u64> = output
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(':')?;
            Some((key.trim(), value.trim().parse().ok()?))
        })
        .collect();
    let value = |key: &str| values.get(key).copied().unwrap_or(0);
    ObjectStats {
        loose_objects: value("count"),
        loose_bytes: value("size") * 1024,
        packed_objects: value("in-pack"),
        packs: value("packs"),
        pack_bytes: value("size-pack") * 1024,
    }
}

/// `git blame --line-porcelain` output: lines per author.
pub(crate) fn parse_blame(path: &str, output: &[u8]) -> BlameRecord {
    let mut counts: HashMap<(String, String), u32> = HashMap::new();
    let mut order: Vec<(String, String)> = Vec::new();
    let mut name: Option<String> = None;
    for line in output.split(|&byte| byte == b'\n') {
        if let Some(author) = line.strip_prefix(b"author ") {
            name = Some(lossy(author));
        } else if let Some(mail) = line.strip_prefix(b"author-mail ") {
            let email = lossy(mail)
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .to_owned();
            let key = (name.take().unwrap_or_default(), email);
            let count = counts.entry(key.clone()).or_insert_with(|| {
                order.push(key);
                0
            });
            *count += 1;
        }
    }
    BlameRecord {
        path: path.to_owned(),
        authors: order
            .into_iter()
            .map(|key| {
                let count = counts.get(&key).copied().unwrap_or(0);
                (Identity::new(key.0, key.1), count)
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history_fixture() -> Vec<u8> {
        let mut output = Vec::new();
        output.extend_from_slice(
            b"\x1eaaaa\x1fp1 p2\x1fAda\x1fada@x\x1fada@x\x1f1700000000\x1f2023-11-14 22:13:20 +0200\x1fMerge branch 'x'\x1f\x1f\0",
        );
        output.extend_from_slice(
            b"\x1ebbbb\x1fp1\x1fBob\x1fbob@x\x1fada@x\x1f1699999000\x1f2023-11-14 21:56:40 -0530\x1ffeat: a\x1fClaude <noreply@anthropic.com>\x1dEve <eve@x>\x1f\0\n",
        );
        output.extend_from_slice(b"10\t2\tsrc/a.rs\0-\t-\tlogo.png\0");
        output.extend_from_slice(b"3\t1\t\0old/name.rs\0new/name.rs\0");
        output
    }

    #[test]
    fn history_records_have_headers_and_file_stats() {
        let commits = parse_history(&history_fixture()).unwrap();
        assert_eq!(commits.len(), 2);
        let merge = &commits[0];
        assert_eq!(merge.id, "aaaa");
        assert!(merge.is_merge());
        assert!(merge.files.is_empty());
        assert_eq!(merge.authored, LocalTime::new(1_700_000_000, 120));
        let feature = &commits[1];
        assert_eq!(feature.author, Identity::new("Bob", "bob@x"));
        assert_eq!(feature.committer_email, "ada@x");
        assert_eq!(feature.authored.utc_offset_minutes, -330);
        assert_eq!(feature.subject, "feat: a");
        assert_eq!(
            feature.co_authors,
            vec![
                Identity::new("Claude", "noreply@anthropic.com"),
                Identity::new("Eve", "eve@x")
            ]
        );
        assert_eq!(
            feature.files,
            vec![
                FileStat {
                    path: "src/a.rs".to_owned(),
                    added: Some(10),
                    deleted: Some(2)
                },
                FileStat {
                    path: "logo.png".to_owned(),
                    added: None,
                    deleted: None
                },
                FileStat {
                    path: "new/name.rs".to_owned(),
                    added: Some(3),
                    deleted: Some(1)
                },
            ]
        );
    }

    #[test]
    fn empty_history_output_has_no_commits() {
        assert!(parse_history(b"").unwrap().is_empty());
        assert!(parse_history(b"\n").unwrap().is_empty());
    }

    #[test]
    fn malformed_history_is_an_error() {
        assert!(parse_history(b"\x1eaaaa\x1fp").is_err());
        assert!(
            parse_history(b"\x1ea\x1f\x1fA\x1fa@x\x1fa@x\x1fsoon\x1fd\x1fs\x1f\x1f\0").is_err()
        );
        assert!(
            parse_history(b"\x1ea\x1f\x1fA\x1fa@x\x1fa@x\x1f1\x1fd\x1fs\x1f\x1f\0x\ty\tz\0")
                .is_err()
        );
        assert!(
            parse_history(b"\x1ea\x1f\x1fA\x1fa@x\x1fa@x\x1f1\x1fd\x1fs\x1f\x1f\0bad\0").is_err()
        );
        assert!(
            parse_history(b"\x1ea\x1f\x1fA\x1fa@x\x1fa@x\x1f1\x1fd\x1fs\x1f\x1f\x001\t1\t\0old")
                .is_err()
        );
    }

    #[test]
    fn offsets_are_parsed_from_the_date() {
        assert_eq!(parse_offset("2026-01-01 10:00:00 +0545"), 345);
        assert_eq!(parse_offset("2026-01-01 10:00:00 -0800"), -480);
        assert_eq!(parse_offset("2026-01-01 10:00:00 Z"), 0);
        assert_eq!(parse_offset("2026-01-01 10:00:00 +08"), 0);
        assert_eq!(parse_offset(""), 0);
    }

    #[test]
    fn people_without_email_keep_their_name() {
        assert_eq!(parse_person("  "), None);
        assert_eq!(parse_person("Bot"), Some(Identity::new("Bot", "")));
    }

    #[test]
    fn signature_letters_map_to_states() {
        assert_eq!(
            parse_signatures("G\nU\nB\nN\nE\nX\n\n"),
            vec![
                SignatureState::Good,
                SignatureState::Good,
                SignatureState::Bad,
                SignatureState::Unsigned,
                SignatureState::Unverified,
                SignatureState::Unverified,
            ]
        );
    }

    #[test]
    fn tree_entries_are_blobs_with_sizes() {
        let output = b"100644 blob 1111111111111111111111111111111111111111     120\tsrc/a b.rs\x00160000 commit 2222222222222222222222222222222222222222       -\tvendor/lib\x00100755 blob 3333333333333333333333333333333333333333       7\trun.sh\0";
        assert_eq!(
            parse_tree(output).unwrap(),
            vec![
                TrackedFile {
                    path: "src/a b.rs".to_owned(),
                    size: 120,
                    lfs: false
                },
                TrackedFile {
                    path: "run.sh".to_owned(),
                    size: 7,
                    lfs: false
                },
            ]
        );
        assert!(parse_tree(b"100644 blob x").is_err());
        assert!(parse_tree(b"100644 blob x -\tbad\0").is_err());
    }

    #[test]
    fn lfs_paths_come_from_the_filter_attribute() {
        let output = b"a.psd\0filter\0lfs\0b.rs\0filter\0unspecified\0";
        assert_eq!(parse_lfs_paths(output), vec!["a.psd".to_owned()]);
        assert!(parse_lfs_paths(b"").is_empty());
    }

    #[test]
    fn blobs_are_ranked_by_size_and_need_a_path() {
        let output = b"blob 10 small.txt\nblob 900 big file.bin\ntree 50 src\nblob 999\ncommit 1 x\nblob 500 mid.rs\n";
        let blobs = parse_blobs(output, 2);
        assert_eq!(
            blobs,
            vec![
                BlobRecord {
                    path: "big file.bin".to_owned(),
                    size: 900
                },
                BlobRecord {
                    path: "mid.rs".to_owned(),
                    size: 500
                },
            ]
        );
    }

    #[test]
    fn refs_have_upstream_state_and_skip_remote_head() {
        let output = "refs/heads/main\0main\x001700000000\0Ada\0[ahead 1, behind 2]\0refs/remotes/origin/main\0*\n\
refs/heads/old\0old\x00100\0Bob\0[gone]\0refs/remotes/origin/old\0 \n\
refs/heads/local\0local\x00200\0Cy\0\0\0 \n\
refs/heads/even\0even\x00300\0Cy\0\0refs/remotes/origin/even\0 \n\
refs/remotes/origin/HEAD\0origin\x000\0\0\0\0 \n\
refs/remotes/origin/main\0origin/main\x001700000000\0Ada\0\0\0 \n\
broken line\n";
        let refs = parse_refs(output);
        assert_eq!(refs.len(), 5);
        assert_eq!(
            refs[0].upstream,
            UpstreamState::Tracking(AheadBehind {
                ahead: 1,
                behind: 2
            })
        );
        assert!(refs[0].is_head);
        assert_eq!(refs[0].time, 1_700_000_000);
        assert_eq!(refs[1].upstream, UpstreamState::Gone);
        assert_eq!(refs[2].upstream, UpstreamState::None);
        assert_eq!(
            refs[3].upstream,
            UpstreamState::Tracking(AheadBehind::default())
        );
        assert_eq!(refs[4].full_name, "refs/remotes/origin/main");
    }

    #[test]
    fn divergence_counts_are_behind_then_ahead() {
        assert_eq!(
            parse_divergence("3\t5\n"),
            Some(AheadBehind {
                ahead: 5,
                behind: 3
            })
        );
        assert_eq!(parse_divergence(""), None);
    }

    #[test]
    fn tags_have_dates() {
        assert_eq!(
            parse_tags("v1\x00100\nv2\0\n\0 5\n"),
            vec![
                TagRecord {
                    name: "v1".to_owned(),
                    time: 100
                },
                TagRecord {
                    name: "v2".to_owned(),
                    time: 0
                },
            ]
        );
    }

    #[test]
    fn object_counts_convert_kib_to_bytes() {
        let stats = parse_object_stats(
            "count: 4\nsize: 16\nin-pack: 300\npacks: 2\nsize-pack: 1024\nprune-packable: 0\ngarbage: 0\n",
        );
        assert_eq!(
            stats,
            ObjectStats {
                loose_objects: 4,
                loose_bytes: 16 * 1024,
                packed_objects: 300,
                packs: 2,
                pack_bytes: 1024 * 1024,
            }
        );
        assert_eq!(parse_object_stats(""), ObjectStats::default());
    }

    #[test]
    fn blame_counts_lines_per_author() {
        let output = b"aaaa 1 1 2\nauthor Ada\nauthor-mail <ada@x>\nauthor-time 1\n\tline one\n\
aaaa 2 2\nauthor Ada\nauthor-mail <ada@x>\n\tline two\n\
bbbb 3 3 1\nauthor Bob\nauthor-mail <bob@x>\n\tline three\n";
        let blame = parse_blame("a.rs", output);
        assert_eq!(blame.path, "a.rs");
        assert_eq!(
            blame.authors,
            vec![
                (Identity::new("Ada", "ada@x"), 2),
                (Identity::new("Bob", "bob@x"), 1)
            ]
        );
    }
}
