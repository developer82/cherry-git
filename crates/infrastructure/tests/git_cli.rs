//! Integration tests for `GitCli` against real repositories created with the
//! installed git in temporary directories.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use cherry_git_application::{
    BranchCheckout, GitError, GitRepository, RemoteLocator, RepositoryInitializer,
};
use cherry_git_domain::{ChangeKind, ChangeTarget, DiffContext, DiffLineKind, Head, UpstreamState};
use cherry_git_infrastructure::GitCli;
use tempfile::TempDir;

/// Runs git in `dir` with a fixed identity and no user/system config;
/// returns trimmed standard output.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "protocol.file.allow=always"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Ann Lee")
        .env("GIT_AUTHOR_EMAIL", "ann@example.com")
        .env("GIT_COMMITTER_NAME", "Ann Lee")
        .env("GIT_COMMITTER_EMAIL", "ann@example.com")
        .env("GIT_AUTHOR_DATE", "2026-01-02T03:04:05")
        .env("GIT_COMMITTER_DATE", "2026-01-02T03:04:05")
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

fn commit_all(dir: &Path, message: &str) -> String {
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
    git(dir, &["rev-parse", "HEAD"])
}

fn init(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
}

/// Canonical form of a temporary directory (macOS `/var` is a symlink, and
/// git reports the resolved path).
fn canonical(dir: &TempDir) -> PathBuf {
    fs::canonicalize(dir.path()).unwrap()
}

/// Repository history:
///
/// ```text
/// *   merge (main)            Merge branch 'feature'
/// |\
/// | * feature (feature)       Add b
/// * | second                  Change a
/// |/
/// * first (tag v1)            Add a
/// ```
///
/// plus one stash, a staged new file `d.txt`, and an untracked `c.txt`.
struct Fixture {
    _dir: TempDir,
    root: PathBuf,
    first: String,
    second: String,
    feature: String,
    merge: String,
}

fn fixture() -> Fixture {
    let dir = TempDir::new().unwrap();
    let root = canonical(&dir);
    init(&root);
    write(&root, "a.txt", "one\n");
    let first = commit_all(&root, "Add a");
    git(&root, &["tag", "-a", "v1", "-m", "Version 1"]);
    git(&root, &["switch", "-q", "-c", "feature"]);
    write(&root, "b.txt", "bee\n");
    let feature = commit_all(&root, "Add b");
    git(&root, &["switch", "-q", "main"]);
    write(&root, "a.txt", "one\ntwo\n");
    let second = commit_all(&root, "Change a");
    git(
        &root,
        &[
            "merge",
            "-q",
            "--no-ff",
            "feature",
            "-m",
            "Merge branch 'feature'",
        ],
    );
    let merge = git(&root, &["rev-parse", "HEAD"]);
    write(&root, "a.txt", "stashed\n");
    git(&root, &["stash", "push", "-q", "-m", "wip"]);
    write(&root, "d.txt", "staged\n");
    git(&root, &["add", "d.txt"]);
    write(&root, "c.txt", "x\ny\nz\n");
    Fixture {
        _dir: dir,
        root,
        first,
        second,
        feature,
        merge,
    }
}

#[test]
fn resolves_root_from_a_subfolder() {
    let fixture = fixture();
    fs::create_dir_all(fixture.root.join("sub")).unwrap();
    let root = GitCli::new()
        .resolve_root(&fixture.root.join("sub"))
        .unwrap();
    assert_eq!(fs::canonicalize(root).unwrap(), fixture.root);
}

#[test]
fn folder_outside_a_repository_is_not_a_repository() {
    let dir = TempDir::new().unwrap();
    // Guard against a temporary directory inside some repository.
    let error = GitCli::new().resolve_root(&canonical(&dir)).unwrap_err();
    assert!(
        matches!(error, GitError::NotARepository(_)),
        "unexpected {error:?}"
    );
}

#[test]
fn snapshot_reads_head_refs_history_and_changes() {
    let fixture = fixture();
    let snapshot = GitCli::new().snapshot(&fixture.root, 100).unwrap();

    assert_eq!(snapshot.head, Head::Branch("main".into()));
    assert_eq!(
        snapshot.head_commit.as_deref(),
        Some(fixture.merge.as_str())
    );
    assert_eq!(snapshot.upstream, None);
    // No remote: nothing to publish to.
    assert_eq!(snapshot.unpublished_commits, None);

    let branches: Vec<_> = snapshot
        .local_branches
        .iter()
        .map(|branch| (branch.name.as_str(), branch.tip.as_str(), branch.upstream))
        .collect();
    assert_eq!(
        branches,
        [
            ("feature", fixture.feature.as_str(), UpstreamState::None),
            ("main", fixture.merge.as_str(), UpstreamState::None),
        ]
    );
    assert!(snapshot.remote_branches.is_empty());
    assert_eq!(snapshot.tags.len(), 1);
    assert_eq!(snapshot.tags[0].name, "v1");
    assert_eq!(
        snapshot.tags[0].target, fixture.first,
        "annotated tag is peeled"
    );

    let ids: Vec<_> = snapshot.commits.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids.len(), 4);
    assert_eq!(ids[0], fixture.merge);
    assert_eq!(ids[3], fixture.first);
    assert!(ids.contains(&fixture.second.as_str()));
    let merge = &snapshot.commits[0];
    assert_eq!(
        merge.parents,
        [fixture.second.clone(), fixture.feature.clone()]
    );
    assert_eq!(merge.author, "Ann Lee");
    assert_eq!(merge.author_email, "ann@example.com");
    assert_eq!(merge.subject, "Merge branch 'feature'");
    assert_eq!(merge.date.len(), "2026-01-02 03:04".len());
    assert!(fixture.merge.starts_with(&merge.short_id));

    assert_eq!(snapshot.stashes.len(), 1);
    assert!(snapshot.stashes[0].message.ends_with("wip"));
    assert_eq!(
        snapshot.stashes[0].id,
        git(&fixture.root, &["rev-parse", "stash@{0}"])
    );
    assert!(snapshot.stashes[0].created.is_some());
    assert_eq!(snapshot.working_tree.changed, 2);
    assert_eq!(snapshot.working_tree.staged, 1);
    assert!(snapshot.worktrees.is_empty());
    assert!(snapshot.submodules.is_empty());
    assert_eq!(snapshot.last_fetch, None);
    assert_eq!(snapshot.remote_url, None);
}

