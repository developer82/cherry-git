//! Git access through the git command-line client installed on the system.
//!
//! [`GitCli`] implements the application's [`GitRepository`] and
//! [`BranchCheckout`](cherry_git_application::BranchCheckout) ports by
//! running `git` with machine-readable output options and parsing the
//! result (see [`parse`]).

mod checkout;
mod classify;
mod config;
mod conflicts;
mod diff_sides;
mod file_history;
mod init;
mod insights;
mod insights_parse;
mod listing;
mod locator;
mod operations;
mod parse;
mod remote;
mod runner;
mod working_copy;

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cherry_git_application::{
    CancellationToken, GitActivityObserver, GitError, GitRepository, IntegrationResult,
    RepositoryOperations,
};
use cherry_git_domain::{
    ChangeDetails, ChangeKind, ChangeTarget, DiffContext, DiffLine, FileChange, Head, LineCounts,
    RepositorySnapshot, Submodule, WorkingTreeChanges,
};

use crate::askpass::AskpassEnvironment;
use crate::platform;
use parse::{LOG_DATE, LOG_FORMAT, ParseError, REFS_FORMAT, STASH_FORMAT};
use runner::GitOutput;
pub(crate) use runner::{GitRunner, RunOptions};

/// Reads and changes repositories by running the `git` executable.
#[derive(Debug, Clone)]
pub struct GitCli {
    runner: GitRunner,
    /// How network commands reach the app for credentials, if they can.
    askpass: Option<AskpassEnvironment>,
}

impl Default for GitCli {
    fn default() -> Self {
        Self::new()
    }
}

impl GitCli {
    /// Uses the `git` found on the `PATH`.
    #[must_use]
    pub fn new() -> Self {
        Self::with_program("git")
    }

    /// Uses the git executable at `program`.
    #[must_use]
    pub fn with_program(program: impl Into<PathBuf>) -> Self {
        Self {
            runner: GitRunner::new(program.into()),
            askpass: None,
        }
    }

    /// Lets network commands ask the user for credentials through the
    /// askpass helper described by `askpass`.
    #[must_use]
    pub fn with_askpass(mut self, askpass: AskpassEnvironment) -> Self {
        self.askpass = Some(askpass);
        self
    }

    /// Reports every git command this adapter runs to `observer` (for the
    /// Git output view).
    #[must_use]
    pub fn with_activity(mut self, observer: Arc<dyn GitActivityObserver>) -> Self {
        self.runner.set_activity_observer(observer);
        self
    }

    fn text(&self, root: &Path, args: &[&str]) -> Result<String, GitError> {
        self.runner.run(root, args).map(|output| output.text())
    }

    /// Environment for commands that change the repository: English
    /// messages (so failures can be classified), no editors (git must not
    /// wait for one), and for network commands the askpass helper.
    fn operation_env(&self, network: bool) -> Vec<(&'static str, OsString)> {
        let mut env = vec![
            ("LANGUAGE", OsString::from("en")),
            ("GIT_EDITOR", OsString::from("true")),
            ("GIT_SEQUENCE_EDITOR", OsString::from("true")),
            ("GIT_MERGE_AUTOEDIT", OsString::from("no")),
        ];
        if network && let Some(askpass) = &self.askpass {
            env.extend(askpass.variables());
        }
        env
    }

    /// Environment for network commands nobody is waiting on: like
    /// [`Self::operation_env`], but git never prompts on a terminal and the
    /// askpass helper refuses at once, so missing credentials fail the
    /// command instead of asking the user.
    fn unattended_env(&self) -> Vec<(&'static str, OsString)> {
        let mut env = self.operation_env(false);
        env.push(("GIT_TERMINAL_PROMPT", OsString::from("0")));
        if let Some(askpass) = &self.askpass {
            env.extend(askpass.denying_variables());
        }
        env
    }

    /// Runs a network command that must not ask the user anything (see
    /// [`Self::unattended_env`]) and returns its output whatever the exit
    /// code.
    fn run_unattended(
        &self,
        root: &Path,
        args: &[&str],
        cancel: &CancellationToken,
    ) -> Result<GitOutput, GitError> {
        let env = self.unattended_env();
        self.runner.run_raw_with(
            root,
            args,
            RunOptions {
                env: &env,
                cancel: Some(cancel),
                input: None,
            },
        )
    }

