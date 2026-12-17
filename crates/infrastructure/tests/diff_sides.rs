//! Integration tests for `GitCli` as `DiffSides`, in real temporary
//! repositories.

use std::fs;
use std::path::Path;
use std::process::Command;

use cherry_git_application::DiffSides;
use cherry_git_domain::{ChangeSide, ChangeTarget};
use cherry_git_infrastructure::GitCli;
use tempfile::TempDir;

fn git(dir: &Path, args: &[&str]) -> String {
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// A repository with `a.txt` ("one") and `old.txt` committed.
fn repository() -> TempDir {
    let dir = TempDir::new().unwrap();
    let root = dir.path();
    git(root, &["init", "-q", "-b", "main"]);
    for (key, value) in [
        ("user.name", "Ann Lee"),
        ("user.email", "ann@example.com"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(root, &["config", key, value]);
    }
    fs::write(root.join("a.txt"), "one\n").unwrap();
    fs::write(root.join("old.txt"), "same\ncontent\nhere\n").unwrap();
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "first"]);
    dir
}

type Texts = (Option<String>, Option<String>);

fn texts(versions: cherry_git_application::FileVersions) -> Texts {
    let text = |bytes: Option<Vec<u8>>| bytes.map(|bytes| String::from_utf8(bytes).unwrap());
    (text(versions.old), text(versions.new))
}

fn some(old: &str, new: &str) -> Texts {
    (Some(old.into()), Some(new.into()))
}

fn changed(root: &Path, target: &ChangeTarget, path: &str) -> Texts {
    texts(GitCli::new().changed(root, target, path).unwrap())
}

fn uncommitted(root: &Path, side: ChangeSide, path: &str) -> Texts {
    texts(GitCli::new().uncommitted(root, side, path).unwrap())
}

#[test]
fn staged_and_unstaged_versions_are_told_apart() {
    let dir = repository();
    let root = dir.path();
    fs::write(root.join("a.txt"), "two\n").unwrap();
    git(root, &["add", "a.txt"]);
    fs::write(root.join("a.txt"), "three\n").unwrap();
    assert_eq!(
        uncommitted(root, ChangeSide::Staged, "a.txt"),
        some("one\n", "two\n")
    );
    assert_eq!(
        uncommitted(root, ChangeSide::Unstaged, "a.txt"),
        some("two\n", "three\n")
    );
    assert_eq!(
        changed(root, &ChangeTarget::WorkingTree, "a.txt"),
        some("one\n", "three\n")
    );
}

#[test]
fn new_and_deleted_files_have_one_version() {
    let dir = repository();
    let root = dir.path();
    fs::write(root.join("new.txt"), "new\n").unwrap();
    fs::remove_file(root.join("a.txt")).unwrap();
    assert_eq!(
        uncommitted(root, ChangeSide::Unstaged, "new.txt"),
        (None, Some("new\n".into()))
    );
    assert_eq!(
        uncommitted(root, ChangeSide::Unstaged, "a.txt"),
        (Some("one\n".into()), None)
    );
}

#[test]
fn renamed_files_are_read_at_their_old_path() {
    let dir = repository();
    let root = dir.path();
    git(root, &["mv", "old.txt", "renamed.txt"]);
    let expected = some("same\ncontent\nhere\n", "same\ncontent\nhere\n");
    assert_eq!(
        uncommitted(root, ChangeSide::Staged, "renamed.txt"),
        expected
    );
    git(root, &["commit", "-q", "-m", "rename"]);
    let id = git(root, &["rev-parse", "HEAD"]);
    assert_eq!(
        changed(root, &ChangeTarget::Commit(id), "renamed.txt"),
        expected
    );
}

#[test]
fn commits_compare_with_their_first_parent() {
    let dir = repository();
    let root = dir.path();
    let first = git(root, &["rev-parse", "HEAD"]);
    fs::write(root.join("a.txt"), "two\n").unwrap();
    git(root, &["commit", "-qam", "second"]);
    let second = git(root, &["rev-parse", "HEAD"]);
    assert_eq!(
        changed(root, &ChangeTarget::Commit(first.clone()), "a.txt"),
        (None, Some("one\n".into()))
    );
    assert_eq!(
        changed(root, &ChangeTarget::Commit(second), "a.txt"),
        some("one\n", "two\n")
    );
    fs::write(root.join("a.txt"), "three\n").unwrap();
    assert_eq!(
        changed(root, &ChangeTarget::Comparison(first), "a.txt"),
        some("one\n", "three\n")
    );
}

#[test]
fn stashes_include_their_untracked_files() {
    let dir = repository();
    let root = dir.path();
    fs::write(root.join("a.txt"), "two\n").unwrap();
    fs::write(root.join("new.txt"), "new\n").unwrap();
    git(root, &["stash", "-q", "-u"]);
    let stash = ChangeTarget::Stash(git(root, &["rev-parse", "stash@{0}"]));
    assert_eq!(changed(root, &stash, "a.txt"), some("one\n", "two\n"));
    assert_eq!(
        changed(root, &stash, "new.txt"),
        (None, Some("new\n".into()))
    );
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    let dir = repository();
    let root = dir.path();
    let outside = TempDir::new().unwrap();
    let secret = outside.path().join("secret");
    fs::write(&secret, "secret").unwrap();
    std::os::unix::fs::symlink(&secret, root.join("link")).unwrap();
    assert_eq!(
        uncommitted(root, ChangeSide::Unstaged, "link"),
        (None, Some(secret.to_str().unwrap().into()))
    );
}
