//! [`ConflictResolution`] for [`GitCli`]: conflicted files and resolving
//! them.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use cherry_git_application::{ConflictResolution, GitError};
use cherry_git_domain::{ConflictKind, ConflictSide, ConflictedFile};

use super::GitCli;

/// Largest conflicted file shown as text; bigger ones are resolved by
/// choosing a side.
pub(crate) const MAX_CONFLICT_TEXT_BYTES: u64 = 2 * 1024 * 1024;

/// Index stages present for one unmerged path: 1 base, 2 ours, 3 theirs.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stages {
    pub base: bool,
    pub ours: bool,
    pub theirs: bool,
}

/// Parses `git ls-files -u -z` (`<mode> <id> <stage>\t<path>` records).
pub(crate) fn parse_unmerged(output: &str) -> BTreeMap<String, Stages> {
    let mut paths: BTreeMap<String, Stages> = BTreeMap::new();
    for record in output.split('\0').filter(|record| !record.is_empty()) {
        let Some((info, path)) = record.split_once('\t') else {
            continue;
        };
        let stages = paths.entry(path.to_owned()).or_default();
        match info.split_whitespace().nth(2) {
            Some("1") => stages.base = true,
            Some("2") => stages.ours = true,
            Some("3") => stages.theirs = true,
            _ => {}
        }
    }
    paths
}

/// The conflict kind from the stages, before looking at the content.
fn kind_from_stages(stages: Stages) -> ConflictKind {
    match (stages.ours, stages.theirs) {
        (false, _) => ConflictKind::DeletedByUs,
        (_, false) => ConflictKind::DeletedByThem,
        _ => ConflictKind::Content,
    }
}

/// Whether `content` can be shown as text in the resolver.
fn is_text(content: &[u8]) -> bool {
    !content.contains(&0) && std::str::from_utf8(content).is_ok()
}

/// `root/path` for a repository-relative `path` from git; rejects absolute
/// paths and `..` so a malformed path cannot leave the repository.
fn file_in(root: &Path, path: &str) -> Result<PathBuf, GitError> {
    let relative = Path::new(path);
    if path.is_empty()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(GitError::CommandFailed {
            command: "checkout".to_owned(),
            message: format!("invalid path {path:?}"),
        });
    }
    Ok(root.join(relative))
}

impl GitCli {
    fn unmerged(
        &self,
        root: &Path,
        path: Option<&str>,
    ) -> Result<BTreeMap<String, Stages>, GitError> {
        let mut args = vec!["ls-files", "-u", "-z", "--"];
        args.extend(path);
        Ok(parse_unmerged(&self.text(root, &args)?))
    }

    fn mark_resolved(&self, root: &Path, path: &str) -> Result<(), GitError> {
        self.runner.run(root, ["add", "--", path]).map(|_| ())
    }
}

impl ConflictResolution for GitCli {
    fn conflicted_files(&self, root: &Path) -> Result<Vec<ConflictedFile>, GitError> {
        self.unmerged(root, None)?
            .into_iter()
            .map(|(path, stages)| {
                let mut kind = kind_from_stages(stages);
                if kind == ConflictKind::Content {
                    let file = file_in(root, &path)?;
                    let readable = std::fs::metadata(&file)
                        .is_ok_and(|metadata| metadata.len() <= MAX_CONFLICT_TEXT_BYTES)
                        && std::fs::read(&file).is_ok_and(|content| is_text(&content));
                    if !readable {
                        kind = ConflictKind::Binary;
                    }
                }
                Ok(ConflictedFile { path, kind })
            })
            .collect()
    }

    fn read_conflict(&self, root: &Path, path: &str) -> Result<String, GitError> {
        let file = file_in(root, path)?;
        let metadata = std::fs::metadata(&file).map_err(GitError::Io)?;
        if metadata.len() > MAX_CONFLICT_TEXT_BYTES {
            return Err(GitError::UnexpectedOutput {
                command: "read".to_owned(),
                detail: "file is too large to show".to_owned(),
            });
        }
        std::fs::read_to_string(&file).map_err(GitError::Io)
    }

    fn resolve_with_text(&self, root: &Path, path: &str, text: &str) -> Result<(), GitError> {
        std::fs::write(file_in(root, path)?, text).map_err(GitError::Io)?;
        self.mark_resolved(root, path)
    }

    fn resolve_with_side(
        &self,
        root: &Path,
        path: &str,
        side: ConflictSide,
    ) -> Result<(), GitError> {
        file_in(root, path)?;
        let stages = self
            .unmerged(root, Some(path))?
            .remove(path)
            .unwrap_or_default();
        let keep = match side {
            ConflictSide::Ours if stages.ours => Some("--ours"),
            ConflictSide::Theirs if stages.theirs => Some("--theirs"),
            // The chosen side deleted the file, or the user deletes it.
            _ => None,
        };
        match keep {
            Some(flag) => {
                self.runner.run(root, ["checkout", flag, "--", path])?;
                self.mark_resolved(root, path)
            }
            None => self
                .runner
                .run(root, ["rm", "--quiet", "--force", "--", path])
                .map(|_| ()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unmerged_records_are_grouped_by_path() {
        let output = [
            "100644 a 1\tboth.txt",
            "100644 b 2\tboth.txt",
            "100644 c 3\tboth.txt",
            "100644 d 1\tgone.txt",
            "100644 e 3\tgone.txt",
            "junk",
            "",
        ]
        .join("\0");
        let paths = parse_unmerged(&output);
        assert_eq!(
            paths["both.txt"],
            Stages {
                base: true,
                ours: true,
                theirs: true
            }
        );
        assert_eq!(kind_from_stages(paths["both.txt"]), ConflictKind::Content);
        assert_eq!(
            kind_from_stages(paths["gone.txt"]),
            ConflictKind::DeletedByUs
        );
        let theirs_deleted = Stages {
            base: true,
            ours: true,
            theirs: false,
        };
        assert_eq!(
            kind_from_stages(theirs_deleted),
            ConflictKind::DeletedByThem
        );
        assert_eq!(paths.len(), 2);
    }

    #[test]
    fn text_excludes_nul_bytes_and_invalid_utf8() {
        assert!(is_text(b"plain\n"));
        assert!(!is_text(b"a\0b"));
        assert!(!is_text(&[0xff, 0xfe]));
    }

    #[test]
    fn paths_must_stay_inside_the_repository() {
        let root = Path::new("/repo");
        assert_eq!(file_in(root, "a/b.txt").unwrap(), root.join("a/b.txt"));
        for bad in ["", "../x", "a/../../x", "/etc/passwd", "./a"] {
            assert!(file_in(root, bad).is_err(), "{bad}");
        }
    }
}