    /// Runs a repository-changing command (see [`Self::operation_env`]) and
    /// returns its output whatever the exit code.
    fn run_operation(
        &self,
        root: &Path,
        args: &[&str],
        network: bool,
        cancel: Option<&CancellationToken>,
    ) -> Result<GitOutput, GitError> {
        let env = self.operation_env(network);
        self.runner.run_raw_with(
            root,
            args,
            RunOptions {
                env: &env,
                cancel,
                input: None,
            },
        )
    }

    /// Id of the `HEAD` commit, if there is one.
    fn head_id(&self, root: &Path) -> Option<String> {
        let output = self
            .runner
            .run_raw(root, ["rev-parse", "--verify", "--quiet", "HEAD"])
            .ok()?;
        output.success().then(|| output.text().trim().to_owned())
    }

    /// The result of an operation git finished successfully: conflicts if
    /// re-applying autostashed changes left some, up to date when `HEAD`
    /// did not move from `before`, otherwise completed.
    fn success_result(
        &self,
        root: &Path,
        before: Option<&str>,
    ) -> Result<IntegrationResult, GitError> {
        if self.has_conflicts(root)? {
            return Ok(IntegrationResult::Conflicts);
        }
        Ok(if self.head_id(root).as_deref() == before {
            IntegrationResult::UpToDate
        } else {
            IntegrationResult::Completed
        })
    }

    /// Whether any file has unresolved conflicts.
    fn has_conflicts(&self, root: &Path) -> Result<bool, GitError> {
        Ok(!self.text(root, &["ls-files", "-u", "-z", "--"])?.is_empty())
    }

    /// A configuration value as git uses it in `root`, or `None` when unset.
    fn config_value(&self, root: &Path, key: &str) -> Result<Option<String>, GitError> {
        let args = ["config", "--get", key];
        let output = self.runner.run_raw(root, args)?;
        match output.code {
            Some(0) => Ok(parse::parse_config_value(&output.text())),
            // Exit code 1: the key is not set.
            Some(1) => Ok(None),
            _ => Err(GitError::CommandFailed {
                command: runner::subcommand(&args),
                message: output.stderr,
            }),
        }
    }

    /// Names of the configured remotes.
    fn remotes(&self, root: &Path) -> Result<Vec<String>, GitError> {
        Ok(self
            .text(root, &["remote"])?
            .lines()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect())
    }

    fn status(&self, root: &Path) -> Result<parse::Status, GitError> {
        let args = [
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
        ];
        let mut status =
            parse::parse_status(&self.text(root, &args)?).map_err(unexpected("status"))?;
        if !status.changes.is_empty() {
            let lines =
                self.working_tree_lines(root, status.head_commit.is_some(), &status.changes)?;
            status.working_tree.lines = lines;
            status.changes = std::mem::take(&mut status.changes).with_lines(lines);
        }
        Ok(status)
    }

    /// Lines the uncommitted changes add and delete against `HEAD` (the
    /// index when there is no commit yet), counting each line of an
    /// untracked file as added, the way the Changes view does.
    fn working_tree_lines(
        &self,
        root: &Path,
        has_head: bool,
        changes: &WorkingTreeChanges,
    ) -> Result<LineCounts, GitError> {
        let base = if has_head { "HEAD" } else { "--cached" };
        let numstat = self.text(root, &["diff", "-M", "-z", "--numstat", base, "--"])?;
        let tracked = parse::numstat_totals(&parse::parse_numstat(&numstat));
        let untracked = changes
            .entries
            .iter()
            .filter(|entry| entry.is_untracked())
            .map(|entry| {
                std::fs::read(root.join(&entry.path))
                    .map(|content| parse::line_count(&content))
                    .unwrap_or(0)
            })
            .fold(0u32, u32::saturating_add);
        Ok(LineCounts {
            added: tracked.added.saturating_add(untracked),
            deleted: tracked.deleted,
        })
    }

