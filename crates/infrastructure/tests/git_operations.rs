//! Integration tests for `GitCli`'s repository-changing operations (fetch,
//! pull, push, branches, merge, rebase, stash, conflicts) against real
//! repositories and a local bare remote in temporary directories.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use cherry_git_application::{
    BackgroundFetch, BranchDeletion, CancellationToken, ConflictResolution, DeleteBranch,
    DeleteRemoteBranch, DiffSides, Fetch, GitError, GitRepository, IntegrationResult,
    PrepareBranchDeletion, PreparePush, Pull, PullOutcome, Push, PushDestination, PushOutcome,
    RemoteSync, RepositoryCloner, RepositoryOperations,
};
use cherry_git_domain::{
    ArchiveFormat, BranchName, ConflictDocument, ConflictKind, ConflictSide, HunkChoice,
    InProgressOperation, MergeMode, PullStrategy, RemoteName, RemoteUrl, ResetMode, TagName,
};
use cherry_git_infrastructure::GitCli;
use std::sync::Arc;
use tempfile::TempDir;

/// Settings that make test repositories independent of the user's own git
/// configuration where it matters (identity, signing, hooks, pull and
/// conflict style).
const LOCAL_CONFIG: &[(&str, &str)] = &[
    ("user.name", "Ann Lee"),
    ("user.email", "ann@example.com"),
    ("commit.gpgsign", "false"),
    ("tag.gpgsign", "false"),
    ("core.hooksPath", "no-hooks"),
    ("merge.conflictStyle", "merge"),
    ("pull.rebase", "false"),
    ("rebase.autoStash", "false"),
    ("merge.autoStash", "false"),
    ("core.autocrlf", "false"),
];

/// Runs git in `dir` without user/system config; returns trimmed output.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", null_device())
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Ann Lee")
        .env("GIT_AUTHOR_EMAIL", "ann@example.com")
        .env("GIT_COMMITTER_NAME", "Ann Lee")
        .env("GIT_COMMITTER_EMAIL", "ann@example.com")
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
    fs::write(dir.join(name), content).unwrap();
}

fn read(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap()
}

fn commit(dir: &Path, name: &str, content: &str, message: &str) {
    write(dir, name, content);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", message]);
}

fn head(dir: &Path) -> String {
    git(dir, &["rev-parse", "HEAD"])
}

fn configure(dir: &Path) {
    for (key, value) in LOCAL_CONFIG {
        git(dir, &["config", key, value]);
    }
}

/// A bare remote and two clones of it (`a`, the one under test, and `b`,
/// another user), on `main` with one commit adding `a.txt`.
struct Remote {
    _dir: TempDir,
    bare: PathBuf,
    a: PathBuf,
    b: PathBuf,
}

fn remote() -> Remote {
    let dir = TempDir::new().unwrap();
    let base = fs::canonicalize(dir.path()).unwrap();
    let bare = base.join("remote.git");
    let seed = base.join("seed");
    fs::create_dir_all(&seed).unwrap();
    git(&base, &["init", "-q", "--bare", "-b", "main", "remote.git"]);
    git(&seed, &["init", "-q", "-b", "main"]);
    configure(&seed);
    commit(&seed, "a.txt", "one\ntwo\nthree\n", "first");
    git(&seed, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&seed, &["push", "-q", "-u", "origin", "main"]);
    let clone = |name: &str| {
        git(&base, &["clone", "-q", bare.to_str().unwrap(), name]);
        let path = base.join(name);
        configure(&path);
        path
    };
    let a = clone("a");
    let b = clone("b");
    Remote {
        _dir: dir,
        bare,
        a,
        b,
    }
}

/// A repository without remote on `main` (`a.txt`) with branch `feature`
/// changing `a.txt` differently from a later `main` commit.
fn diverged() -> (TempDir, PathBuf) {
    let dir = TempDir::new().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    configure(&root);
    commit(&root, "a.txt", "one\ntwo\nthree\n", "first");
    git(&root, &["switch", "-q", "-c", "feature"]);
    commit(&root, "a.txt", "one\nFEATURE\nthree\n", "feature change");
    git(&root, &["switch", "-q", "main"]);
    commit(&root, "a.txt", "one\nMAIN\nthree\n", "main change");
    (dir, root)
}

fn token() -> CancellationToken {
    CancellationToken::new()
}

fn cli() -> Arc<GitCli> {
    Arc::new(GitCli::new())
}

// ── fetch, pull, push ──

#[test]
fn fetch_brings_new_branches_and_prunes_deleted_ones() {
    let remote = remote();
    git(
        &remote.b,
        &["push", "-q", "origin", "main:refs/heads/topic"],
    );
    Fetch::new(cli()).execute(&remote.a, &token()).unwrap();
    assert!(git(&remote.a, &["branch", "-r"]).contains("origin/topic"));
    git(&remote.b, &["push", "-q", "origin", "--delete", "topic"]);
    Fetch::new(cli()).execute(&remote.a, &token()).unwrap();
    assert!(!git(&remote.a, &["branch", "-r"]).contains("origin/topic"));
}

#[test]
fn fetch_from_a_missing_remote_fails() {
    let remote = remote();
    fs::remove_dir_all(&remote.bare).unwrap();
    let error = cli().fetch_all(&remote.a, &token()).unwrap_err();
    assert!(matches!(error, GitError::CommandFailed { .. }), "{error:?}");
}