#[test]
fn main_remote_url_prefers_origin() {
    let fixture = fixture();
    let read = || GitCli::new().snapshot(&fixture.root, 1).unwrap().remote_url;
    git(
        &fixture.root,
        &["remote", "add", "upstream", "https://example.com/up.git"],
    );
    assert_eq!(read().as_deref(), Some("https://example.com/up.git"));
    git(
        &fixture.root,
        &["remote", "add", "origin", "git@github.com:o/r.git"],
    );
    assert_eq!(read().as_deref(), Some("git@github.com:o/r.git"));
}

#[test]
fn remote_locator_reads_remotes_urls_and_the_upstream() {
    let fixture = fixture();
    let cli = GitCli::new();
    assert!(cli.remotes(&fixture.root).unwrap().is_empty());
    assert_eq!(cli.head_upstream(&fixture.root).unwrap(), None);
    assert_eq!(cli.remote_url(&fixture.root, "origin").unwrap(), None);

    // A bare clone as remote, so main can track origin/main.
    let bare = TempDir::new().unwrap();
    let bare_root = canonical(&bare);
    git(&bare_root, &["init", "-q", "--bare"]);
    let url = bare_root.to_string_lossy().into_owned();
    git(&fixture.root, &["remote", "add", "origin", &url]);
    git(&fixture.root, &["push", "-q", "-u", "origin", "main"]);
    assert_eq!(cli.remotes(&fixture.root).unwrap(), ["origin"]);
    assert_eq!(
        cli.remote_url(&fixture.root, "origin").unwrap().as_deref(),
        Some(url.as_str())
    );
    assert_eq!(
        cli.head_upstream(&fixture.root).unwrap().as_deref(),
        Some("origin/main")
    );
}

#[test]
fn history_is_limited() {
    let fixture = fixture();
    let snapshot = GitCli::new().snapshot(&fixture.root, 2).unwrap();
    assert_eq!(snapshot.commits.len(), 2);
}

#[test]
fn merge_details_compare_with_first_parent() {
    let fixture = fixture();
    let details = GitCli::new()
        .change_details(&fixture.root, &ChangeTarget::Commit(fixture.merge.clone()))
        .unwrap();
    assert!(details.is_merge());
    assert_eq!(details.subject, "Merge branch 'feature'");
    assert_eq!(details.author, "Ann Lee");
    assert_eq!(details.author_email, "ann@example.com");
    let files: Vec<_> = details
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.kind, f.additions, f.deletions))
        .collect();
    assert_eq!(files, [("b.txt", ChangeKind::Added, 1, 0)]);
}

#[test]
fn commit_details_include_the_message_body() {
    let fixture = fixture();
    let git = GitCli::new();
    write(&fixture.root, "body.txt", "x\n");
    let id = commit_all(
        &fixture.root,
        "Fix ABC-1\n\nFirst line\n  indented line\n\nSee ABC-2\n",
    );
    let details = git
        .change_details(&fixture.root, &ChangeTarget::Commit(id.clone()))
        .unwrap();
    assert_eq!(details.subject, "Fix ABC-1");
    assert_eq!(details.body, "First line\n  indented line\n\nSee ABC-2");
    let compared = git
        .change_details(&fixture.root, &ChangeTarget::Comparison(id))
        .unwrap();
    assert_eq!(compared.body, details.body);
    let one_line = git
        .change_details(&fixture.root, &ChangeTarget::Commit(fixture.first.clone()))
        .unwrap();
    assert_eq!(one_line.body, "");
}

#[test]
fn root_commit_details_list_all_files() {
    let fixture = fixture();
    let target = ChangeTarget::Commit(fixture.first.clone());
    let git = GitCli::new();
    let details = git.change_details(&fixture.root, &target).unwrap();
    assert_eq!(details.parent_count, 0);
    assert_eq!(details.files.len(), 1);
    assert_eq!(details.files[0].kind, ChangeKind::Added);
    let diff = git
        .file_diff(&fixture.root, &target, "a.txt", DiffContext::Changes)
        .unwrap();
    assert_eq!(diff.last().unwrap().text, "one");
    assert_eq!(diff.last().unwrap().kind, DiffLineKind::Added);
}