    /// Number of commits on `HEAD` that no remote-tracking branch contains.
    fn unpublished_commits(&self, root: &Path) -> Result<u32, GitError> {
        let output = self.text(root, &["rev-list", "--count", "HEAD", "--not", "--remotes"])?;
        output
            .trim()
            .parse()
            .map_err(|_| GitError::UnexpectedOutput {
                command: "rev-list".to_owned(),
                detail: "commit count is not a number".to_owned(),
            })
    }

    /// Full ids of the commits on `HEAD` that Push would send, newest
    /// first and at most `max_commits`: those ahead of the upstream, or,
    /// with `upstream` absent, those no remote-tracking branch contains.
    fn unpushed_commit_ids(
        &self,
        root: &Path,
        upstream: bool,
        max_commits: usize,
    ) -> Result<Vec<String>, GitError> {
        let max_count = format!("--max-count={max_commits}");
        let exclude = if upstream { "@{upstream}" } else { "--remotes" };
        let output = self.text(
            root,
            &["rev-list", &max_count, "HEAD", "--not", exclude, "--"],
        )?;
        Ok(output.lines().map(str::to_owned).collect())
    }

    fn commits(
        &self,
        root: &Path,
        include_head: bool,
        has_refs: bool,
        max_commits: usize,
    ) -> Result<Vec<cherry_git_domain::Commit>, GitError> {
        if !include_head && !has_refs {
            // A new repository without commits has no history to read.
            return Ok(Vec::new());
        }
        let max_count = format!("--max-count={max_commits}");
        let mut args = vec![
            "log",
            "--topo-order",
            "-z",
            &max_count,
            LOG_DATE,
            LOG_FORMAT,
            "--branches",
            "--remotes",
            "--tags",
        ];
        if include_head {
            args.push("HEAD");
        }
        args.push("--");
        parse::parse_log(&self.text(root, &args)?).map_err(unexpected("log"))
    }

    fn submodules(&self, root: &Path) -> Result<Vec<Submodule>, GitError> {
        // Exit code 1 means no matches (or no .gitmodules file).
        let output = self.runner.run_raw(
            root,
            [
                "config",
                "--file",
                ".gitmodules",
                "-z",
                "--get-regexp",
                r"^submodule\..*\.path$",
            ],
        )?;
        if !output.success() {
            return Ok(Vec::new());
        }
        let paths = parse::parse_submodule_paths(&output.text());
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let mut args = vec!["ls-files", "--stage", "-z", "--"];
        args.extend(paths.iter().map(String::as_str));
        let links = parse::parse_gitlinks(&self.text(root, &args)?);
        Ok(paths
            .into_iter()
            .map(|path| Submodule {
                commit: links.get(&path).cloned().unwrap_or_default(),
                path,
            })
            .collect())
    }

    fn last_fetch(&self, root: &Path) -> Option<std::time::SystemTime> {
        let output = self
            .runner
            .run(root, ["rev-parse", "--git-path", "FETCH_HEAD"])
            .ok()?;
        let path = platform::path_from_output(trim_newline(output.stdout))?;
        std::fs::metadata(root.join(path)).ok()?.modified().ok()
    }

    /// URL of `origin`, or of the first remote when there is no `origin`;
    /// `None` without remotes (or if git fails: the URL is optional).
    fn remote_url(&self, root: &Path, remotes: &[String]) -> Option<String> {
        let remotes = remotes.join("\n");
        let remote = parse::main_remote(&remotes)?;
        let url = self.text(root, &["remote", "get-url", "--", remote]).ok()?;
        let url = url.trim();
        (!url.is_empty()).then(|| url.to_owned())
    }

    /// Changed files of a commit against its first parent.
    fn commit_files(
        &self,
        root: &Path,
        id: &str,
        parent: Option<&str>,
    ) -> Result<Vec<FileChange>, GitError> {
        let diff = |format: &str| -> Result<String, GitError> {
            match parent {
                Some(parent) => self.text(root, &["diff", "-M", "-z", format, parent, id, "--"]),
                None => self.text(
                    root,
                    &[
                        "diff-tree",
                        "--root",
                        "-r",
                        "-M",
                        "--no-commit-id",
                        "-z",
                        format,
                        id,
                        "--",
                    ],
                ),
            }
        };
        let mut files =
            parse::parse_name_status(&diff("--name-status")?).map_err(unexpected("diff"))?;
        parse::apply_numstat(&mut files, &parse::parse_numstat(&diff("--numstat")?));
        Ok(files)
    }