#[test]
fn background_fetch_updates_remote_branches_and_upstream_counts() {
    let remote = remote();
    commit(&remote.b, "b.txt", "b\n", "from b");
    git(&remote.b, &["push", "-q"]);
    BackgroundFetch::new(cli())
        .execute(&remote.a, &token())
        .unwrap();
    let status = git(&remote.a, &["status", "--porcelain=v2", "--branch"]);
    assert!(status.contains("# branch.ab +0 -1"), "{status}");
}

#[test]
fn background_fetch_from_a_missing_remote_fails() {
    let remote = remote();
    fs::remove_dir_all(&remote.bare).unwrap();
    let error = cli().fetch_all_unattended(&remote.a, &token()).unwrap_err();
    assert!(matches!(error, GitError::CommandFailed { .. }), "{error:?}");
}

#[test]
fn pull_fast_forwards_then_is_up_to_date() {
    let remote = remote();
    commit(&remote.b, "b.txt", "b\n", "from b");
    git(&remote.b, &["push", "-q"]);
    let pull = Pull::new(cli());
    let strategy = Some(PullStrategy::FastForwardOnly);
    assert_eq!(
        pull.execute(&remote.a, strategy, false, &token()).unwrap(),
        PullOutcome::Updated
    );
    assert_eq!(head(&remote.a), head(&remote.b));
    assert_eq!(
        pull.execute(&remote.a, strategy, false, &token()).unwrap(),
        PullOutcome::UpToDate
    );
}

#[test]
fn diverged_pull_is_reported_then_merges_on_request() {
    let remote = remote();
    commit(&remote.b, "b.txt", "b\n", "from b");
    git(&remote.b, &["push", "-q"]);
    commit(&remote.a, "c.txt", "c\n", "from a");
    let pull = Pull::new(cli());
    let outcome = pull
        .execute(
            &remote.a,
            Some(PullStrategy::FastForwardOnly),
            false,
            &token(),
        )
        .unwrap();
    assert_eq!(outcome, PullOutcome::Diverged);
    let outcome = pull
        .execute(&remote.a, Some(PullStrategy::Merge), false, &token())
        .unwrap();
    assert_eq!(outcome, PullOutcome::Updated);
    assert_eq!(git(&remote.a, &["rev-list", "--count", "HEAD^@"]), "3");
}

#[test]
fn pull_with_rebase_keeps_history_linear() {
    let remote = remote();
    commit(&remote.b, "b.txt", "b\n", "from b");
    git(&remote.b, &["push", "-q"]);
    commit(&remote.a, "c.txt", "c\n", "from a");
    let outcome = Pull::new(cli())
        .execute(&remote.a, Some(PullStrategy::Rebase), false, &token())
        .unwrap();
    assert_eq!(outcome, PullOutcome::Updated);
    assert_eq!(
        git(&remote.a, &["rev-list", "--merges", "--count", "HEAD"]),
        "0"
    );
    assert_eq!(git(&remote.a, &["rev-parse", "HEAD~1"]), head(&remote.b));
}

#[test]
fn conflicting_pull_stops_in_a_merge_that_can_be_aborted() {
    let remote = remote();
    commit(&remote.b, "a.txt", "one\nB\nthree\n", "b edit");
    git(&remote.b, &["push", "-q"]);
    commit(&remote.a, "a.txt", "one\nA\nthree\n", "a edit");
    let before = head(&remote.a);
    let git_cli = cli();
    let outcome = Pull::new(git_cli.clone())
        .execute(&remote.a, Some(PullStrategy::Merge), false, &token())
        .unwrap();
    assert_eq!(outcome, PullOutcome::Conflicts);
    assert_eq!(
        git_cli.in_progress(&remote.a).unwrap(),
        Some(InProgressOperation::Merge)
    );
    let snapshot = git_cli.snapshot(&remote.a, 10).unwrap();
    assert_eq!(snapshot.operation, Some(InProgressOperation::Merge));
    assert_eq!(snapshot.working_tree.conflicted, 1);
    assert_eq!(snapshot.remotes, ["origin"]);
    git_cli
        .abort_operation(&remote.a, &InProgressOperation::Merge)
        .unwrap();
    assert_eq!(head(&remote.a), before);
    assert_eq!(git_cli.in_progress(&remote.a).unwrap(), None);
}

#[test]
fn pull_config_reads_local_settings() {
    let remote = remote();
    let config = cli().pull_config(&remote.a).unwrap();
    assert_eq!(config.rebase.as_deref(), Some("false"));
    git(&remote.a, &["config", "pull.ff", "only"]);
    assert_eq!(
        cli()
            .pull_config(&remote.a)
            .unwrap()
            .fast_forward
            .as_deref(),
        Some("only")
    );
}

#[test]
fn first_push_sets_the_upstream() {
    let remote = remote();
    git(&remote.a, &["switch", "-q", "-c", "feature"]);
    commit(&remote.a, "f.txt", "f\n", "feature");
    let outcome = Push::new(cli())
        .execute(&remote.a, "feature", false, &token())
        .unwrap();
    let PushOutcome::Pushed(destination) = outcome else {
        panic!("not pushed: {outcome:?}");
    };
    assert!(destination.set_upstream);
    assert_eq!(destination.remote, "origin");
    assert_eq!(
        git(&remote.a, &["config", "branch.feature.merge"]),
        "refs/heads/feature"
    );
    assert_eq!(
        git(&remote.bare, &["rev-parse", "refs/heads/feature"]),
        head(&remote.a)
    );
}

/// Where `branch` of `origin` is, as a push destination.
fn on_origin(branch: &str, set_upstream: bool) -> PushDestination {
    PushDestination {
        remote: "origin".into(),
        branch: branch.into(),
        set_upstream,
    }
}

