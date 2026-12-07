//! Integration tests for `GitCli` as a `WorkingCopy`: staging, unstaging,
//! discarding, hunk application, and committing in real temporary
//! repositories.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use cherry_git_application::{CommitOptions, GitError, RepositoryListing, WorkingCopy};
use cherry_git_domain::{
    ChangeSide, CommitMessage, DiffContext, DiffLineKind, EntryState, HunkAction, LineCounts,
    WorkingTreeEntry,
};
use cherry_git_infrastructure::GitCli;
use tempfile::TempDir;

/// Settings that make test repositories independent of the user's own git
/// configuration where it matters.
const LOCAL_CONFIG: &[(&str, &str)] = &[
    ("user.name", "Ann Lee"),
    ("user.email", "ann@example.com"),
    ("commit.gpgsign", "false"),
    ("core.hooksPath", ".git/hooks"),
    ("core.autocrlf", "false"),
    ("apply.whitespace", "nowarn"),
];

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null_device())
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

fn null_device() -> &'static str {
    if cfg!(windows) { "NUL" } else { "/dev/null" }
}

fn write(dir: &Path, name: &str, content: &str) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

fn read(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap()
}

/// An empty repository on `main` (no commits).
fn empty() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    for (key, value) in LOCAL_CONFIG {
        git(&root, &["config", key, value]);
    }
    (dir, root)
}

/// A repository with one commit adding `a.txt` (ten numbered lines) and
/// `b.txt`.
fn repo() -> (TempDir, PathBuf) {
    let (dir, root) = empty();
    write(&root, "a.txt", &numbered(10));
    write(&root, "b.txt", "bee\n");
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "first"]);
    (dir, root)
}

fn numbered(count: usize) -> String {
    (1..=count).map(|n| format!("line {n}\n")).collect()
}

fn paths(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_owned()).collect()
}

fn cli() -> GitCli {
    GitCli::new()
}

fn message(text: &str) -> CommitMessage {
    CommitMessage::new(text).unwrap()
}

#[test]
fn changes_are_split_into_staged_and_unstaged() {
    let (_dir, root) = repo();
    write(&root, "a.txt", "changed\n");
    git(&root, &["add", "a.txt"]);
    write(&root, "a.txt", "changed again\n");
    fs::remove_file(root.join("b.txt")).unwrap();
    write(&root, "new file.txt", "x\n");
    write(&root, ".gitignore", "*.log\n");
    write(&root, "skip.log", "ignored\n");
    let changes = cli().changes(&root).unwrap();
    let a = changes.entry("a.txt").unwrap();
    assert_eq!(
        (a.staged, a.unstaged),
        (EntryState::Modified, EntryState::Modified)
    );
    let b = changes.entry("b.txt").unwrap();
    assert_eq!(
        (b.staged, b.unstaged),
        (EntryState::Unchanged, EntryState::Deleted)
    );
    assert!(changes.entry("new file.txt").unwrap().is_untracked());
    assert!(
        changes.entry("skip.log").is_none(),
        "ignored files are hidden"
    );
    assert_eq!(changes.count(ChangeSide::Staged), 1);
    assert_eq!(changes.count(ChangeSide::Unstaged), 4);
}

#[test]
fn changes_count_lines_staged_unstaged_and_untracked_against_head() {
    let (_dir, root) = repo();
    // a.txt: 10 lines → 3 lines, the first two staged; lines 1–3 change.
    write(&root, "a.txt", "one\nline 2\nline 3\n");
    git(&root, &["add", "a.txt"]);
    write(&root, "a.txt", "one\ntwo\nline 3\n");
    fs::remove_file(root.join("b.txt")).unwrap();
    write(&root, "new.txt", "x\ny\n");
    let expected = LineCounts {
        added: 2 + 2,
        deleted: 9 + 1,
    };
    let changes = cli().changes(&root).unwrap();
    assert_eq!(changes.lines, expected);
    assert_eq!(changes.status().lines, expected);
    let snapshot = cherry_git_application::GitRepository::snapshot(&cli(), &root, 10).unwrap();
    assert_eq!(snapshot.working_tree.lines, expected);
}