    /// Uncommitted changes against `HEAD` (or the index of a new repository),
    /// followed by untracked files.
    fn working_tree_files(&self, root: &Path) -> Result<Vec<FileChange>, GitError> {
        let base = self.working_tree_base(root)?;
        self.working_tree_files_against(root, &base)
    }

    /// Changes of the working tree against `base` (git diff arguments),
    /// followed by untracked files.
    fn working_tree_files_against(
        &self,
        root: &Path,
        base: &[&str],
    ) -> Result<Vec<FileChange>, GitError> {
        let diff = |format: &str| -> Result<String, GitError> {
            let mut args = vec!["diff", "-M", "-z", format];
            args.extend(base.iter().copied());
            args.push("--");
            self.text(root, &args)
        };
        let mut files =
            parse::parse_name_status(&diff("--name-status")?).map_err(unexpected("diff"))?;
        parse::apply_numstat(&mut files, &parse::parse_numstat(&diff("--numstat")?));
        for path in self.untracked_files(root, None)? {
            let additions = std::fs::read(root.join(&path))
                .map(|content| parse::line_count(&content))
                .unwrap_or(0);
            files.push(FileChange {
                path,
                old_path: None,
                kind: ChangeKind::Added,
                additions,
                deletions: 0,
            });
        }
        Ok(files)
    }

    /// What uncommitted changes are compared with: `HEAD`, or the staged
    /// files (`--cached`) when there are no commits yet.
    fn working_tree_base(&self, root: &Path) -> Result<Vec<&'static str>, GitError> {
        let head = self
            .runner
            .run_raw(root, ["rev-parse", "--verify", "--quiet", "HEAD"])?;
        Ok(if head.success() {
            vec!["HEAD"]
        } else {
            vec!["--cached"]
        })
    }

    /// Untracked, not ignored files (optionally only `path`).
    fn untracked_files(&self, root: &Path, path: Option<&str>) -> Result<Vec<String>, GitError> {
        let mut args = vec!["ls-files", "--others", "--exclude-standard", "-z", "--"];
        args.extend(path);
        let output = self.text(root, &args)?;
        Ok(output
            .split('\0')
            .filter(|path| !path.is_empty())
            .map(str::to_owned)
            .collect())
    }

    /// Summary of commit `id` (`git show -s`).
    fn show_commit(&self, root: &Path, id: &str) -> Result<cherry_git_domain::Commit, GitError> {
        let output = self.text(root, &["show", "-s", "-z", LOG_DATE, LOG_FORMAT, id, "--"])?;
        parse::parse_log(&output)
            .map_err(unexpected("show"))?
            .into_iter()
            .next()
            .ok_or_else(|| GitError::UnexpectedOutput {
                command: "show".to_owned(),
                detail: "no commit".to_owned(),
            })
    }

    /// The message of commit `id` after its subject, without surrounding
    /// blank lines (empty for one-line messages).
    fn commit_body(&self, root: &Path, id: &str) -> Result<String, GitError> {
        let body = self.text(root, &["show", "-s", "--format=%b", id, "--"])?;
        Ok(body.trim_matches(['\n', '\r']).to_owned())
    }

    fn first_parent(&self, root: &Path, id: &str) -> Result<Option<String>, GitError> {
        Ok(self.parents(root, id)?.into_iter().next())
    }

    /// Ids of the parents of commit `id`, in order.
    fn parents(&self, root: &Path, id: &str) -> Result<Vec<String>, GitError> {
        let output = self.text(root, &["rev-list", "--parents", "-n", "1", id, "--"])?;
        Ok(output
            .split_whitespace()
            .skip(1)
            .map(str::to_owned)
            .collect())
    }

    /// Adds the files of a stash's untracked-files commit `untracked` (its
    /// third parent, made by `git stash -u`) to `files` as added files,
    /// unless already listed.
    fn add_stashed_untracked(
        &self,
        root: &Path,
        untracked: &str,
        files: &mut Vec<FileChange>,
    ) -> Result<(), GitError> {
        for mut file in self.commit_files(root, untracked, None)? {
            if files.iter().all(|listed| listed.path != file.path) {
                file.kind = ChangeKind::Added;
                file.old_path = None;
                files.push(file);
            }
        }
        Ok(())
    }
}