#[test]
fn push_to_a_new_remote_branch_tracks_it_only_when_asked() {
    let remote = remote();
    commit(&remote.a, "c.txt", "c\n", "more");
    let push = Push::new(cli());
    push.execute_to(
        &remote.a,
        "main",
        on_origin("release/1.2", false),
        false,
        &token(),
    )
    .unwrap();
    assert_eq!(
        git(&remote.bare, &["rev-parse", "refs/heads/release/1.2"]),
        head(&remote.a)
    );
    let upstream = |root: &Path| {
        PreparePush::new(cli())
            .execute(root, "main")
            .unwrap()
            .upstream
            .unwrap()
            .display_name()
    };
    assert_eq!(upstream(&remote.a), "origin/main");
    push.execute_to(
        &remote.a,
        "main",
        on_origin("release/1.3", true),
        false,
        &token(),
    )
    .unwrap();
    assert_eq!(upstream(&remote.a), "origin/release/1.3");
}

#[test]
fn push_sends_the_named_branch_even_when_another_is_checked_out() {
    let remote = remote();
    git(&remote.a, &["switch", "-q", "-c", "feature"]);
    commit(&remote.a, "f.txt", "f\n", "feature");
    let feature = head(&remote.a);
    git(&remote.a, &["switch", "-q", "main"]);
    Push::new(cli())
        .execute_to(
            &remote.a,
            "feature",
            on_origin("shared", true),
            false,
            &token(),
        )
        .unwrap();
    assert_eq!(
        git(&remote.bare, &["rev-parse", "refs/heads/shared"]),
        feature
    );
    assert_eq!(
        git(&remote.a, &["config", "branch.feature.merge"]),
        "refs/heads/shared"
    );
}

// ── deleting branches ──

#[test]
fn merged_branches_are_deleted_and_unmerged_ones_need_force() {
    let (_dir, root) = diverged();
    git(&root, &["branch", "merged"]);
    let delete = DeleteBranch::new(cli());
    let merged = BranchName::parse("merged").unwrap();
    assert_eq!(
        delete.execute(&root, &merged, false).unwrap(),
        BranchDeletion::Deleted
    );
    let feature = BranchName::parse("feature").unwrap();
    assert_eq!(
        delete.execute(&root, &feature, false).unwrap(),
        BranchDeletion::NotFullyMerged
    );
    assert!(git(&root, &["branch"]).contains("feature"));
    assert_eq!(
        delete.execute(&root, &feature, true).unwrap(),
        BranchDeletion::Deleted
    );
    assert_eq!(git(&root, &["branch", "--format=%(refname:short)"]), "main");
}

#[test]
fn the_checked_out_branch_is_not_deleted() {
    let (_dir, root) = diverged();
    let main = BranchName::parse("main").unwrap();
    let error = cli().delete_branch(&root, &main, true).unwrap_err();
    assert!(matches!(error, GitError::CommandFailed { .. }), "{error:?}");
    let missing = BranchName::parse("missing").unwrap();
    assert!(cli().delete_branch(&root, &missing, false).is_err());
}

#[test]
fn a_tracked_remote_branch_is_found_and_deleted() {
    let remote = remote();
    git(&remote.a, &["switch", "-q", "-c", "feature"]);
    commit(&remote.a, "f.txt", "f\n", "feature");
    git(&remote.a, &["push", "-q", "-u", "origin", "feature"]);
    git(&remote.a, &["switch", "-q", "main"]);
    let upstream = PrepareBranchDeletion::new(cli())
        .execute(&remote.a, "feature")
        .unwrap()
        .expect("feature tracks origin/feature");
    assert_eq!(upstream.display_name(), "origin/feature");
    assert_eq!(
        PrepareBranchDeletion::new(cli())
            .execute(&remote.a, "untracked")
            .unwrap(),
        None
    );
    let feature = BranchName::parse("feature").unwrap();
    assert_eq!(
        DeleteBranch::new(cli())
            .execute(&remote.a, &feature, false)
            .unwrap(),
        BranchDeletion::Deleted
    );
    DeleteRemoteBranch::new(cli())
        .execute(&remote.a, &upstream, &token())
        .unwrap();
    assert!(!git(&remote.bare, &["branch"]).contains("feature"));
    // Git reports deleting a branch that is already gone as done, so a
    // retry after a lost connection succeeds.
    DeleteRemoteBranch::new(cli())
        .execute(&remote.a, &upstream, &token())
        .unwrap();
}

#[test]
fn remote_branch_names_starting_with_a_dash_are_rejected() {
    let remote = remote();
    let error = cli()
        .delete_remote_branch(&remote.a, "origin", "-x", &token())
        .unwrap_err();
    assert!(matches!(error, GitError::CommandFailed { .. }), "{error:?}");
}

#[test]
fn push_to_the_upstream_does_not_set_it_again() {
    let remote = remote();
    commit(&remote.a, "c.txt", "c\n", "more");
    let outcome = Push::new(cli())
        .execute(&remote.a, "main", false, &token())
        .unwrap();
    assert!(matches!(outcome, PushOutcome::Pushed(destination) if !destination.set_upstream));
    assert_eq!(git(&remote.bare, &["rev-parse", "main"]), head(&remote.a));
}

