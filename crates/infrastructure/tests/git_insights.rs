//! Integration tests for `GitCli` as the dashboard's
//! `RepositoryInsightsSource`, against real repositories created with the
//! installed git in temporary directories.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use cherry_git_application::{CancellationToken, GitError, RepositoryInsightsSource};
use cherry_git_domain::{Identity, SignatureState, UpstreamState};
use cherry_git_infrastructure::GitCli;
use tempfile::TempDir;

/// Runs git in `dir` as `author` at `date`, with no user/system config;
/// returns trimmed standard output.
fn git_as(dir: &Path, args: &[&str], author: (&str, &str), date: &str) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", author.0)
        .env("GIT_AUTHOR_EMAIL", author.1)
        .env("GIT_COMMITTER_NAME", "Ann Lee")
        .env("GIT_COMMITTER_EMAIL", "ann@example.com")
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_DATE", date)
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

const ANN: (&str, &str) = ("Ann Lee", "ann@example.com");
const BOB: (&str, &str) = ("Bob Old", "bob@old.example.com");

fn git(dir: &Path, args: &[&str]) -> String {
    git_as(dir, args, ANN, "2026-01-02T03:04:05+0200")
}

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

fn write(dir: &Path, name: &str, content: &[u8]) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn commit(dir: &Path, message: &str, author: (&str, &str), date: &str) {
    git_as(dir, &["add", "-A"], author, date);
    git_as(dir, &["commit", "-q", "-m", message], author, date);
}

/// History (oldest first), on `main`:
///
/// 1. `feat: add a` by Bob (old address, mapped to Bob New by `.mailmap`),
///    adds `src/a.rs` (3 lines) and `logo.bin` (binary); tagged `v1`.
/// 2. `fix: change a` by Ann with a Claude co-author: 1 line changed.
/// 3. `refactor: rename a` by Ann: renames `src/a.rs` to `src/b.rs`.
///
/// plus a merged branch `done`, an unmerged branch `wip` one commit
/// ahead, and `.gitattributes` storing `*.psd` in LFS.
struct Fixture {
    _dir: TempDir,
    root: PathBuf,
}

fn fixture() -> Fixture {
    let dir = TempDir::new().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    write(
        &root,
        ".mailmap",
        b"Bob New <bob@new.example.com> <bob@old.example.com>\n",
    );
    write(
        &root,
        ".gitattributes",
        b"*.psd filter=lfs diff=lfs merge=lfs -text\n",
    );
    write(&root, "src/a.rs", b"one\ntwo\nthree\n");
    write(&root, "logo.bin", &[0, 159, 146, 150, 0, 1, 2]);
    write(&root, "art.psd", b"pretend lfs pointer\n");
    commit(&root, "feat: add a", BOB, "2026-01-01T10:00:00+0200");
    git(&root, &["tag", "v1"]);
    write(&root, "src/a.rs", b"one\n2\nthree\n");
    commit(
        &root,
        "fix: change a\n\nCo-authored-by: Claude <noreply@anthropic.com>",
        ANN,
        "2026-01-02T10:00:00-0500",
    );
    git(&root, &["branch", "done"]);
    git(&root, &["mv", "src/a.rs", "src/b.rs"]);
    commit(&root, "refactor: rename a", ANN, "2026-01-03T10:00:00+0000");
    git(&root, &["checkout", "-q", "-b", "wip"]);
    write(&root, "wip.txt", b"later\n");
    commit(&root, "wip", ANN, "2026-01-04T10:00:00+0000");
    git(&root, &["checkout", "-q", "main"]);
    Fixture { _dir: dir, root }
}

fn cancel() -> CancellationToken {
    CancellationToken::new()
}

#[test]
fn history_has_authors_offsets_co_authors_and_renames() {
    let fixture = fixture();
    let git = GitCli::new();
    let commits = git.history(&fixture.root, 100, &cancel()).unwrap();
    assert_eq!(commits.len(), 3);
    let [rename, fix, first] = &commits[..] else {
        panic!("three commits")
    };
    assert_eq!(rename.subject, "refactor: rename a");
    assert_eq!(rename.files.len(), 1);
    assert_eq!(rename.files[0].path, "src/b.rs");
    assert_eq!(fix.authored.utc_offset_minutes, -300);
    assert_eq!(
        fix.co_authors,
        vec![Identity::new("Claude", "noreply@anthropic.com")]
    );
    assert_eq!(fix.lines_added(), 1);
    assert_eq!(fix.lines_deleted(), 1);
    // `.mailmap` applies to the author.
    assert_eq!(
        first.author,
        Identity::new("Bob New", "bob@new.example.com")
    );
    assert_eq!(first.committer_email, "ann@example.com");
    assert!(
        first
            .files
            .iter()
            .any(|file| file.path == "logo.bin" && file.is_binary())
    );
    assert_eq!(first.parent_count, 0);

    assert_eq!(git.history(&fixture.root, 1, &cancel()).unwrap().len(), 1);
    assert_eq!(git.commit_count(&fixture.root).unwrap(), 3);
}