impl GitCli {
    /// The user's name from their git configuration (`user.name` in the
    /// global or system config), or `None` when it is not set. Blocks while
    /// git runs.
    ///
    /// Git runs in the system temporary directory, so the configuration of
    /// whatever repository the app was started in does not apply.
    ///
    /// # Errors
    ///
    /// [`GitError::GitNotFound`] if git is not installed, or another
    /// [`GitError`] if git cannot read its configuration.
    pub fn configured_user_name(&self) -> Result<Option<String>, GitError> {
        self.user_name_in(&std::env::temp_dir())
    }

    /// The `user.name` git uses in `dir` (including that repository's own
    /// configuration, if `dir` is in one), or `None` when it is not set.
    ///
    /// # Errors
    ///
    /// As [`Self::configured_user_name`].
    pub fn user_name_in(&self, dir: &Path) -> Result<Option<String>, GitError> {
        self.config_value(dir, "user.name")
    }
}

impl GitRepository for GitCli {
    fn resolve_root(&self, path: &Path) -> Result<PathBuf, GitError> {
        if !path.is_dir() {
            return Err(GitError::MissingDirectory(path.to_owned()));
        }
        let output = self
            .runner
            .run_raw(path, ["rev-parse", "--show-toplevel"])?;
        if !output.success() {
            return Err(classify_root_failure(path, output));
        }
        let root = trim_newline(output.stdout);
        if root.is_empty() {
            // Inside the `.git` directory or a bare repository.
            return Err(GitError::NotARepository(path.to_owned()));
        }
        platform::path_from_output(root).ok_or_else(|| GitError::UnexpectedOutput {
            command: "rev-parse".to_owned(),
            detail: "repository path is not valid on this system".to_owned(),
        })
    }

    fn snapshot(&self, root: &Path, max_commits: usize) -> Result<RepositorySnapshot, GitError> {
        let status = self.status(root)?;
        let refs_output = self.text(
            root,
            &[
                "for-each-ref",
                &format!("--format={REFS_FORMAT}"),
                "refs/heads",
                "refs/remotes",
                "refs/tags",
            ],
        )?;
        let refs = parse::parse_refs(&refs_output).map_err(unexpected("for-each-ref"))?;
        let has_refs = !(refs.local.is_empty() && refs.remote.is_empty() && refs.tags.is_empty());
        let commits = self.commits(root, status.head_commit.is_some(), has_refs, max_commits)?;
        let stashes =
            parse::parse_stashes(&self.text(root, &["stash", "list", "-z", STASH_FORMAT])?);
        let worktrees =
            parse::parse_worktrees(&self.text(root, &["worktree", "list", "--porcelain"])?);
        let remotes = self.remotes(root)?;
        let unpublished_commits = if status.upstream.is_none()
            && matches!(status.head, Head::Branch(_))
            && status.head_commit.is_some()
            && !remotes.is_empty()
        {
            Some(self.unpublished_commits(root)?)
        } else {
            None
        };
        let on_branch = matches!(status.head, Head::Branch(_)) && status.head_commit.is_some();
        let unpushed_commit_ids = match status.upstream {
            Some(upstream) if on_branch && upstream.ahead > 0 => {
                self.unpushed_commit_ids(root, true, max_commits)?
            }
            None if unpublished_commits.is_some_and(|count| count > 0) => {
                self.unpushed_commit_ids(root, false, max_commits)?
            }
            _ => Vec::new(),
        };
        let operation = self.in_progress(root)?;
        Ok(RepositorySnapshot {
            root: root.to_owned(),
            head: status.head,
            head_commit: status.head_commit,
            upstream: status.upstream,
            unpublished_commits,
            unpushed_commit_ids,
            local_branches: refs.local,
            remote_branches: refs.remote,
            tags: refs.tags,
            stashes,
            submodules: self.submodules(root)?,
            worktrees,
            commits,
            working_tree: status.working_tree,
            last_fetch: self.last_fetch(root),
            remote_url: self.remote_url(root, &remotes),
            remotes,
            operation,
        })
    }

