//! [`RepositoryInsightsSource`] for [`GitCli`]: the history, files, and
//! refs the repository dashboard summarizes.

use std::path::Path;

use cherry_git_application::{CancellationToken, GitError, RepositoryInsightsSource};
use cherry_git_domain::{
    BlameRecord, BlobRecord, BranchRecord, CommitRecord, LatestTag, ObjectStats, SignatureState,
    TagRecord, TrackedFile,
};

use super::insights_parse::{
    BRANCH_FORMAT, HISTORY_FORMAT, TAG_FORMAT, parse_blame, parse_blobs, parse_divergence,
    parse_history, parse_lfs_paths, parse_object_stats, parse_refs, parse_signatures, parse_tags,
    parse_tree,
};
use super::runner::RunOptions;
use super::{GitCli, unexpected};

/// Most local branches compared with the default branch (one git process
/// each); the newest are compared first.
const MAX_COMPARED_BRANCHES: usize = 30;

impl GitCli {
    /// Standard output of a cancellable command, optionally fed `input`.
    fn insight_bytes(
        &self,
        root: &Path,
        args: &[&str],
        cancel: &CancellationToken,
        input: Option<&[u8]>,
    ) -> Result<Vec<u8>, GitError> {
        self.runner
            .run_with(
                root,
                args,
                RunOptions {
                    env: &[],
                    cancel: Some(cancel),
                    input,
                },
            )
            .map(|output| output.stdout)
    }

    /// Whether the full ref name `reference` exists.
    fn ref_exists(&self, root: &Path, reference: &str) -> Result<bool, GitError> {
        let output = self
            .runner
            .run_raw(root, ["show-ref", "--verify", "--quiet", reference])?;
        Ok(output.success())
    }
}