#[test]
fn full_file_diffs_show_the_whole_file() {
    let fixture = fixture();
    let git = GitCli::new();
    let target = ChangeTarget::Commit(fixture.second.clone());
    let changes = git
        .file_diff(&fixture.root, &target, "a.txt", DiffContext::Changes)
        .unwrap();
    let full = git
        .file_diff(&fixture.root, &target, "a.txt", DiffContext::FullFile)
        .unwrap();
    let count = |lines: &[cherry_git_domain::DiffLine]| {
        lines
            .iter()
            .filter(|line| line.kind != DiffLineKind::Hunk)
            .count()
    };
    assert!(count(&full) >= count(&changes));
    let new_lines: Vec<u32> = full.iter().filter_map(|line| line.new_line).collect();
    assert_eq!(new_lines.first(), Some(&1), "starts at the first line");
    assert!(
        new_lines.windows(2).all(|pair| pair[1] == pair[0] + 1),
        "no lines are left out"
    );
}

#[test]
fn commit_file_diff_has_numbered_lines() {
    let fixture = fixture();
    let diff = GitCli::new()
        .file_diff(
            &fixture.root,
            &ChangeTarget::Commit(fixture.second.clone()),
            "a.txt",
            DiffContext::Changes,
        )
        .unwrap();
    let summary: Vec<_> = diff
        .iter()
        .map(|line| (line.kind, line.old_line, line.new_line, line.text.as_str()))
        .collect();
    assert_eq!(
        summary,
        [
            (DiffLineKind::Hunk, None, None, "@@ -1 +1,2 @@"),
            (DiffLineKind::Context, Some(1), Some(1), "one"),
            (DiffLineKind::Added, None, Some(2), "two"),
        ]
    );
}

#[test]
fn working_tree_details_include_staged_and_untracked_files() {
    let fixture = fixture();
    let git = GitCli::new();
    let details = git
        .change_details(&fixture.root, &ChangeTarget::WorkingTree)
        .unwrap();
    let files: Vec<_> = details
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.kind, f.additions))
        .collect();
    assert_eq!(
        files,
        [
            ("d.txt", ChangeKind::Added, 1),
            ("c.txt", ChangeKind::Added, 3)
        ]
    );
    let staged = git
        .file_diff(
            &fixture.root,
            &ChangeTarget::WorkingTree,
            "d.txt",
            DiffContext::Changes,
        )
        .unwrap();
    assert_eq!(staged.last().unwrap().text, "staged");
    let untracked = git
        .file_diff(
            &fixture.root,
            &ChangeTarget::WorkingTree,
            "c.txt",
            DiffContext::Changes,
        )
        .unwrap();
    assert_eq!(untracked.len(), 4);
    assert_eq!(untracked[3].new_line, Some(3));
}

#[test]
fn comparison_details_compare_the_working_tree_with_a_commit() {
    let fixture = fixture();
    let git = GitCli::new();
    let target = ChangeTarget::Comparison(fixture.first.clone());
    let details = git.change_details(&fixture.root, &target).unwrap();
    assert_eq!(details.target, target);
    assert_eq!(details.subject, "Add a");
    assert_eq!(details.author, "Ann Lee");
    let mut files: Vec<_> = details
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.kind, f.additions, f.deletions))
        .collect();
    files.sort_unstable_by_key(|file| file.0);
    assert_eq!(
        files,
        [
            ("a.txt", ChangeKind::Modified, 1, 0),
            ("b.txt", ChangeKind::Added, 1, 0),
            ("c.txt", ChangeKind::Added, 3, 0),
            ("d.txt", ChangeKind::Added, 1, 0),
        ]
    );
    let changed = git
        .file_diff(&fixture.root, &target, "a.txt", DiffContext::Changes)
        .unwrap();
    assert!(
        changed
            .iter()
            .any(|line| line.kind == DiffLineKind::Added && line.text == "two")
    );
    let untracked = git
        .file_diff(&fixture.root, &target, "c.txt", DiffContext::Changes)
        .unwrap();
    assert_eq!(untracked.len(), 4);
    // Against the checked-out commit, only uncommitted changes remain.
    let head = ChangeTarget::Comparison(fixture.merge.clone());
    let files: Vec<_> = git
        .change_details(&fixture.root, &head)
        .unwrap()
        .files
        .into_iter()
        .map(|f| f.path)
        .collect();
    assert_eq!(files, ["d.txt", "c.txt"]);
}