#[test]
fn a_clean_tree_has_no_line_counts() {
    let (_dir, root) = repo();
    assert_eq!(cli().changes(&root).unwrap().lines, LineCounts::default());
}

#[test]
fn line_counts_without_commits_compare_with_the_index() {
    let (_dir, root) = empty();
    write(&root, "staged.txt", "a\nb\nc\n");
    git(&root, &["add", "staged.txt"]);
    write(&root, "loose.txt", "z\n");
    // With no commit, every staged line is new; the untracked file adds one.
    assert_eq!(
        cli().changes(&root).unwrap().lines,
        LineCounts {
            added: 3 + 1,
            deleted: 0,
        }
    );
}

#[test]
fn staging_and_unstaging_whole_files() {
    let (_dir, root) = repo();
    write(&root, "a.txt", "changed\n");
    fs::remove_file(root.join("b.txt")).unwrap();
    write(&root, "dir/new.txt", "x\n");
    let cli = cli();
    cli.stage(&root, &paths(&["a.txt", "b.txt", "dir/new.txt"]))
        .unwrap();
    let changes = cli.changes(&root).unwrap();
    assert_eq!(changes.count(ChangeSide::Staged), 3);
    assert_eq!(changes.count(ChangeSide::Unstaged), 0);
    assert_eq!(changes.entry("b.txt").unwrap().staged, EntryState::Deleted);
    cli.unstage(&root, &paths(&["a.txt", "dir/new.txt"]))
        .unwrap();
    let changes = cli.changes(&root).unwrap();
    assert_eq!(
        changes.entry("a.txt").unwrap(),
        &WorkingTreeEntry::tracked("a.txt", EntryState::Unchanged, EntryState::Modified)
    );
    assert!(changes.entry("dir/new.txt").unwrap().is_untracked());
    assert_eq!(read(&root, "a.txt"), "changed\n", "content is kept");
}

#[test]
fn unstaging_a_rename_unstages_both_paths() {
    let (_dir, root) = repo();
    git(&root, &["mv", "a.txt", "moved.txt"]);
    let cli = cli();
    let changes = cli.changes(&root).unwrap();
    let moved = changes.entry("moved.txt").unwrap();
    assert_eq!(moved.staged, EntryState::Renamed);
    assert_eq!(moved.old_path.as_deref(), Some("a.txt"));
    let diff = cli
        .diff(&root, ChangeSide::Staged, "moved.txt", DiffContext::Changes)
        .unwrap();
    assert!(diff.lines.is_empty(), "a pure rename has no content diff");
    cli.unstage(&root, &paths(&["moved.txt"])).unwrap();
    let changes = cli.changes(&root).unwrap();
    assert_eq!(changes.count(ChangeSide::Staged), 0);
    assert_eq!(
        changes.entry("a.txt").unwrap().unstaged,
        EntryState::Deleted
    );
    assert!(changes.entry("moved.txt").unwrap().is_untracked());
}

#[test]
fn files_in_a_repository_without_commits_can_be_staged_and_unstaged() {
    let (_dir, root) = empty();
    write(&root, "first.txt", "hello\n");
    let cli = cli();
    cli.stage(&root, &paths(&["first.txt"])).unwrap();
    let staged = cli
        .diff(&root, ChangeSide::Staged, "first.txt", DiffContext::Changes)
        .unwrap();
    assert_eq!(staged.hunks.len(), 1);
    assert_eq!(staged.lines[1].text, "hello");
    cli.unstage(&root, &paths(&["first.txt"])).unwrap();
    assert!(
        cli.changes(&root)
            .unwrap()
            .entry("first.txt")
            .unwrap()
            .is_untracked()
    );
    assert_eq!(cli.head_message(&root).unwrap(), None);
    assert!(cli.recent_messages(&root, 10).unwrap().is_empty());
}