impl RepositoryInsightsSource for GitCli {
    fn history(
        &self,
        root: &Path,
        limit: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<CommitRecord>, GitError> {
        if self.head_id(root).is_none() {
            // No commits yet.
            return Ok(Vec::new());
        }
        let max_count = format!("--max-count={limit}");
        let output = self.insight_bytes(
            root,
            &[
                "log",
                "HEAD",
                "--use-mailmap",
                "-M",
                "--numstat",
                "-z",
                "--no-color",
                &max_count,
                HISTORY_FORMAT,
            ],
            cancel,
            None,
        )?;
        parse_history(&output).map_err(unexpected("log"))
    }

    fn commit_count(&self, root: &Path) -> Result<u64, GitError> {
        if self.head_id(root).is_none() {
            return Ok(0);
        }
        let text = self.text(root, &["rev-list", "--count", "HEAD"])?;
        text.trim().parse().map_err(|_| GitError::UnexpectedOutput {
            command: "rev-list".to_owned(),
            detail: format!("bad count {text:?}"),
        })
    }

    fn signatures(
        &self,
        root: &Path,
        sample: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<SignatureState>, GitError> {
        if self.head_id(root).is_none() {
            return Ok(Vec::new());
        }
        let max_count = format!("--max-count={sample}");
        let output = self.insight_bytes(
            root,
            &["log", "HEAD", &max_count, "--format=%G?"],
            cancel,
            None,
        )?;
        Ok(parse_signatures(&String::from_utf8_lossy(&output)))
    }

    fn tracked_files(
        &self,
        root: &Path,
        cancel: &CancellationToken,
    ) -> Result<Vec<TrackedFile>, GitError> {
        if self.head_id(root).is_none() {
            return Ok(Vec::new());
        }
        let tree =
            self.insight_bytes(root, &["ls-tree", "-r", "-l", "-z", "HEAD"], cancel, None)?;
        let mut files = parse_tree(&tree).map_err(unexpected("ls-tree"))?;
        if files.is_empty() {
            return Ok(files);
        }
        let mut paths = Vec::new();
        for file in &files {
            paths.extend_from_slice(file.path.as_bytes());
            paths.push(0);
        }
        let attributes = self.insight_bytes(
            root,
            &["check-attr", "-z", "--stdin", "filter"],
            cancel,
            Some(&paths),
        )?;
        let lfs: std::collections::HashSet<String> =
            parse_lfs_paths(&attributes).into_iter().collect();
        for file in &mut files {
            file.lfs = lfs.contains(&file.path);
        }
        Ok(files)
    }

    fn largest_blobs(
        &self,
        root: &Path,
        limit: usize,
        cancel: &CancellationToken,
    ) -> Result<Vec<BlobRecord>, GitError> {
        if self.head_id(root).is_none() {
            return Ok(Vec::new());
        }
        let objects =
            self.insight_bytes(root, &["rev-list", "--objects", "--all"], cancel, None)?;
        let sizes = self.insight_bytes(
            root,
            &[
                "cat-file",
                "--batch-check=%(objecttype) %(objectsize) %(rest)",
            ],
            cancel,
            Some(&objects),
        )?;
        Ok(parse_blobs(&sizes, limit))
    }

    fn default_branch(&self, root: &Path) -> Result<Option<String>, GitError> {
        let remote_head = self.runner.run_raw(
            root,
            [
                "symbolic-ref",
                "--quiet",
                "--short",
                "refs/remotes/origin/HEAD",
            ],
        )?;
        if remote_head.success() {
            let remote = remote_head.text().trim().to_owned();
            let local = remote.strip_prefix("origin/").unwrap_or(&remote).to_owned();
            if self.ref_exists(root, &format!("refs/heads/{local}"))? {
                return Ok(Some(local));
            }
            if !remote.is_empty() {
                return Ok(Some(remote));
            }
        }
        for candidate in ["main", "master"] {
            if self.ref_exists(root, &format!("refs/heads/{candidate}"))? {
                return Ok(Some(candidate.to_owned()));
            }
        }
        let current = self
            .runner
            .run_raw(root, ["symbolic-ref", "--quiet", "--short", "HEAD"])?;
        Ok(current
            .success()
            .then(|| current.text().trim().to_owned())
            .filter(|name| !name.is_empty()))
    }

    fn branches(
        &self,
        root: &Path,
        default_branch: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<Vec<BranchRecord>, GitError> {
        let refs = self.text(
            root,
            &["for-each-ref", BRANCH_FORMAT, "refs/heads", "refs/remotes"],
        )?;
        let mut raw = parse_refs(&refs);
        let merged: std::collections::HashSet<String> = match default_branch {
            Some(default) => {
                let merged = format!("--merged={default}");
                self.text(
                    root,
                    &["for-each-ref", &merged, "--format=%(refname)", "refs/heads"],
                )?
                .lines()
                .map(str::to_owned)
                .collect()
            }
            None => std::collections::HashSet::new(),
        };
        // Compare the newest local branches with the default branch.
        raw.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.name.cmp(&b.name)));
        let mut compared = 0;
        let mut branches = Vec::with_capacity(raw.len());
        for branch in raw {
            let is_remote = branch.full_name.starts_with("refs/remotes/");
            let divergence = match default_branch {
                Some(default)
                    if !is_remote && branch.name != default && compared < MAX_COMPARED_BRANCHES =>
                {
                    compared += 1;
                    let range = format!("{default}...{}", branch.full_name);
                    let output = self.insight_bytes(
                        root,
                        &["rev-list", "--left-right", "--count", &range],
                        cancel,
                        None,
                    )?;
                    parse_divergence(&String::from_utf8_lossy(&output))
                }
                _ => None,
            };
            branches.push(BranchRecord {
                merged: merged.contains(&branch.full_name),
                name: branch.name,
                is_remote,
                is_head: branch.is_head,
                last_commit_time: branch.time,
                last_author: branch.author,
                upstream: branch.upstream,
                divergence,
            });
        }
        Ok(branches)
    }

    fn tags(&self, root: &Path) -> Result<Vec<TagRecord>, GitError> {
        Ok(parse_tags(
            &self.text(root, &["for-each-ref", TAG_FORMAT, "refs/tags"])?,
        ))
    }

    fn latest_tag(&self, root: &Path) -> Result<Option<LatestTag>, GitError> {
        let describe = self
            .runner
            .run_raw(root, ["describe", "--tags", "--abbrev=0", "HEAD"])?;
        if !describe.success() {
            // No tag is reachable (or there are no commits).
            return Ok(None);
        }
        let name = describe.text().trim().to_owned();
        if name.is_empty() {
            return Ok(None);
        }
        let range = format!("refs/tags/{name}..HEAD");
        let count = self.text(root, &["rev-list", "--count", &range])?;
        Ok(Some(LatestTag {
            name,
            commits_since: count.trim().parse().unwrap_or(0),
        }))
    }

    fn object_stats(&self, root: &Path) -> Result<ObjectStats, GitError> {
        Ok(parse_object_stats(
            &self.text(root, &["count-objects", "-v"])?,
        ))
    }

    fn blame(
        &self,
        root: &Path,
        path: &str,
        cancel: &CancellationToken,
    ) -> Result<BlameRecord, GitError> {
        let output = self.insight_bytes(
            root,
            &["blame", "--line-porcelain", "-w", "HEAD", "--", path],
            cancel,
            None,
        )?;
        Ok(parse_blame(path, &output))
    }
}