    fn current_branch(&self, root: &Path) -> Result<Option<String>, GitError> {
        if !root.is_dir() {
            return Err(GitError::MissingDirectory(root.to_owned()));
        }
        let output = self
            .runner
            .run_raw(root, ["symbolic-ref", "--quiet", "--short", "HEAD"])?;
        match output.code {
            Some(0) => Ok(Some(output.text().trim_end().to_owned())),
            // Exit code 1: HEAD is detached.
            Some(1) => Ok(None),
            _ => Err(classify_root_failure(root, output)),
        }
    }

    fn last_commit_time(&self, root: &Path) -> Result<Option<SystemTime>, GitError> {
        if !root.is_dir() {
            return Err(GitError::MissingDirectory(root.to_owned()));
        }
        // `--ignore-missing` prints nothing (and succeeds) when HEAD is unborn.
        let output = self.runner.run_raw(
            root,
            ["log", "-1", "--format=%ct", "--ignore-missing", "HEAD"],
        )?;
        if output.code != Some(0) {
            return Err(classify_root_failure(root, output));
        }
        let text = output.text();
        let text = text.trim();
        if text.is_empty() {
            return Ok(None);
        }
        let seconds = text
            .parse::<u64>()
            .map_err(|_| GitError::UnexpectedOutput {
                command: "log".to_owned(),
                detail: format!("not a commit time: {text}"),
            })?;
        Ok(Some(UNIX_EPOCH + Duration::from_secs(seconds)))
    }

    fn change_details(
        &self,
        root: &Path,
        target: &ChangeTarget,
    ) -> Result<ChangeDetails, GitError> {
        match target {
            ChangeTarget::WorkingTree => Ok(ChangeDetails {
                target: target.clone(),
                short_id: String::new(),
                subject: String::new(),
                body: String::new(),
                author: String::new(),
                author_email: String::new(),
                date: String::new(),
                parent_count: 0,
                files: self.working_tree_files(root)?,
            }),
            ChangeTarget::Comparison(id) => {
                let commit = self.show_commit(root, id)?;
                Ok(ChangeDetails {
                    target: target.clone(),
                    short_id: commit.short_id,
                    subject: commit.subject,
                    body: self.commit_body(root, id)?,
                    author: commit.author,
                    author_email: commit.author_email,
                    date: commit.date,
                    parent_count: commit.parents.len(),
                    files: self.working_tree_files_against(root, &[id.as_str()])?,
                })
            }
            ChangeTarget::Commit(id) | ChangeTarget::Stash(id) => {
                let commit = self.show_commit(root, id)?;
                let mut files =
                    self.commit_files(root, id, commit.parents.first().map(String::as_str))?;
                if let (ChangeTarget::Stash(_), Some(untracked)) = (target, commit.parents.get(2)) {
                    self.add_stashed_untracked(root, untracked, &mut files)?;
                }
                Ok(ChangeDetails {
                    target: target.clone(),
                    short_id: commit.short_id,
                    subject: commit.subject,
                    body: self.commit_body(root, id)?,
                    author: commit.author,
                    author_email: commit.author_email,
                    date: commit.date,
                    parent_count: commit.parents.len(),
                    files,
                })
            }
        }
    }

    fn commit_message(&self, root: &Path, id: &str) -> Result<String, GitError> {
        let message = self.text(root, &["log", "-1", "--format=%B", id, "--"])?;
        Ok(message.trim_end().to_owned())
    }