#[test]
fn discarding_restores_tracked_files_and_deletes_untracked_ones() {
    let (_dir, root) = repo();
    write(&root, "a.txt", "staged\n");
    git(&root, &["add", "a.txt"]);
    write(&root, "a.txt", "not staged\n");
    fs::remove_file(root.join("b.txt")).unwrap();
    write(&root, "junk.txt", "x\n");
    write(&root, ".gitignore", "*.log\n");
    write(&root, "keep.log", "ignored\n");
    let cli = cli();
    cli.discard(&root, &paths(&["a.txt", "b.txt", "junk.txt"]))
        .unwrap();
    assert_eq!(read(&root, "a.txt"), "staged\n", "staged content stays");
    assert_eq!(read(&root, "b.txt"), "bee\n");
    assert!(!root.join("junk.txt").exists());
    assert!(
        root.join("keep.log").exists(),
        "ignored files are untouched"
    );
    assert!(root.join(".gitignore").exists(), "only named files go");
}

#[test]
fn unstaged_diffs_compare_with_the_index_and_list_hunks() {
    let (_dir, root) = repo();
    let mut lines: Vec<String> = numbered(10).lines().map(str::to_owned).collect();
    lines[0] = "first changed".into();
    lines[9] = "last changed".into();
    write(&root, "a.txt", &(lines.join("\n") + "\n"));
    let diff = cli()
        .diff(&root, ChangeSide::Unstaged, "a.txt", DiffContext::Changes)
        .unwrap();
    assert_eq!(diff.hunks.len(), 2, "the changes are far apart");
    let headers = diff
        .lines
        .iter()
        .filter(|line| line.kind == DiffLineKind::Hunk)
        .count();
    assert_eq!(headers, 2);
    let untracked = {
        write(&root, "u.txt", "u\n");
        cli()
            .diff(&root, ChangeSide::Unstaged, "u.txt", DiffContext::Changes)
            .unwrap()
    };
    assert!(
        untracked.hunks.is_empty(),
        "untracked files are staged whole"
    );
    assert_eq!(untracked.lines[1].text, "u");
}

/// `a.txt` with its first and last lines changed: two hunks.
fn two_hunks(root: &Path) {
    let mut lines: Vec<String> = numbered(10).lines().map(str::to_owned).collect();
    lines[0] = "first changed".into();
    lines[9] = "last changed".into();
    write(root, "a.txt", &(lines.join("\n") + "\n"));
}

#[test]
fn single_hunks_are_staged_unstaged_and_discarded() {
    let (_dir, root) = repo();
    two_hunks(&root);
    let cli = cli();
    let diff = cli
        .diff(&root, ChangeSide::Unstaged, "a.txt", DiffContext::Changes)
        .unwrap();
    cli.apply_hunk(&root, "a.txt", HunkAction::Stage, &diff.hunks[1])
        .unwrap();
    let staged = git(&root, &["show", ":a.txt"]);
    assert!(staged.ends_with("last changed"));
    assert!(staged.starts_with("line 1\n"), "first hunk is not staged");

    let staged_diff = cli
        .diff(&root, ChangeSide::Staged, "a.txt", DiffContext::Changes)
        .unwrap();
    assert_eq!(staged_diff.hunks.len(), 1);
    cli.apply_hunk(&root, "a.txt", HunkAction::Unstage, &staged_diff.hunks[0])
        .unwrap();
    assert_eq!(git(&root, &["diff", "--cached", "--name-only"]), "");

    let diff = cli
        .diff(&root, ChangeSide::Unstaged, "a.txt", DiffContext::Changes)
        .unwrap();
    cli.apply_hunk(&root, "a.txt", HunkAction::Discard, &diff.hunks[0])
        .unwrap();
    let content = read(&root, "a.txt");
    assert!(content.starts_with("line 1\n"), "first hunk discarded");
    assert!(content.ends_with("last changed\n"), "second hunk kept");
}