#[test]
fn stash_details_compare_with_its_base_and_include_untracked_files() {
    let fixture = fixture();
    let root = &fixture.root;
    // Second stash, with the untracked c.txt and the staged d.txt.
    git(root, &["stash", "push", "-q", "-u", "-m", "with untracked"]);
    let id = git(root, &["rev-parse", "stash@{0}"]);
    let target = ChangeTarget::Stash(id.clone());
    let cli = GitCli::new();
    let details = cli.change_details(root, &target).unwrap();
    assert_eq!(details.target, target);
    assert!(details.subject.ends_with("with untracked"));
    assert_eq!(details.parent_count, 3);
    assert!(!details.is_merge());
    let files: Vec<_> = details
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.kind, f.additions))
        .collect();
    assert_eq!(
        files,
        [
            ("d.txt", ChangeKind::Added, 1),
            ("c.txt", ChangeKind::Added, 3)
        ]
    );
    let tracked = cli
        .file_diff(root, &target, "d.txt", DiffContext::Changes)
        .unwrap();
    assert_eq!(tracked.last().unwrap().text, "staged");
    let untracked = cli
        .file_diff(root, &target, "c.txt", DiffContext::Changes)
        .unwrap();
    assert_eq!(untracked.len(), 4);
    assert_eq!(untracked[3].text, "z");
    assert_eq!(untracked[3].new_line, Some(3));

    // The older stash has no untracked files: only its change to a.txt.
    let older = ChangeTarget::Stash(git(root, &["rev-parse", "stash@{1}"]));
    let details = cli.change_details(root, &older).unwrap();
    assert_eq!(details.files.len(), 1);
    assert_eq!(details.files[0].path, "a.txt");
    assert_eq!(details.files[0].kind, ChangeKind::Modified);
    let diff = cli
        .file_diff(root, &older, "a.txt", DiffContext::Changes)
        .unwrap();
    assert!(
        diff.iter()
            .any(|line| line.kind == DiffLineKind::Added && line.text == "stashed")
    );
}

#[test]
fn renamed_file_diff_pairs_old_and_new_paths() {
    let dir = TempDir::new().unwrap();
    let root = canonical(&dir);
    init(&root);
    write(&root, "old.txt", "a\nb\nc\nd\ne\n");
    commit_all(&root, "Add");
    git(&root, &["mv", "old.txt", "new.txt"]);
    write(&root, "new.txt", "a\nb\nc\nd\nE\n");
    let rename = commit_all(&root, "Rename");
    let git_cli = GitCli::new();
    let target = ChangeTarget::Commit(rename);
    let details = git_cli.change_details(&root, &target).unwrap();
    assert_eq!(details.files.len(), 1);
    assert_eq!(details.files[0].kind, ChangeKind::Renamed);
    assert_eq!(details.files[0].old_path.as_deref(), Some("old.txt"));
    let diff = git_cli
        .file_diff(&root, &target, "new.txt", DiffContext::Changes)
        .unwrap();
    let changed: Vec<_> = diff
        .iter()
        .filter(|line| matches!(line.kind, DiffLineKind::Added | DiffLineKind::Deleted))
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(changed, ["e", "E"]);
}

#[test]
fn new_repository_is_unborn_without_history() {
    let dir = TempDir::new().unwrap();
    let root = canonical(&dir);
    init(&root);
    write(&root, "staged.txt", "s\n");
    git(&root, &["add", "staged.txt"]);
    let git_cli = GitCli::new();
    let snapshot = git_cli.snapshot(&root, 10).unwrap();
    assert_eq!(snapshot.head, Head::Unborn("main".into()));
    assert!(snapshot.commits.is_empty());
    assert_eq!(snapshot.working_tree.staged, 1);
    let details = git_cli
        .change_details(&root, &ChangeTarget::WorkingTree)
        .unwrap();
    assert_eq!(details.files[0].path, "staged.txt");
    let diff = git_cli
        .file_diff(
            &root,
            &ChangeTarget::WorkingTree,
            "staged.txt",
            DiffContext::Changes,
        )
        .unwrap();
    assert_eq!(diff.last().unwrap().text, "s");
}

#[test]
fn current_branch_is_none_when_detached() {
    let fixture = fixture();
    let git_cli = GitCli::new();
    assert_eq!(
        git_cli.current_branch(&fixture.root).unwrap().as_deref(),
        Some("main")
    );
    git(&fixture.root, &["switch", "-q", "--detach", &fixture.first]);
    assert_eq!(git_cli.current_branch(&fixture.root).unwrap(), None);
    let snapshot = git_cli.snapshot(&fixture.root, 10).unwrap();
    assert_eq!(snapshot.head, Head::Detached(fixture.first.clone()));
}

#[test]
fn current_branch_outside_a_repository_fails() {
    let dir = TempDir::new().unwrap();
    assert!(GitCli::new().current_branch(&canonical(&dir)).is_err());
}

#[test]
fn last_commit_time_is_the_checked_out_commits_time() {
    let fixture = fixture();
    let time = GitCli::new()
        .last_commit_time(&fixture.root)
        .unwrap()
        .expect("a commit time");
    let seconds: u64 = git(&fixture.root, &["log", "-1", "--format=%ct"])
        .trim()
        .parse()
        .unwrap();
    assert_eq!(
        time,
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds)
    );
}

#[test]
fn last_commit_time_is_none_without_commits_and_fails_outside_a_repository() {
    let dir = TempDir::new().unwrap();
    let root = canonical(&dir);
    assert!(GitCli::new().last_commit_time(&root).is_err());
    assert!(
        GitCli::new()
            .last_commit_time(&root.join("missing"))
            .is_err()
    );
    init(&root);
    assert_eq!(GitCli::new().last_commit_time(&root).unwrap(), None);
}