    fn file_diff(
        &self,
        root: &Path,
        target: &ChangeTarget,
        path: &str,
        context: DiffContext,
    ) -> Result<Vec<DiffLine>, GitError> {
        // Full context shows the whole file.
        let context_args: &[&str] = match context {
            DiffContext::Changes => &[],
            DiffContext::FullFile => &[parse::FULL_FILE_CONTEXT],
        };
        // Include the old path of a renamed file so git can pair them.
        let old_path = self
            .change_details_old_path(root, target, path)
            .unwrap_or(None);
        let mut pathspec = vec!["--", path];
        if let Some(old_path) = old_path.as_deref() {
            pathspec.push(old_path);
        }
        let output = match target {
            ChangeTarget::WorkingTree | ChangeTarget::Comparison(_) => {
                if !self.untracked_files(root, Some(path))?.is_empty() {
                    let content = std::fs::read(root.join(path)).map_err(GitError::Io)?;
                    return Ok(parse::added_file_diff(&content));
                }
                let mut args = vec!["diff", "-M", "--no-ext-diff"];
                args.extend(context_args);
                match target {
                    ChangeTarget::Comparison(id) => args.push(id),
                    _ => args.extend(self.working_tree_base(root)?),
                }
                args.extend(pathspec);
                self.text(root, &args)?
            }
            ChangeTarget::Stash(id) => {
                let parents = self.parents(root, id)?;
                let base = parents.first().map_or("HEAD", String::as_str);
                let mut args = vec!["diff", "-M", "--no-ext-diff"];
                args.extend(context_args);
                args.extend([base, id]);
                args.extend(pathspec.iter().copied());
                let output = self.text(root, &args)?;
                match parents.get(2) {
                    // Not a tracked change: an untracked file the stash saved.
                    Some(untracked) if output.trim().is_empty() => {
                        let mut args = vec!["diff-tree", "-p", "--root", "--no-commit-id"];
                        args.extend(context_args);
                        args.extend([untracked.as_str(), "--", path]);
                        self.text(root, &args)?
                    }
                    _ => output,
                }
            }
            ChangeTarget::Commit(id) => match self.first_parent(root, id)? {
                Some(parent) => {
                    let mut args = vec!["diff", "-M", "--no-ext-diff"];
                    args.extend(context_args);
                    args.extend([parent.as_str(), id]);
                    args.extend(pathspec);
                    self.text(root, &args)?
                }
                None => {
                    let mut args = vec!["diff-tree", "-p", "--root", "-M", "--no-commit-id"];
                    args.extend(context_args);
                    args.push(id);
                    args.extend(pathspec);
                    self.text(root, &args)?
                }
            },
        };
        Ok(parse::parse_unified_diff(&output))
    }

    fn file_at_head(&self, root: &Path, path: &str) -> Result<Option<Vec<u8>>, GitError> {
        // `./` makes the path relative to `root`, not to the top of the
        // repository. `rev-parse` fails quietly when `HEAD` or the file in it
        // does not exist.
        let object = format!("HEAD:./{path}");
        let found = self
            .runner
            .run_raw(root, ["rev-parse", "--verify", "--quiet", object.as_str()])?;
        if !found.success() {
            return Ok(None);
        }
        let id = found.text();
        let id = id.trim();
        let blob = self.runner.run(root, ["cat-file", "blob", id])?;
        Ok(Some(blob.stdout))
    }
}

impl GitCli {
    /// Previous path of `path` if it was renamed within `target`.
    fn change_details_old_path(
        &self,
        root: &Path,
        target: &ChangeTarget,
        path: &str,
    ) -> Result<Option<String>, GitError> {
        let names = match target {
            ChangeTarget::WorkingTree => {
                let mut args = vec!["diff", "-M", "-z", "--name-status"];
                args.extend(self.working_tree_base(root)?);
                self.text(root, &args)?
            }
            ChangeTarget::Comparison(id) => {
                self.text(root, &["diff", "-M", "-z", "--name-status", id])?
            }
            ChangeTarget::Commit(id) | ChangeTarget::Stash(id) => {
                match self.first_parent(root, id)? {
                    Some(parent) => {
                        self.text(root, &["diff", "-M", "-z", "--name-status", &parent, id])?
                    }
                    None => return Ok(None),
                }
            }
        };
        Ok(parse::parse_name_status(&names)
            .map_err(unexpected("diff"))?
            .into_iter()
            .find(|file| file.path == path)
            .and_then(|file| file.old_path))
    }
}

