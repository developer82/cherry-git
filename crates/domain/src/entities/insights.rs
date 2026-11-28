//! Raw facts read from a repository for the dashboard: the
//! [`InsightData`] entity and the records it holds.
//!
//! The insight services (`services::insights`) summarize them into a
//! report; nothing here is computed.

use crate::entities::repository::{AheadBehind, UpstreamState};
use crate::services::insights::calendar::LocalTime;

/// A person as git records them (after `.mailmap` is applied).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Identity {
    /// Display name.
    pub name: String,
    /// Email address, as written in the commit.
    pub email: String,
}

impl Identity {
    /// Creates an identity.
    #[must_use]
    pub fn new(name: impl Into<String>, email: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            email: email.into(),
        }
    }

    /// Key that groups the same person: the lowercase email, or the name
    /// when there is no email.
    #[must_use]
    pub fn key(&self) -> String {
        if self.email.trim().is_empty() {
            self.name.trim().to_lowercase()
        } else {
            self.email.trim().to_lowercase()
        }
    }
}

/// Lines a commit changed in one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStat {
    /// Path after the commit (the new path of a renamed file).
    pub path: String,
    /// Added lines; `None` for a binary file.
    pub added: Option<u32>,
    /// Deleted lines; `None` for a binary file.
    pub deleted: Option<u32>,
}

impl FileStat {
    /// Whether git reported the file as binary.
    #[must_use]
    pub fn is_binary(&self) -> bool {
        self.added.is_none() && self.deleted.is_none()
    }
}

/// One commit of the history, with its changed files.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommitRecord {
    /// Full commit id.
    pub id: String,
    /// Number of parents (2 or more for a merge).
    pub parent_count: usize,
    /// Author.
    pub author: Identity,
    /// Committer's email (differs from the author's after rebases,
    /// cherry-picks, and applied patches).
    pub committer_email: String,
    /// When the commit was authored, in the author's time zone.
    pub authored: LocalTime,
    /// First line of the message.
    pub subject: String,
    /// People named in `Co-authored-by` trailers.
    pub co_authors: Vec<Identity>,
    /// Changed files (empty for merges).
    pub files: Vec<FileStat>,
}

impl CommitRecord {
    /// Whether this is a merge commit.
    #[must_use]
    pub fn is_merge(&self) -> bool {
        self.parent_count > 1
    }

    /// Lines added across all text files.
    #[must_use]
    pub fn lines_added(&self) -> u64 {
        self.files
            .iter()
            .filter_map(|file| file.added)
            .map(u64::from)
            .sum()
    }

    /// Lines deleted across all text files.
    #[must_use]
    pub fn lines_deleted(&self) -> u64 {
        self.files
            .iter()
            .filter_map(|file| file.deleted)
            .map(u64::from)
            .sum()
    }

    /// Lines added plus lines deleted.
    #[must_use]
    pub fn lines_changed(&self) -> u64 {
        self.lines_added() + self.lines_deleted()
    }
}

/// A file in the `HEAD` tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedFile {
    /// Repository path with `/` separators.
    pub path: String,
    /// Size in bytes.
    pub size: u64,
    /// Whether Git LFS stores the file's content.
    pub lfs: bool,
}

/// A file version stored anywhere in the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlobRecord {
    /// A path the content was stored at.
    pub path: String,
    /// Size in bytes.
    pub size: u64,
}

/// A local or remote-tracking branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchRecord {
    /// Short name, e.g. `feature/x` or `origin/main`.
    pub name: String,
    /// Whether this is a remote-tracking branch.
    pub is_remote: bool,
    /// Whether this branch is checked out.
    pub is_head: bool,
    /// When the branch's tip commit was made (Unix seconds).
    pub last_commit_time: i64,
    /// Author of the tip commit.
    pub last_author: String,
    /// Upstream relationship (local branches only).
    pub upstream: UpstreamState,
    /// Whether the branch's commits are all in the default branch.
    pub merged: bool,
    /// Commits ahead of and behind the default branch, when compared.
    pub divergence: Option<AheadBehind>,
}