#[test]
fn upstream_worktree_and_submodule_are_listed() {
    let upstream_dir = TempDir::new().unwrap();
    let upstream = canonical(&upstream_dir);
    init(&upstream);
    write(&upstream, "u.txt", "u\n");
    commit_all(&upstream, "Upstream");

    let parent = TempDir::new().unwrap();
    let clone = canonical(&parent).join("clone");
    git(
        &canonical(&parent),
        &["clone", "-q", upstream.to_str().unwrap(), "clone"],
    );
    git(&clone, &["fetch", "-q"]);
    write(&clone, "local.txt", "l\n");
    commit_all(&clone, "Local");
    git(
        &clone,
        &[
            "submodule",
            "add",
            "-q",
            upstream.to_str().unwrap(),
            "vendor/up",
        ],
    );
    commit_all(&clone, "Add submodule");
    let worktree = canonical(&parent).join("hotfix");
    git(
        &clone,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "hotfix",
            worktree.to_str().unwrap(),
        ],
    );

    let snapshot = GitCli::new().snapshot(&clone, 50).unwrap();
    assert_eq!(snapshot.upstream.map(|ab| ab.ahead), Some(2));
    assert_eq!(snapshot.unpublished_commits, None);
    assert_eq!(snapshot.remote_branches.len(), 1);
    assert_eq!(snapshot.remote_branches[0].name, "origin/main");
    assert!(snapshot.last_fetch.is_some(), "fetch writes FETCH_HEAD");
    let main = snapshot
        .local_branches
        .iter()
        .find(|branch| branch.name == "main")
        .unwrap();
    assert!(matches!(main.upstream, UpstreamState::Tracking(ab) if ab.ahead == 2));
    assert_eq!(snapshot.submodules.len(), 1);
    assert_eq!(snapshot.submodules[0].path, "vendor/up");
    assert_eq!(snapshot.submodules[0].commit.len(), 40);
    assert_eq!(snapshot.worktrees.len(), 1);
    assert_eq!(snapshot.worktrees[0].branch.as_deref(), Some("hotfix"));
}

#[test]
fn user_name_comes_from_the_git_configuration() {
    let dir = TempDir::new().unwrap();
    init(dir.path());
    git(dir.path(), &["config", "user.name", "Ada Lovelace"]);
    let name = GitCli::new().user_name_in(dir.path()).unwrap();
    assert_eq!(name.as_deref(), Some("Ada Lovelace"));
}

#[test]
fn user_name_lookup_reports_a_missing_git() {
    let error = GitCli::with_program("cherry-git-no-such-git-binary")
        .configured_user_name()
        .unwrap_err();
    assert!(matches!(error, GitError::GitNotFound));
}

// ── Branch checkout ──────────────────────────────────────────────────────

/// Repository on `main` with `shared.txt` and a branch `dev` that changes
/// `shared.txt` and adds `dev.txt`. The identity is set locally so `GitCli`
/// (which uses the user's configuration) can stash.
fn branches_fixture() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let root = canonical(&dir);
    init(&root);
    git(&root, &["config", "user.name", "Ann Lee"]);
    git(&root, &["config", "user.email", "ann@example.com"]);
    write(&root, "shared.txt", "one\n");
    write(&root, "notes.txt", "notes\n");
    commit_all(&root, "first");
    git(&root, &["switch", "-q", "-c", "dev"]);
    write(&root, "shared.txt", "two\n");
    write(&root, "dev.txt", "dev\n");
    commit_all(&root, "dev work");
    git(&root, &["switch", "-q", "main"]);
    (dir, root)
}

#[test]
fn switches_to_a_local_branch() {
    let (_dir, root) = branches_fixture();
    let cli = GitCli::new();
    assert!(cli.changed_paths(&root).unwrap().is_empty());
    cli.switch_to(&root, "dev").unwrap();
    assert_eq!(cli.current_branch(&root).unwrap().as_deref(), Some("dev"));
}

#[test]
fn changes_touching_the_target_are_found() {
    let (_dir, root) = branches_fixture();
    let cli = GitCli::new();
    write(&root, "shared.txt", "local edit\n");
    write(&root, "notes.txt", "more notes\n");
    write(&root, "new.txt", "untracked\n");
    assert_eq!(
        cli.changed_paths(&root).unwrap(),
        vec!["new.txt", "notes.txt", "shared.txt"]
    );
    let mut differing = cli
        .paths_differing_from_head(&root, "refs/heads/dev")
        .unwrap();
    differing.sort();
    assert_eq!(differing, vec!["dev.txt", "shared.txt"]);
    // git refuses the plain switch: the conflicting edit would be lost.
    let error = cli.switch_to(&root, "dev").unwrap_err();
    assert!(matches!(error, GitError::CommandFailed { .. }));
    assert_eq!(cli.current_branch(&root).unwrap().as_deref(), Some("main"));
}

#[test]
fn unrelated_changes_are_carried_over() {
    let (_dir, root) = branches_fixture();
    let cli = GitCli::new();
    write(&root, "notes.txt", "more notes\n");
    cli.switch_to(&root, "dev").unwrap();
    assert_eq!(cli.current_branch(&root).unwrap().as_deref(), Some("dev"));
    assert_eq!(cli.changed_paths(&root).unwrap(), vec!["notes.txt"]);
}