/// Maps a failed repository lookup in `path` to the right [`GitError`].
fn classify_root_failure(path: &Path, output: GitOutput) -> GitError {
    let message = output.stderr;
    if message.contains("not a git repository") || message.contains("must be run in a work tree") {
        GitError::NotARepository(path.to_owned())
    } else {
        GitError::CommandFailed {
            command: "rev-parse".to_owned(),
            message,
        }
    }
}

/// Builds a mapper from a [`ParseError`] to [`GitError::UnexpectedOutput`].
fn unexpected(command: &'static str) -> impl Fn(ParseError) -> GitError {
    move |error| GitError::UnexpectedOutput {
        command: command.to_owned(),
        detail: error.0,
    }
}

/// `bytes` without trailing line breaks.
fn trim_newline(mut bytes: Vec<u8>) -> Vec<u8> {
    while matches!(bytes.last(), Some(b'\n' | b'\r')) {
        bytes.pop();
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn output(code: i32, stderr: &str) -> GitOutput {
        GitOutput {
            code: Some(code),
            stdout: Vec::new(),
            stderr: stderr.to_owned(),
        }
    }

    #[test]
    fn root_failures_are_classified() {
        let path = Path::new("dir");
        assert!(matches!(
            classify_root_failure(
                path,
                output(128, "fatal: not a git repository (or any parent)")
            ),
            GitError::NotARepository(_)
        ));
        assert!(matches!(
            classify_root_failure(
                path,
                output(128, "fatal: this operation must be run in a work tree")
            ),
            GitError::NotARepository(_)
        ));
        assert!(matches!(
            classify_root_failure(path, output(128, "fatal: detected dubious ownership")),
            GitError::CommandFailed { .. }
        ));
    }

    fn env_value(env: &[(&'static str, OsString)], name: &str) -> Option<OsString> {
        env.iter()
            .rev()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.clone())
    }

    #[test]
    fn unattended_commands_never_prompt() {
        let askpass = AskpassEnvironment {
            program: PathBuf::from("/app/cherry-git"),
            endpoint: "127.0.0.1:5000".into(),
            token: "secret".into(),
        };
        let env = GitCli::new().with_askpass(askpass).unattended_env();
        assert_eq!(env_value(&env, "GIT_TERMINAL_PROMPT"), Some("0".into()));
        assert_eq!(env_value(&env, "GIT_EDITOR"), Some("true".into()));
        assert_eq!(
            env_value(&env, "GIT_ASKPASS"),
            Some("/app/cherry-git".into())
        );
        assert_eq!(
            env_value(&env, crate::askpass::ENDPOINT_VARIABLE),
            Some(OsString::new())
        );
        assert!(
            !env.iter()
                .any(|(_, value)| value.to_string_lossy().contains("secret"))
        );
    }

    #[test]
    fn unattended_commands_without_askpass_still_disable_the_terminal_prompt() {
        let env = GitCli::new().unattended_env();
        assert_eq!(env_value(&env, "GIT_TERMINAL_PROMPT"), Some("0".into()));
        assert_eq!(env_value(&env, "GIT_ASKPASS"), None);
    }

    #[test]
    fn trailing_newlines_are_trimmed() {
        assert_eq!(trim_newline(b"/repo\r\n".to_vec()), b"/repo");
        assert_eq!(trim_newline(Vec::new()), b"");
    }

    #[test]
    fn parse_errors_name_the_command() {
        let error = unexpected("log")(ParseError("bad".to_owned()));
        assert_eq!(error.to_string(), "unexpected output from git log: bad");
    }

    #[test]
    fn missing_directory_is_reported_without_running_git() {
        let git = GitCli::with_program("cherry-git-no-such-git-binary");
        let missing = Path::new("cherry-git-missing-directory");
        assert!(matches!(
            git.resolve_root(missing),
            Err(GitError::MissingDirectory(_))
        ));
        assert!(matches!(
            git.current_branch(missing),
            Err(GitError::MissingDirectory(_))
        ));
    }
}