#[test]
fn push_behind_the_remote_is_rejected_and_force_needs_integration() {
    let remote = remote();
    commit(&remote.b, "b.txt", "b\n", "from b");
    git(&remote.b, &["push", "-q"]);
    commit(&remote.a, "c.txt", "c\n", "from a");
    let push = Push::new(cli());
    assert_eq!(
        push.execute(&remote.a, "main", false, &token()).unwrap(),
        PushOutcome::Rejected
    );
    // Not fetched: the lease is stale, so a force push is refused too.
    assert_eq!(
        push.execute(&remote.a, "main", true, &token()).unwrap(),
        PushOutcome::Rejected
    );
    assert_eq!(git(&remote.bare, &["rev-parse", "main"]), head(&remote.b));
}

#[test]
fn force_push_replaces_rewritten_history() {
    let remote = remote();
    commit(&remote.a, "c.txt", "c\n", "from a");
    git(&remote.a, &["push", "-q"]);
    git(&remote.a, &["commit", "-q", "--amend", "-m", "reworded"]);
    let push = Push::new(cli());
    assert_eq!(
        push.execute(&remote.a, "main", false, &token()).unwrap(),
        PushOutcome::Rejected
    );
    assert!(matches!(
        push.execute(&remote.a, "main", true, &token()).unwrap(),
        PushOutcome::Pushed(_)
    ));
    assert_eq!(git(&remote.bare, &["rev-parse", "main"]), head(&remote.a));
}

// ── branches, merge, rebase ──

#[test]
fn creates_branches_with_and_without_switching() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    let name = BranchName::parse("from-feature").unwrap();
    git_cli
        .create_branch(&root, &name, "feature", false)
        .unwrap();
    assert_eq!(
        git_cli.current_branch(&root).unwrap().as_deref(),
        Some("main")
    );
    assert_eq!(
        git(&root, &["rev-parse", "from-feature"]),
        git(&root, &["rev-parse", "feature"])
    );
    let name = BranchName::parse("work").unwrap();
    git_cli.create_branch(&root, &name, "HEAD~1", true).unwrap();
    assert_eq!(
        git_cli.current_branch(&root).unwrap().as_deref(),
        Some("work")
    );
    let error = git_cli
        .create_branch(&root, &name, "main", false)
        .unwrap_err();
    assert!(matches!(error, GitError::CommandFailed { .. }));
}

#[test]
fn adds_a_remote_and_refuses_a_duplicate() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    let name = RemoteName::parse("origin").unwrap();
    let url = RemoteUrl::parse("https://example.com/user/repo.git").unwrap();
    git_cli.add_remote(&root, &name, &url).unwrap();
    assert_eq!(git(&root, &["remote"]), "origin");
    assert_eq!(
        git(&root, &["remote", "get-url", "origin"]),
        "https://example.com/user/repo.git"
    );
    let error = git_cli.add_remote(&root, &name, &url).unwrap_err();
    assert!(matches!(error, GitError::CommandFailed { .. }));
}

#[test]
fn fast_forward_and_no_fast_forward_merges() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    git(&root, &["switch", "-q", "-c", "ahead"]);
    commit(&root, "x.txt", "x\n", "ahead");
    git(&root, &["switch", "-q", "main"]);
    let merge = |branch: &str, mode| git_cli.merge(&root, branch, mode, false);
    assert_eq!(
        merge("ahead", MergeMode::FastForwardOnly).unwrap(),
        IntegrationResult::Completed
    );
    assert_eq!(head(&root), git(&root, &["rev-parse", "ahead"]));
    assert_eq!(
        merge("ahead", MergeMode::FastForwardIfPossible).unwrap(),
        IntegrationResult::UpToDate
    );
    // `feature` diverged: fast-forward only is refused.
    assert!(merge("feature", MergeMode::FastForwardOnly).is_err());
    git(&root, &["switch", "-q", "-c", "side", "HEAD~1"]);
    commit(&root, "y.txt", "y\n", "side");
    git(&root, &["switch", "-q", "main"]);
    assert_eq!(
        merge("side", MergeMode::NoFastForward).unwrap(),
        IntegrationResult::Completed
    );
    assert_eq!(
        git(&root, &["rev-list", "--count", "--merges", "-1", "HEAD"]),
        "1"
    );
}

#[test]
fn squash_merge_stages_without_committing() {
    let (_dir, root) = diverged();
    git(&root, &["switch", "-q", "-c", "side", "HEAD~1"]);
    commit(&root, "y.txt", "y\n", "side");
    git(&root, &["switch", "-q", "main"]);
    let before = head(&root);
    let result = cli()
        .merge(&root, "side", MergeMode::Squash, false)
        .unwrap();
    assert_eq!(result, IntegrationResult::Completed);
    assert_eq!(head(&root), before);
    assert_eq!(git(&root, &["diff", "--cached", "--name-only"]), "y.txt");
}

#[test]
fn merge_with_autostash_keeps_uncommitted_changes() {
    let (_dir, root) = diverged();
    git(&root, &["switch", "-q", "-c", "side", "HEAD~1"]);
    commit(&root, "y.txt", "y\n", "side");
    git(&root, &["switch", "-q", "main"]);
    write(&root, "a.txt", "one\nMAIN\nthree\nlocal\n");
    let result = cli()
        .merge(&root, "side", MergeMode::NoFastForward, true)
        .unwrap();
    assert_eq!(result, IntegrationResult::Completed);
    assert!(read(&root, "a.txt").ends_with("local\n"));
}