#[test]
fn stashing_clears_all_changes_and_allows_the_switch() {
    let (_dir, root) = branches_fixture();
    let cli = GitCli::new();
    write(&root, "shared.txt", "local edit\n");
    write(&root, "new.txt", "untracked\n");
    cli.stash_all(&root, "Before switching to dev").unwrap();
    assert!(cli.changed_paths(&root).unwrap().is_empty());
    cli.switch_to(&root, "dev").unwrap();
    let stashes = git(&root, &["stash", "list", "--format=%s"]);
    assert!(stashes.contains("Before switching to dev"), "{stashes}");
}

#[test]
fn checks_out_a_commit_detached() {
    let (_dir, root) = branches_fixture();
    let cli = GitCli::new();
    let commit = git(&root, &["rev-parse", "dev"]);
    write(&root, "notes.txt", "more notes\n");
    let differing = cli.paths_differing_from_head(&root, &commit).unwrap();
    assert!(
        !differing.contains(&"notes.txt".to_owned()),
        "{differing:?}"
    );
    cli.detach_at(&root, &commit).unwrap();
    assert_eq!(cli.current_branch(&root).unwrap(), None);
    assert_eq!(git(&root, &["rev-parse", "HEAD"]), commit);
    assert_eq!(cli.changed_paths(&root).unwrap(), vec!["notes.txt"]);
}

#[test]
fn unknown_commit_is_not_checked_out() {
    let (_dir, root) = branches_fixture();
    let cli = GitCli::new();
    let error = cli
        .detach_at(&root, "0000000000000000000000000000000000000000")
        .unwrap_err();
    assert!(matches!(error, GitError::CommandFailed { .. }));
    assert_eq!(cli.current_branch(&root).unwrap().as_deref(), Some("main"));
}

#[test]
fn remote_branch_gets_a_tracking_local_branch() {
    let (_origin_dir, origin) = branches_fixture();
    let clone_dir = TempDir::new().unwrap();
    let clone = canonical(&clone_dir).join("clone");
    git(
        &canonical(&clone_dir),
        &["clone", "-q", origin.to_str().unwrap(), "clone"],
    );
    let cli = GitCli::new();
    cli.create_tracking(&clone, "origin/dev", "dev").unwrap();
    assert_eq!(cli.current_branch(&clone).unwrap().as_deref(), Some("dev"));
    assert_eq!(
        git(&clone, &["rev-parse", "--abbrev-ref", "dev@{upstream}"]),
        "origin/dev"
    );
}

#[test]
fn unborn_head_compares_with_every_target_file() {
    let dir = TempDir::new().unwrap();
    let root = canonical(&dir);
    init(&root);
    write(&root, "a.txt", "a\n");
    commit_all(&root, "first");
    git(&root, &["switch", "-q", "--orphan", "empty"]);
    let cli = GitCli::new();
    assert_eq!(
        cli.paths_differing_from_head(&root, "refs/heads/main")
            .unwrap(),
        vec!["a.txt"]
    );
}

#[test]
fn branch_without_upstream_counts_commits_no_remote_has() {
    let fixture = fixture();
    let all_commits: u32 = git(&fixture.root, &["rev-list", "--count", "HEAD"])
        .trim()
        .parse()
        .unwrap();
    let remote = TempDir::new().unwrap();
    git(&canonical(&remote), &["init", "-q", "--bare"]);
    git(
        &fixture.root,
        &[
            "remote",
            "add",
            "origin",
            canonical(&remote).to_str().unwrap(),
        ],
    );

    // A just-added remote has no branches yet: the whole branch is new.
    let snapshot = GitCli::new().snapshot(&fixture.root, 100).unwrap();
    assert_eq!(snapshot.upstream, None);
    assert_eq!(snapshot.unpublished_commits, Some(all_commits));

    // Commits already on a remote-tracking branch are not counted.
    git(&fixture.root, &["push", "-q", "origin", "feature"]);
    let feature_commits: u32 = git(&fixture.root, &["rev-list", "--count", "feature"])
        .trim()
        .parse()
        .unwrap();
    let snapshot = GitCli::new().snapshot(&fixture.root, 100).unwrap();
    assert_eq!(
        snapshot.unpublished_commits,
        Some(all_commits - feature_commits)
    );
    let mut unpushed = snapshot.unpushed_commit_ids.clone();
    unpushed.sort();
    let mut expected = vec![fixture.merge.clone(), fixture.second.clone()];
    expected.sort();
    assert_eq!(unpushed, expected);

    // Once the branch tracks an upstream, its ahead count is used instead.
    git(&fixture.root, &["push", "-q", "-u", "origin", "main"]);
    let snapshot = GitCli::new().snapshot(&fixture.root, 100).unwrap();
    assert_eq!(snapshot.upstream.map(|ab| ab.ahead), Some(0));
    assert_eq!(snapshot.unpublished_commits, None);
    assert!(snapshot.unpushed_commit_ids.is_empty());

    // Commits ahead of the upstream are the ones to push.
    write(&fixture.root, "e.txt", "new\n");
    let ahead = commit_all(&fixture.root, "Add e");
    let snapshot = GitCli::new().snapshot(&fixture.root, 100).unwrap();
    assert_eq!(snapshot.upstream.map(|ab| ab.ahead), Some(1));
    assert_eq!(snapshot.unpushed_commit_ids, vec![ahead]);
}