#[test]
fn full_file_diffs_show_every_line_and_stage_single_hunks() {
    let (_dir, root) = repo();
    two_hunks(&root);
    let cli = cli();
    let diff = cli
        .diff(&root, ChangeSide::Unstaged, "a.txt", DiffContext::FullFile)
        .unwrap();
    let changes = cli
        .diff(&root, ChangeSide::Unstaged, "a.txt", DiffContext::Changes)
        .unwrap();
    assert_eq!(diff.hunks, changes.hunks, "hunks apply as usual");
    let headers = headers_of(&diff);
    assert_eq!(headers.len(), 2);
    let new_lines: Vec<u32> = diff.lines.iter().filter_map(|line| line.new_line).collect();
    assert_eq!(new_lines, (1..=10).collect::<Vec<_>>(), "every line shown");
    // The second header comes right before the lines its hunk covers.
    let after = &diff.lines[headers[1] + 1];
    assert_eq!(
        after.new_line,
        changes.lines[headers_of(&changes)[1] + 1].new_line
    );

    cli.apply_hunk(&root, "a.txt", HunkAction::Stage, &diff.hunks[1])
        .unwrap();
    let staged = git(&root, &["show", ":a.txt"]);
    assert!(staged.ends_with("last changed"));
    assert!(staged.starts_with("line 1\n"), "first hunk is not staged");
    let staged_diff = cli
        .diff(&root, ChangeSide::Staged, "a.txt", DiffContext::FullFile)
        .unwrap();
    assert_eq!(staged_diff.hunks.len(), 1);
    assert_eq!(
        staged_diff.lines.len(),
        12,
        "header, 10 lines, and the old one"
    );
}

/// Indexes of the hunk headers in `diff`.
fn headers_of(diff: &cherry_git_domain::WorkingDiff) -> Vec<usize> {
    diff.lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.kind == DiffLineKind::Hunk)
        .map(|(index, _)| index)
        .collect()
}

#[test]
fn stale_hunks_are_rejected() {
    let (_dir, root) = repo();
    two_hunks(&root);
    let cli = cli();
    let diff = cli
        .diff(&root, ChangeSide::Unstaged, "a.txt", DiffContext::Changes)
        .unwrap();
    write(&root, "a.txt", "rewritten\n");
    let error = cli
        .apply_hunk(&root, "a.txt", HunkAction::Stage, &diff.hunks[0])
        .unwrap_err();
    assert!(matches!(error, GitError::HunkChanged), "{error:?}");
    assert_eq!(git(&root, &["diff", "--cached", "--name-only"]), "");
}

#[test]
fn hunks_keep_crlf_endings_and_missing_final_newlines() {
    let (_dir, root) = empty();
    write(&root, "crlf.txt", "one\r\ntwo\r\n");
    write(&root, "tail.txt", "end");
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "first"]);
    write(&root, "crlf.txt", "one\r\nTWO\r\n");
    write(&root, "tail.txt", "END");
    let cli = cli();
    for path in ["crlf.txt", "tail.txt"] {
        let diff = cli
            .diff(&root, ChangeSide::Unstaged, path, DiffContext::Changes)
            .unwrap();
        cli.apply_hunk(&root, path, HunkAction::Stage, &diff.hunks[0])
            .unwrap();
    }
    assert_eq!(git(&root, &["show", ":crlf.txt"]), "one\r\nTWO");
    let output = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["show", ":tail.txt"])
        .output()
        .unwrap();
    assert_eq!(output.stdout, b"END");
}