#[test]
fn merge_conflict_is_resolved_with_hunks_and_committed() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    let result = git_cli
        .merge(&root, "feature", MergeMode::default(), false)
        .unwrap();
    assert_eq!(result, IntegrationResult::Conflicts);
    let files = git_cli.conflicted_files(&root).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "a.txt");
    assert_eq!(files[0].kind, ConflictKind::Content);
    let text = git_cli.read_conflict(&root, "a.txt").unwrap();
    let document = ConflictDocument::parse(&text).unwrap();
    let resolved = document.render(&[HunkChoice::OursThenTheirs]).unwrap();
    assert_eq!(resolved, "one\nMAIN\nFEATURE\nthree\n");
    git_cli
        .resolve_with_text(&root, "a.txt", &resolved)
        .unwrap();
    assert!(git_cli.conflicted_files(&root).unwrap().is_empty());
    let result = git_cli
        .continue_operation(&root, &InProgressOperation::Merge)
        .unwrap();
    assert_eq!(result, IntegrationResult::Completed);
    assert_eq!(
        git(&root, &["rev-list", "--count", "--merges", "-1", "HEAD"]),
        "1"
    );
    assert_eq!(git_cli.in_progress(&root).unwrap(), None);
}

#[test]
fn rebase_conflict_continues_with_a_chosen_side() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    git(&root, &["switch", "-q", "feature"]);
    let result = git_cli.rebase(&root, "main", false).unwrap();
    assert_eq!(result, IntegrationResult::Conflicts);
    let operation = git_cli.in_progress(&root).unwrap().unwrap();
    assert_eq!(operation, InProgressOperation::Rebase { step: 1, total: 1 });
    // During a rebase, "theirs" is the commit being applied.
    git_cli
        .resolve_with_side(&root, "a.txt", ConflictSide::Theirs)
        .unwrap();
    assert_eq!(read(&root, "a.txt"), "one\nFEATURE\nthree\n");
    let result = git_cli.continue_operation(&root, &operation).unwrap();
    assert_eq!(result, IntegrationResult::Completed);
    assert_eq!(
        git(&root, &["rev-parse", "HEAD~1"]),
        git(&root, &["rev-parse", "main"])
    );
    assert_eq!(git_cli.in_progress(&root).unwrap(), None);
}

#[test]
fn rebase_continue_skips_a_commit_the_resolution_emptied() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    git(&root, &["switch", "-q", "feature"]);
    git_cli.rebase(&root, "main", false).unwrap();
    git_cli
        .resolve_with_side(&root, "a.txt", ConflictSide::Ours)
        .unwrap();
    let operation = git_cli.in_progress(&root).unwrap().unwrap();
    let result = git_cli.continue_operation(&root, &operation).unwrap();
    assert_eq!(result, IntegrationResult::Completed);
    assert_eq!(head(&root), git(&root, &["rev-parse", "main"]));
}

#[test]
fn rebase_can_be_aborted_and_up_to_date_rebase_changes_nothing() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    git(&root, &["switch", "-q", "feature"]);
    let before = head(&root);
    git_cli.rebase(&root, "main", false).unwrap();
    let operation = git_cli.in_progress(&root).unwrap().unwrap();
    git_cli.abort_operation(&root, &operation).unwrap();
    assert_eq!(head(&root), before);
    assert_eq!(
        git_cli.rebase(&root, "feature~1", false).unwrap(),
        IntegrationResult::UpToDate
    );
}

#[test]
fn modify_delete_conflict_is_resolved_by_deleting() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    git(&root, &["switch", "-q", "-c", "remover", "HEAD~1"]);
    git(&root, &["rm", "-q", "a.txt"]);
    git(&root, &["commit", "-q", "-m", "remove a"]);
    git(&root, &["switch", "-q", "main"]);
    let result = git_cli
        .merge(&root, "remover", MergeMode::default(), false)
        .unwrap();
    assert_eq!(result, IntegrationResult::Conflicts);
    let files = git_cli.conflicted_files(&root).unwrap();
    assert_eq!(files[0].kind, ConflictKind::DeletedByThem);
    let sides = git_cli.conflicted(&root, "a.txt").unwrap();
    assert!(sides.old.is_some());
    assert_eq!(sides.new, None);
    git_cli
        .resolve_with_side(&root, "a.txt", ConflictSide::Theirs)
        .unwrap();
    assert!(!root.join("a.txt").exists());
    assert!(git_cli.conflicted_files(&root).unwrap().is_empty());
}

#[test]
fn binary_conflicts_are_whole_file_conflicts() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    git(&root, &["switch", "-q", "-c", "bin1", "HEAD~1"]);
    commit(&root, "b.bin", "x\0one", "bin one");
    git(&root, &["switch", "-q", "main"]);
    commit(&root, "b.bin", "x\0two", "bin two");
    git_cli
        .merge(&root, "bin1", MergeMode::default(), false)
        .unwrap();
    let files = git_cli.conflicted_files(&root).unwrap();
    let binary = files.iter().find(|file| file.path == "b.bin").unwrap();
    assert_eq!(binary.kind, ConflictKind::Binary);
    let sides = git_cli.conflicted(&root, "b.bin").unwrap();
    assert_eq!(sides.old.as_deref(), Some(b"x\0two".as_slice()));
    assert_eq!(sides.new.as_deref(), Some(b"x\0one".as_slice()));
    git_cli
        .resolve_with_side(&root, "b.bin", ConflictSide::Ours)
        .unwrap();
    assert_eq!(fs::read(root.join("b.bin")).unwrap(), b"x\0two");
}

// ── stash ──