#[test]
fn unpushed_commit_ids_are_capped_and_empty_without_a_remote() {
    let fixture = fixture();
    let snapshot = GitCli::new().snapshot(&fixture.root, 100).unwrap();
    assert!(snapshot.unpushed_commit_ids.is_empty());

    let remote = TempDir::new().unwrap();
    git(&canonical(&remote), &["init", "-q", "--bare"]);
    git(
        &fixture.root,
        &[
            "remote",
            "add",
            "origin",
            canonical(&remote).to_str().unwrap(),
        ],
    );
    let snapshot = GitCli::new().snapshot(&fixture.root, 2).unwrap();
    assert_eq!(snapshot.unpushed_commit_ids.len(), 2);
    assert_eq!(snapshot.unpushed_commit_ids[0], fixture.merge);

    // A detached HEAD pushes nothing.
    git(&fixture.root, &["switch", "-q", "--detach", &fixture.first]);
    let snapshot = GitCli::new().snapshot(&fixture.root, 100).unwrap();
    assert!(snapshot.unpushed_commit_ids.is_empty());
}

#[test]
fn initialize_repository_creates_an_empty_repository_that_opens() {
    let dir = TempDir::new().unwrap();
    let root = canonical(&dir);
    write(&root, "notes.txt", "keep me\n");
    let git_cli = GitCli::new();
    git_cli.initialize_repository(&root).unwrap();
    assert_eq!(git_cli.resolve_root(&root).unwrap(), root);
    let snapshot = git_cli.snapshot(&root, 10).unwrap();
    assert!(matches!(snapshot.head, Head::Unborn(_)));
    assert!(snapshot.commits.is_empty());
    assert_eq!(read_file(&root, "notes.txt"), "keep me\n");
}

#[test]
fn initialize_repository_keeps_an_existing_history() {
    let dir = TempDir::new().unwrap();
    let root = canonical(&dir);
    init(&root);
    write(&root, "a.txt", "a\n");
    let head = commit_all(&root, "first");
    GitCli::new().initialize_repository(&root).unwrap();
    assert_eq!(git(&root, &["rev-parse", "HEAD"]), head);
}

#[test]
fn initialize_repository_in_a_missing_folder_fails() {
    let dir = TempDir::new().unwrap();
    let missing = dir.path().join("missing");
    let result = GitCli::new().initialize_repository(&missing);
    assert!(matches!(result, Err(GitError::MissingDirectory(path)) if path == missing));
    assert!(!missing.exists());
}

fn read_file(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap()
}

#[test]
fn file_at_head_reads_the_committed_version() {
    let dir = TempDir::new().unwrap();
    let root = canonical(&dir);
    init(&root);
    let git = GitCli::new();
    write(&root, "src/a.txt", "one\n");
    // No commits yet: nothing is in HEAD.
    assert_eq!(git.file_at_head(&root, "src/a.txt").unwrap(), None);

    commit_all(&root, "Add a");
    write(&root, "src/a.txt", "one\ntwo\n");
    write(&root, "new file.txt", "new\n");
    assert_eq!(
        git.file_at_head(&root, "src/a.txt").unwrap().as_deref(),
        Some(&b"one\n"[..])
    );
    // Untracked and missing files are not in HEAD.
    assert_eq!(git.file_at_head(&root, "new file.txt").unwrap(), None);
    assert_eq!(git.file_at_head(&root, "gone.txt").unwrap(), None);
}

#[test]
fn file_at_head_is_relative_to_the_given_directory() {
    let dir = TempDir::new().unwrap();
    let root = canonical(&dir);
    init(&root);
    write(&root, "sub/b.txt", "bee\n");
    commit_all(&root, "Add b");
    let git = GitCli::new();
    assert_eq!(
        git.file_at_head(&root.join("sub"), "b.txt")
            .unwrap()
            .as_deref(),
        Some(&b"bee\n"[..])
    );
}

#[test]
fn file_at_head_is_none_outside_a_repository() {
    let dir = TempDir::new().unwrap();
    let git = GitCli::new();
    // `rev-parse` fails quietly, so a folder that is not a repository reads
    // as "not in HEAD" rather than an error.
    assert_eq!(git.file_at_head(dir.path(), "a.txt").unwrap(), None);
}

/// A file created, edited, renamed, and edited again; plus a folder.
struct RenameFixture {
    _dir: TempDir,
    root: PathBuf,
    added: String,
    edited: String,
    renamed: String,
    last: String,
}