#[test]
fn commits_and_amends() {
    let (_dir, root) = repo();
    write(&root, "a.txt", "changed\n");
    let cli = cli();
    cli.stage(&root, &paths(&["a.txt"])).unwrap();
    let id = cli
        .commit(
            &root,
            &message("Change a\n\nWith a body"),
            CommitOptions::default(),
        )
        .unwrap();
    assert_eq!(id, git(&root, &["rev-parse", "--short", "HEAD"]));
    assert_eq!(
        cli.head_message(&root).unwrap().as_deref(),
        Some("Change a\n\nWith a body")
    );
    let amended = cli
        .commit(&root, &message("Reworded"), CommitOptions { amend: true })
        .unwrap();
    assert_ne!(amended, id);
    assert_eq!(git(&root, &["log", "--format=%s"]), "Reworded\nfirst");
}

#[cfg(unix)]
#[test]
fn failing_hooks_stop_the_commit_with_their_output() {
    let (_dir, root) = repo();
    let hook = root.join(".git/hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\necho 'lint failed: a.txt'\nexit 1\n").unwrap();
    let mut permissions = fs::metadata(&hook).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    fs::set_permissions(&hook, permissions).unwrap();
    write(&root, "a.txt", "changed\n");
    let cli = cli();
    cli.stage(&root, &paths(&["a.txt"])).unwrap();
    let error = cli
        .commit(&root, &message("Try"), CommitOptions::default())
        .unwrap_err();
    match error {
        GitError::CommandFailed { command, message } => {
            assert_eq!(command, "commit");
            assert!(message.contains("lint failed: a.txt"), "{message}");
        }
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(git(&root, &["log", "--format=%s"]), "first");
}

#[test]
fn conflicted_files_are_reported_as_conflicts() {
    let (_dir, root) = repo();
    git(&root, &["checkout", "-q", "-b", "other"]);
    write(&root, "b.txt", "other\n");
    git(&root, &["commit", "-q", "-am", "other"]);
    git(&root, &["checkout", "-q", "main"]);
    write(&root, "b.txt", "main\n");
    git(&root, &["commit", "-q", "-am", "main"]);
    let status = Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["merge", "-q", "other"])
        .env("GIT_CONFIG_GLOBAL", null_device())
        .output()
        .unwrap();
    assert!(!status.status.success(), "merge conflicts");
    let changes = cli().changes(&root).unwrap();
    assert!(changes.entry("b.txt").unwrap().conflicted);
    assert!(changes.has_conflicts());
}

#[test]
fn recent_messages_are_newest_first_without_merges() {
    let (_dir, root) = repo();
    git(&root, &["checkout", "-q", "-b", "side"]);
    write(&root, "b.txt", "side\n");
    git(
        &root,
        &["commit", "-q", "-am", "Side change\n\nWith a body"],
    );
    git(&root, &["checkout", "-q", "main"]);
    write(&root, "a.txt", "main\n");
    git(&root, &["commit", "-q", "-am", "Main change"]);
    git(
        &root,
        &["merge", "-q", "--no-ff", "-m", "Merge side", "side"],
    );
    let cli = cli();
    assert_eq!(
        cli.recent_messages(&root, 10).unwrap(),
        vec![
            "Main change".to_owned(),
            "Side change\n\nWith a body".to_owned(),
            "first".to_owned(),
        ]
    );
    assert_eq!(cli.recent_messages(&root, 1).unwrap(), vec!["Main change"]);
    assert!(cli.recent_messages(&root, 0).unwrap().is_empty());
}

#[test]
fn listing_has_tracked_and_untracked_files_but_not_ignored_ones() {
    let (_dir, root) = repo();
    write(&root, ".gitignore", "target/\n");
    write(&root, "target/out.bin", "x");
    write(&root, "src/new.rs", "fn a() {}\n");
    fs::remove_file(root.join("b.txt")).unwrap();
    let files = GitCli::new().list_files(&root).unwrap();
    assert_eq!(
        files,
        vec![".gitignore", "a.txt", "b.txt", "src/new.rs"],
        "deleted but tracked files stay listed until the deletion is staged"
    );
}