#[test]
fn stash_with_untracked_files_and_pop() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    write(&root, "a.txt", "changed\n");
    write(&root, "new.txt", "new\n");
    git_cli.stash_push(&root, Some("wip"), true).unwrap();
    assert_eq!(git(&root, &["status", "--porcelain"]), "");
    assert!(git(&root, &["stash", "list"]).contains("wip"));
    assert_eq!(
        git_cli.stash_pop(&root).unwrap(),
        IntegrationResult::Completed
    );
    assert_eq!(read(&root, "new.txt"), "new\n");
    assert_eq!(git(&root, &["stash", "list"]), "");
}

#[test]
fn stash_without_untracked_leaves_them() {
    let (_dir, root) = diverged();
    write(&root, "a.txt", "changed\n");
    write(&root, "new.txt", "new\n");
    cli().stash_push(&root, None, false).unwrap();
    assert_eq!(git(&root, &["status", "--porcelain"]), "?? new.txt");
}

#[test]
fn conflicting_pop_keeps_the_stash_and_can_be_finished_or_aborted() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    write(&root, "a.txt", "one\nSTASHED\nthree\n");
    git_cli.stash_push(&root, None, true).unwrap();
    commit(&root, "a.txt", "one\nCOMMITTED\nthree\n", "conflicting");
    assert_eq!(
        git_cli.stash_pop(&root).unwrap(),
        IntegrationResult::Conflicts
    );
    assert_eq!(
        git_cli.in_progress(&root).unwrap(),
        Some(InProgressOperation::StashApply)
    );
    git_cli
        .abort_operation(&root, &InProgressOperation::StashApply)
        .unwrap();
    assert_eq!(read(&root, "a.txt"), "one\nCOMMITTED\nthree\n");
    assert_eq!(git(&root, &["stash", "list"]).lines().count(), 1);
    // Pop again, resolve, finish: unstage and drop.
    assert_eq!(
        git_cli.stash_pop(&root).unwrap(),
        IntegrationResult::Conflicts
    );
    git_cli
        .resolve_with_side(&root, "a.txt", ConflictSide::Theirs)
        .unwrap();
    git_cli.unstage_all(&root).unwrap();
    let id = git(&root, &["rev-parse", "stash@{0}"]);
    git_cli.stash_drop(&root, &id).unwrap();
    assert_eq!(read(&root, "a.txt"), "one\nSTASHED\nthree\n");
    assert_eq!(git(&root, &["stash", "list"]), "");
    assert_eq!(git(&root, &["status", "--porcelain"]), "M a.txt");
}

#[test]
fn pop_without_stash_fails() {
    let (_dir, root) = diverged();
    assert!(cli().stash_pop(&root).is_err());
}

/// Stashes two changes to `a.txt` (`older`, then `newer`); returns the
/// commit ids of the older and newer stash.
fn two_stashes(root: &Path, git_cli: &GitCli) -> (String, String) {
    write(root, "a.txt", "older\n");
    git_cli.stash_push(root, Some("older"), false).unwrap();
    let older = git(root, &["rev-parse", "stash@{0}"]);
    write(root, "a.txt", "newer\n");
    git_cli.stash_push(root, Some("newer"), false).unwrap();
    let newer = git(root, &["rev-parse", "stash@{0}"]);
    (older, newer)
}

#[test]
fn chosen_stash_is_applied_and_kept_or_popped() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    let (older, newer) = two_stashes(&root, &git_cli);
    // Apply the older one (stash@{1}): it stays in the list.
    assert_eq!(
        git_cli.stash_apply(&root, &older, false).unwrap(),
        IntegrationResult::Completed
    );
    assert_eq!(read(&root, "a.txt"), "older\n");
    assert_eq!(git(&root, &["stash", "list"]).lines().count(), 2);
    git(&root, &["checkout", "--", "a.txt"]);
    // Pop it: only the newer one is left.
    git_cli.stash_apply(&root, &older, true).unwrap();
    assert_eq!(read(&root, "a.txt"), "older\n");
    assert_eq!(git(&root, &["stash", "list", "--format=%H"]), newer);
}

#[test]
fn chosen_stash_is_dropped_and_a_missing_one_is_refused() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    let (older, newer) = two_stashes(&root, &git_cli);
    git_cli.stash_drop(&root, &older).unwrap();
    assert_eq!(git(&root, &["stash", "list", "--format=%H"]), newer);
    assert!(matches!(
        git_cli.stash_drop(&root, &older),
        Err(GitError::CommandFailed { .. })
    ));
    assert!(git_cli.stash_apply(&root, &older, false).is_err());
}

#[test]
fn tags_are_lightweight_or_annotated() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    let first = git(&root, &["rev-parse", "HEAD~1"]);
    let light = TagName::parse("v1").unwrap();
    let annotated = TagName::parse("v2").unwrap();
    git_cli.create_tag(&root, &light, &first, None).unwrap();
    git_cli
        .create_tag(&root, &annotated, "HEAD", Some("Release two"))
        .unwrap();
    assert_eq!(git(&root, &["rev-parse", "v1"]), first);
    assert_eq!(git(&root, &["cat-file", "-t", "v1"]), "commit");
    assert_eq!(git(&root, &["cat-file", "-t", "v2"]), "tag");
    assert_eq!(
        git(&root, &["tag", "-l", "--format=%(contents:subject)", "v2"]),
        "Release two"
    );
    // A duplicate is refused, and so is a commit git would read as an option.
    assert!(git_cli.create_tag(&root, &light, "HEAD", None).is_err());
    assert!(
        git_cli
            .create_tag(&root, &annotated, "--all", None)
            .is_err()
    );
}