fn rename_fixture() -> RenameFixture {
    let dir = TempDir::new().unwrap();
    let root = canonical(&dir);
    init(&root);
    write(
        &root,
        "src/old name.rs",
        "one\ntwo\nthree\nfour\nfive\nsix\n",
    );
    write(&root, "docs/a.md", "a\n");
    let added = commit_all(&root, "Add");
    write(
        &root,
        "src/old name.rs",
        "one\ntwo\nthree\nfour\nfive\nsix\nseven\n",
    );
    let edited = commit_all(&root, "Edit");
    git(&root, &["mv", "src/old name.rs", "src/new*name.rs"]);
    let renamed = commit_all(&root, "Rename");
    write(
        &root,
        "src/new*name.rs",
        "ONE\ntwo\nthree\nfour\nfive\nsix\nseven\n",
    );
    write(&root, "docs/b.md", "b\nb\n");
    let last = commit_all(&root, "Shout");
    git(&root, &["tag", "v1", &edited]);
    RenameFixture {
        _dir: dir,
        root,
        added,
        edited,
        renamed,
        last,
    }
}

#[test]
fn file_history_follows_renames() {
    use cherry_git_application::{CancellationToken, FileHistorySource};
    let fixture = rename_fixture();
    let cli = GitCli::new();
    let cancel = CancellationToken::new();
    let history = cli
        .file_history(&fixture.root, "src/new*name.rs", false, 0, 10, &cancel)
        .unwrap();
    let ids: Vec<&str> = history.iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            fixture.last.as_str(),
            fixture.renamed.as_str(),
            fixture.edited.as_str(),
            fixture.added.as_str()
        ]
    );
    assert_eq!(history[0].path, "src/new*name.rs");
    assert_eq!((history[0].additions, history[0].deletions), (1, 1));
    assert_eq!(history[1].change, ChangeKind::Renamed);
    assert_eq!(history[1].old_path.as_deref(), Some("src/old name.rs"));
    assert_eq!(history[2].path, "src/old name.rs");
    assert_eq!(history[3].change, ChangeKind::Added);
    assert_eq!(history[3].author.name, "Ann Lee");
    assert_eq!(history[0].subject, "Shout");

    let page = cli
        .file_history(&fixture.root, "src/new*name.rs", false, 1, 2, &cancel)
        .unwrap();
    assert_eq!(page.len(), 2);
    assert_eq!(page[0].id, fixture.renamed);
    // The pattern characters are read literally: no other file matches.
    let none = cli
        .file_history(&fixture.root, "src/*", false, 0, 10, &cancel)
        .unwrap();
    assert!(none.is_empty());
}

#[test]
fn folder_history_lists_commits_touching_anything_inside() {
    use cherry_git_application::{CancellationToken, FileHistorySource};
    let fixture = rename_fixture();
    let history = GitCli::new()
        .file_history(
            &fixture.root,
            "docs",
            true,
            0,
            10,
            &CancellationToken::new(),
        )
        .unwrap();
    let ids: Vec<&str> = history.iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(ids, [fixture.last.as_str(), fixture.added.as_str()]);
    assert_eq!(history[0].path, "docs");
    assert_eq!(history[0].additions, 2);
}

#[test]
fn file_versions_are_read_from_commits_branches_and_tags() {
    use cherry_git_application::FileHistorySource;
    let fixture = rename_fixture();
    let cli = GitCli::new();
    let tagged = cli.file_at(&fixture.root, "v1", "src/old name.rs").unwrap();
    assert_eq!(
        tagged.as_deref(),
        Some(b"one\ntwo\nthree\nfour\nfive\nsix\nseven\n".as_slice())
    );
    // The tag has no file under the later name.
    assert_eq!(
        cli.file_at(&fixture.root, "v1", "src/new*name.rs").unwrap(),
        None
    );
    assert!(
        cli.file_at(&fixture.root, "main", "src/new*name.rs")
            .unwrap()
            .is_some()
    );
    assert!(cli.file_at(&fixture.root, "no-such-branch", "a").is_err());
    assert!(cli.file_at(&fixture.root, "--all", "a").is_err());
}

#[test]
fn blame_names_the_commit_of_each_line() {
    use cherry_git_application::{CancellationToken, FileHistorySource};
    let fixture = rename_fixture();
    let cli = GitCli::new();
    let cancel = CancellationToken::new();
    let lines = cli
        .blame(
            &fixture.root,
            Some(&fixture.last),
            "src/new*name.rs",
            &cancel,
        )
        .unwrap();
    assert_eq!(lines.len(), 7);
    assert_eq!(lines[0].text, "ONE");
    assert_eq!(lines[0].commit_id.as_deref(), Some(fixture.last.as_str()));
    assert_eq!(lines[0].summary, "Shout");
    assert_eq!(lines[1].commit_id.as_deref(), Some(fixture.added.as_str()));
    assert_eq!(lines[6].commit_id.as_deref(), Some(fixture.edited.as_str()));
    assert_eq!(lines[6].line, 7);

    write(
        &fixture.root,
        "src/new*name.rs",
        "ONE\ntwo\nthree\nfour\nfive\nsix\nseven\neight\n",
    );
    let working = cli
        .blame(&fixture.root, None, "src/new*name.rs", &cancel)
        .unwrap();
    assert_eq!(working.len(), 8);
    assert_eq!(working[7].commit_id, None);
    assert!(
        cli.blame(&fixture.root, Some("-L1"), "src/new*name.rs", &cancel)
            .is_err()
    );
}