#[test]
fn files_have_sizes_and_lfs_state() {
    let fixture = fixture();
    let git = GitCli::new();
    let files = git.tracked_files(&fixture.root, &cancel()).unwrap();
    let file = |path: &str| files.iter().find(|file| file.path == path).unwrap();
    assert_eq!(file("src/b.rs").size, 12);
    assert!(!file("src/b.rs").lfs);
    assert!(file("art.psd").lfs);
    assert_eq!(files.len(), 5);

    let blobs = git.largest_blobs(&fixture.root, 2, &cancel()).unwrap();
    assert_eq!(blobs.len(), 2);
    assert!(blobs[0].size >= blobs[1].size);
}

#[test]
fn branches_are_compared_with_the_default_branch() {
    let fixture = fixture();
    let git = GitCli::new();
    let default = git.default_branch(&fixture.root).unwrap();
    assert_eq!(default.as_deref(), Some("main"));
    let branches = git
        .branches(&fixture.root, default.as_deref(), &cancel())
        .unwrap();
    let branch = |name: &str| branches.iter().find(|branch| branch.name == name).unwrap();
    assert!(branch("main").is_head);
    assert!(branch("done").merged);
    assert!(!branch("wip").merged);
    let wip = branch("wip").divergence.unwrap();
    assert_eq!((wip.ahead, wip.behind), (1, 0));
    let done = branch("done").divergence.unwrap();
    assert_eq!((done.ahead, done.behind), (0, 1));
    assert_eq!(branch("main").divergence, None);
    assert_eq!(branch("wip").upstream, UpstreamState::None);
    assert!(branches.iter().all(|branch| !branch.is_remote));
}

#[test]
fn tags_latest_tag_signatures_objects_and_blame() {
    let fixture = fixture();
    let git = GitCli::new();
    let tags = git.tags(&fixture.root).unwrap();
    assert_eq!(tags.len(), 1);
    assert_eq!(tags[0].name, "v1");
    assert!(tags[0].time > 0);
    let latest = git.latest_tag(&fixture.root).unwrap().unwrap();
    assert_eq!((latest.name.as_str(), latest.commits_since), ("v1", 2));
    assert_eq!(
        git.signatures(&fixture.root, 10, &cancel()).unwrap(),
        vec![SignatureState::Unsigned; 3]
    );
    let objects = git.object_stats(&fixture.root).unwrap();
    assert!(objects.loose_objects + objects.packed_objects > 0);

    let blame = git.blame(&fixture.root, "src/b.rs", &cancel()).unwrap();
    let mut authors = blame.authors.clone();
    authors.sort_by(|a, b| a.0.name.cmp(&b.0.name));
    assert_eq!(
        authors,
        vec![
            (Identity::new("Ann Lee", "ann@example.com"), 1),
            (Identity::new("Bob New", "bob@new.example.com"), 2),
        ]
    );
    assert!(matches!(
        git.blame(&fixture.root, "missing.rs", &cancel()),
        Err(GitError::CommandFailed { .. })
    ));
}

#[test]
fn a_repository_without_commits_is_empty() {
    let dir = TempDir::new().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    let git = GitCli::new();
    assert!(git.history(&root, 10, &cancel()).unwrap().is_empty());
    assert_eq!(git.commit_count(&root).unwrap(), 0);
    assert!(git.signatures(&root, 10, &cancel()).unwrap().is_empty());
    assert!(git.tracked_files(&root, &cancel()).unwrap().is_empty());
    assert!(git.largest_blobs(&root, 10, &cancel()).unwrap().is_empty());
    assert!(git.tags(&root).unwrap().is_empty());
    assert_eq!(git.latest_tag(&root).unwrap(), None);
    assert!(git.branches(&root, None, &cancel()).unwrap().is_empty());
    // An unborn branch is still the current branch.
    assert_eq!(git.default_branch(&root).unwrap().as_deref(), Some("main"));
}

#[test]
fn cancelled_reads_stop() {
    let fixture = fixture();
    let token = cancel();
    token.cancel();
    assert!(matches!(
        GitCli::new().history(&fixture.root, 100, &token),
        Err(GitError::Cancelled)
    ));
}