#[test]
fn tags_are_pushed_to_a_remote() {
    let remote = remote();
    let git_cli = cli();
    let tag = TagName::parse("v1").unwrap();
    git_cli.create_tag(&remote.a, &tag, "HEAD", None).unwrap();
    git_cli
        .push_tag(&remote.a, "origin", &tag, &token())
        .unwrap();
    assert_eq!(git(&remote.bare, &["rev-parse", "v1"]), head(&remote.a));
    // Another clone's different tag of the same name is rejected.
    commit(&remote.b, "b.txt", "b\n", "second");
    git_cli.create_tag(&remote.b, &tag, "HEAD", None).unwrap();
    assert!(matches!(
        git_cli.push_tag(&remote.b, "origin", &tag, &token()),
        Err(GitError::Rejected { .. })
    ));
    assert!(git_cli.push_tag(&remote.a, "-x", &tag, &token()).is_err());
}

#[test]
fn reset_moves_the_branch_with_each_mode() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    let first = git(&root, &["rev-parse", "HEAD~1"]);
    let last = head(&root);

    git_cli.reset(&root, &first, ResetMode::Soft).unwrap();
    assert_eq!(head(&root), first);
    assert_eq!(git(&root, &["diff", "--cached", "--name-only"]), "a.txt");

    git_cli.reset(&root, &last, ResetMode::Mixed).unwrap();
    write(&root, "a.txt", "dirty\n");
    git_cli.reset(&root, &first, ResetMode::Mixed).unwrap();
    assert_eq!(git(&root, &["diff", "--cached", "--name-only"]), "");
    assert_eq!(read(&root, "a.txt"), "dirty\n");

    git_cli.reset(&root, &first, ResetMode::Hard).unwrap();
    assert_eq!(read(&root, "a.txt"), "one\ntwo\nthree\n");
    assert!(
        git_cli
            .reset(&root, "no-such-commit", ResetMode::Hard)
            .is_err()
    );
    assert!(git_cli.reset(&root, "-q", ResetMode::Hard).is_err());
}

#[test]
fn revert_commits_or_stages_the_undo() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    let last = head(&root);
    assert_eq!(
        git_cli.revert(&root, &last, true).unwrap(),
        IntegrationResult::Completed
    );
    assert_eq!(head(&root), last);
    assert_eq!(read(&root, "a.txt"), "one\ntwo\nthree\n");
    git(&root, &["reset", "-q", "--hard"]);
    assert_eq!(
        git_cli.revert(&root, &last, false).unwrap(),
        IntegrationResult::Completed
    );
    assert_ne!(head(&root), last);
    assert!(git(&root, &["log", "-1", "--format=%s"]).starts_with("Revert"));
}

#[test]
fn reverting_a_merge_uses_the_first_parent() {
    let dir = TempDir::new().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    configure(&root);
    commit(&root, "a.txt", "a\n", "first");
    git(&root, &["switch", "-q", "-c", "feature"]);
    commit(&root, "b.txt", "b\n", "feature");
    git(&root, &["switch", "-q", "main"]);
    commit(&root, "c.txt", "c\n", "main");
    git(&root, &["merge", "-q", "--no-edit", "feature"]);
    let git_cli = cli();
    assert_eq!(
        git_cli.revert(&root, "HEAD", false).unwrap(),
        IntegrationResult::Completed
    );
    assert!(!root.join("b.txt").exists());
    assert!(root.join("c.txt").exists());
}

#[test]
fn cherry_pick_applies_or_stops_with_conflicts() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    // A commit that applies cleanly.
    git(&root, &["switch", "-q", "feature"]);
    commit(&root, "new.txt", "new\n", "add new");
    let clean = head(&root);
    git(&root, &["switch", "-q", "main"]);
    assert_eq!(
        git_cli.cherry_pick(&root, &clean).unwrap(),
        IntegrationResult::Completed
    );
    assert_eq!(read(&root, "new.txt"), "new\n");
    // A conflicting one stops in a cherry-pick that can be aborted.
    let conflicting = git(&root, &["rev-parse", "feature~1"]);
    let before = head(&root);
    assert_eq!(
        git_cli.cherry_pick(&root, &conflicting).unwrap(),
        IntegrationResult::Conflicts
    );
    assert_eq!(
        git_cli.in_progress(&root).unwrap(),
        Some(InProgressOperation::CherryPick)
    );
    git_cli
        .abort_operation(&root, &InProgressOperation::CherryPick)
        .unwrap();
    assert_eq!(head(&root), before);
    assert_eq!(git_cli.in_progress(&root).unwrap(), None);
    assert!(git_cli.cherry_pick(&root, "-n").is_err());
}

#[test]
fn archives_are_written_as_zip_or_tarball() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    let out = TempDir::new().unwrap();
    let zip = out.path().join("repo.zip");
    let tarball = out.path().join("repo.tar.gz");
    git_cli
        .archive(&root, "HEAD", &zip, ArchiveFormat::Zip)
        .unwrap();
    git_cli
        .archive(&root, "HEAD~1", &tarball, ArchiveFormat::TarGz)
        .unwrap();
    assert_eq!(&fs::read(&zip).unwrap()[..2], b"PK");
    assert_eq!(&fs::read(&tarball).unwrap()[..2], &[0x1f, 0x8b]);
    assert!(
        git_cli
            .archive(&root, "missing", &zip, ArchiveFormat::Zip)
            .is_err()
    );
}