/// A tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagRecord {
    /// Tag name.
    pub name: String,
    /// When the tag (or the commit of a lightweight tag) was made.
    pub time: i64,
}

/// The newest tag reachable from `HEAD`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LatestTag {
    /// Tag name.
    pub name: String,
    /// Commits on `HEAD` made after it (unreleased work).
    pub commits_since: u32,
}

/// Object database totals (`git count-objects`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ObjectStats {
    /// Loose objects.
    pub loose_objects: u64,
    /// Bytes used by loose objects.
    pub loose_bytes: u64,
    /// Objects in packs.
    pub packed_objects: u64,
    /// Number of pack files.
    pub packs: u64,
    /// Bytes used by packs.
    pub pack_bytes: u64,
}

/// Signature state of a commit (`git log --format=%G?`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SignatureState {
    /// A good, trusted signature.
    Good,
    /// Signed, but the signature could not be verified (unknown key,
    /// expired key, missing tool).
    Unverified,
    /// A bad signature.
    Bad,
    /// Not signed.
    Unsigned,
}

/// Everything read from a repository for the dashboard.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InsightData {
    /// Commits reachable from `HEAD`, newest first (at most the loading
    /// limit).
    pub commits: Vec<CommitRecord>,
    /// Number of commits reachable from `HEAD`, even beyond the limit.
    pub total_commits: u64,
    /// Signature states of the newest commits (a sample).
    pub signatures: Vec<SignatureState>,
    /// Files in the `HEAD` tree.
    pub files: Vec<TrackedFile>,
    /// Largest file versions anywhere in the history, largest first.
    pub largest_blobs: Vec<BlobRecord>,
    /// Local and remote-tracking branches.
    pub branches: Vec<BranchRecord>,
    /// The branch others are compared with (e.g. `main`).
    pub default_branch: Option<String>,
    /// Tags.
    pub tags: Vec<TagRecord>,
    /// The newest tag reachable from `HEAD`.
    pub latest_tag: Option<LatestTag>,
    /// Object database totals.
    pub objects: ObjectStats,
}

impl InsightData {
    /// Whether some history commits were not loaded.
    #[must_use]
    pub fn is_truncated(&self) -> bool {
        (self.commits.len() as u64) < self.total_commits
    }
}

/// Lines of one file attributed to each author by `git blame`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlameRecord {
    /// Repository path.
    pub path: String,
    /// Authors and the number of lines they last changed.
    pub authors: Vec<(Identity, u32)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identities_group_by_case_insensitive_email_or_name() {
        assert_eq!(
            Identity::new("Ada", " Ada@Example.org ").key(),
            "ada@example.org"
        );
        assert_eq!(Identity::new(" Ada Lovelace ", "").key(), "ada lovelace");
    }

    #[test]
    fn commits_sum_text_lines_and_skip_binary_files() {
        let commit = CommitRecord {
            parent_count: 1,
            files: vec![
                FileStat {
                    path: "a.rs".to_owned(),
                    added: Some(10),
                    deleted: Some(2),
                },
                FileStat {
                    path: "logo.png".to_owned(),
                    added: None,
                    deleted: None,
                },
            ],
            ..CommitRecord::default()
        };
        assert_eq!(commit.lines_added(), 10);
        assert_eq!(commit.lines_deleted(), 2);
        assert_eq!(commit.lines_changed(), 12);
        assert!(!commit.is_merge());
        assert!(commit.files[1].is_binary());
        assert!(!commit.files[0].is_binary());
    }

    #[test]
    fn merges_have_several_parents() {
        let merge = CommitRecord {
            parent_count: 2,
            ..CommitRecord::default()
        };
        assert!(merge.is_merge());
    }

    #[test]
    fn data_is_truncated_when_fewer_commits_were_loaded() {
        let mut data = InsightData {
            commits: vec![CommitRecord::default()],
            total_commits: 1,
            ..InsightData::default()
        };
        assert!(!data.is_truncated());
        data.total_commits = 5;
        assert!(data.is_truncated());
    }
}