#[test]
fn patches_apply_with_git_am() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    let out = TempDir::new().unwrap();
    let patch = out.path().join("change.patch");
    let feature = git(&root, &["rev-parse", "feature"]);
    git_cli.create_patch(&root, &feature, &patch).unwrap();
    let text = fs::read_to_string(&patch).unwrap();
    assert!(text.contains("Subject: [PATCH] feature change"));
    assert!(text.contains("+FEATURE"));
    // The patch applies on the commit it was made against.
    git(&root, &["switch", "-q", "--detach", "feature~1"]);
    git(&root, &["am", "-q", patch.to_str().unwrap()]);
    assert_eq!(read(&root, "a.txt"), "one\nFEATURE\nthree\n");
    assert!(git_cli.create_patch(&root, "missing", &patch).is_err());
}

#[test]
fn worktrees_check_out_the_commit_detached() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    let out = TempDir::new().unwrap();
    let destination = out.path().join("repo-feature");
    let feature = git(&root, &["rev-parse", "feature"]);
    let branches = git(&root, &["branch", "--list"]);
    git_cli.add_worktree(&root, &feature, &destination).unwrap();
    assert_eq!(git(&destination, &["rev-parse", "HEAD"]), feature);
    assert!(git(&destination, &["status", "--porcelain"]).is_empty());
    // Detached: no branch was created or moved.
    assert_eq!(git(&root, &["branch", "--list"]), branches);
    assert!(git(&root, &["worktree", "list"]).contains("(detached HEAD)"));
    // An existing, non-empty folder is refused.
    assert!(git_cli.add_worktree(&root, &feature, &destination).is_err());
    assert!(
        git_cli
            .add_worktree(&root, "-x", &out.path().join("x"))
            .is_err()
    );
}

#[test]
fn agent_worktrees_get_a_new_branch_at_the_checked_out_commit() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    let out = TempDir::new().unwrap();
    let destination = out.path().join("orbit.worktrees").join("claude-1");
    let head = git(&root, &["rev-parse", "HEAD"]);
    git_cli
        .add_worktree_on_new_branch(&root, "agent/claude-1", &destination)
        .unwrap();
    assert_eq!(git(&destination, &["rev-parse", "HEAD"]), head);
    assert_eq!(
        git(&destination, &["branch", "--show-current"]),
        "agent/claude-1"
    );
    // The branch exists now: git refuses it again.
    assert!(
        git_cli
            .add_worktree_on_new_branch(&root, "agent/claude-1", &out.path().join("other"))
            .is_err()
    );
    assert!(
        git_cli
            .add_worktree_on_new_branch(&root, "-b", &out.path().join("x"))
            .is_err()
    );
}

#[test]
fn worktrees_without_changes_are_removed_and_changed_ones_refused() {
    let (_dir, root) = diverged();
    let git_cli = cli();
    let out = TempDir::new().unwrap();
    let clean = out.path().join("clean");
    let changed = out.path().join("changed");
    let missing = out.path().join("missing");
    for path in [&clean, &changed, &missing] {
        git_cli.add_worktree(&root, "HEAD", path).unwrap();
    }
    fs::write(changed.join("new.txt"), "x").unwrap();
    fs::remove_dir_all(&missing).unwrap();

    git_cli.remove_worktree(&root, &clean).unwrap();
    assert!(!clean.exists());
    // A folder deleted by hand is still forgotten.
    git_cli.remove_worktree(&root, &missing).unwrap();
    // Untracked work is never deleted.
    assert!(git_cli.remove_worktree(&root, &changed).is_err());
    assert!(changed.join("new.txt").exists());
    let listed = git(&root, &["worktree", "list", "--porcelain"]);
    assert!(listed.contains("changed"));
    assert!(!listed.contains("clean") && !listed.contains("missing"));
}

// ── clone ──

#[test]
fn clone_copies_the_remote_into_a_new_folder() {
    let remote = remote();
    let parent = remote.a.parent().unwrap().to_owned();
    let destination = parent.join("copy");
    let url = RemoteUrl::parse(remote.bare.to_str().unwrap()).unwrap();
    RepositoryCloner::clone_repository(&*cli(), &url, &destination, &token()).unwrap();
    assert_eq!(read(&destination, "a.txt"), "one\ntwo\nthree\n");
    assert_eq!(git(&destination, &["branch", "--show-current"]), "main");
}

#[test]
fn clone_into_a_folder_that_is_not_empty_fails_and_keeps_it() {
    let remote = remote();
    let url = RemoteUrl::parse(remote.bare.to_str().unwrap()).unwrap();
    let result = RepositoryCloner::clone_repository(&*cli(), &url, &remote.a, &token());
    assert!(matches!(result, Err(GitError::CommandFailed { .. })));
    assert_eq!(read(&remote.a, "a.txt"), "one\ntwo\nthree\n");
}

#[test]
fn failed_or_cancelled_clones_leave_no_folder() {
    let remote = remote();
    let parent = remote.a.parent().unwrap().to_owned();
    let missing = RemoteUrl::parse(parent.join("missing.git").to_str().unwrap()).unwrap();
    let destination = parent.join("broken");
    let result = RepositoryCloner::clone_repository(&*cli(), &missing, &destination, &token());
    assert!(matches!(result, Err(GitError::CommandFailed { .. })));
    assert!(!destination.exists());

    let url = RemoteUrl::parse(remote.bare.to_str().unwrap()).unwrap();
    let cancelled = token();
    cancelled.cancel();
    let result = RepositoryCloner::clone_repository(&*cli(), &url, &destination, &cancelled);
    assert!(matches!(result, Err(GitError::Cancelled)));
    assert!(!destination.exists());
}
