//! Tells changes of files git ignores (build output, dependencies) from
//! those that matter, for the repository watcher.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use crate::git::{GitRunner, RunOptions};

/// Asks git which paths it ignores, and remembers the ignored folders, so a
/// build writing thousands of files into one starts git once.
pub(crate) struct IgnoredPaths {
    git: GitRunner,
    root: PathBuf,
    /// Folders known to be ignored with everything in them.
    folders: HashSet<PathBuf>,
}

impl IgnoredPaths {
    pub(crate) fn new(git: GitRunner, root: PathBuf) -> Self {
        Self {
            git,
            root,
            folders: HashSet::new(),
        }
    }

    /// Forgets the known folders: what is ignored may have changed.
    pub(crate) fn forget(&mut self) {
        self.folders.clear();
    }

    /// Whether `path` is in a folder known to be ignored.
    pub(crate) fn is_known(&self, path: &Path) -> bool {
        !self.folders.is_empty()
            && path
                .ancestors()
                .take_while(|folder| *folder != self.root)
                .any(|folder| self.folders.contains(folder))
    }

    /// Whether git ignores every one of `paths`. A tracked file is never
    /// ignored, whatever the patterns say. `false` when git cannot tell.
    pub(crate) fn all_ignored(&mut self, paths: &HashSet<PathBuf>) -> bool {
        // The folders are asked about too, to remember the ignored ones.
        let mut asked = HashSet::new();
        for path in paths {
            for part in path.ancestors().take_while(|part| *part != self.root) {
                if !asked.insert(part) {
                    break;
                }
            }
        }
        let mut input = Vec::new();
        for path in &asked {
            let Some(name) = git_path(&self.root, path) else {
                return false;
            };
            // A name starting with ":" would have a special meaning alone.
            input.extend_from_slice(b"./");
            input.extend_from_slice(name.as_bytes());
            input.push(0);
        }
        let options = RunOptions {
            input: Some(&input),
            ..RunOptions::default()
        };
        let output = match self.git.run_raw_with(
            &self.root,
            // The runner's literal pathspecs are refused by this command.
            ["--no-literal-pathspecs", "check-ignore", "-z", "--stdin"].map(OsStr::new),
            options,
        ) {
            // 1: none of them is ignored.
            Ok(output) if matches!(output.code, Some(0 | 1)) => output,
            Ok(output) => {
                tracing::debug!(error = output.stderr, "git could not tell ignored files");
                return false;
            }
            Err(error) => {
                tracing::debug!(%error, "could not ask git for ignored files");
                return false;
            }
        };
        let text = output.text();
        let ignored: HashSet<PathBuf> = text
            .split('\0')
            .filter(|name| !name.is_empty())
            .map(|name| self.root.join(name))
            .collect();
        // Git lists a folder only when nothing in it is tracked.
        self.folders.extend(
            ignored
                .iter()
                .filter(|path| path.is_dir() && !path.is_symlink())
                .cloned(),
        );
        paths.iter().all(|path| ignored.contains(path))
    }
}

/// `path` relative to `root` with `/` between folders, as git names it;
/// `None` for names that are not UTF-8 and for `root` itself.
fn git_path(root: &Path, path: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = path
        .strip_prefix(root)
        .ok()?
        .components()
        .map(|part| match part {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect();
    parts
        .filter(|parts| !parts.is_empty())
        .map(|parts| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn git(root: &Path, args: &[&str]) {
        let output = GitRunner::new("git".into()).run_raw(root, args).unwrap();
        assert!(output.success(), "{}", output.stderr);
    }

    fn write(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }

    /// A repository ignoring `target/` and `*.log`.
    fn repository() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(dir.path()).unwrap();
        git(&root, &["init", "-q"]);
        fs::write(root.join(".gitignore"), "target/\n*.log\n").unwrap();
        write(&root.join("target/debug/app"));
        write(&root.join("src/main.rs"));
        write(&root.join("src/run.log"));
        (dir, root)
    }

    fn paths(root: &Path, names: &[&str]) -> HashSet<PathBuf> {
        names.iter().map(|name| root.join(name)).collect()
    }

    fn ignored(root: &Path) -> IgnoredPaths {
        IgnoredPaths::new(GitRunner::new("git".into()), root.to_owned())
    }

    #[test]
    fn ignored_files_are_told_from_the_others() {
        let (_dir, root) = repository();
        let mut known = ignored(&root);
        assert!(known.all_ignored(&paths(&root, &["target/debug/app", "src/run.log"])));
        assert!(!known.all_ignored(&paths(&root, &["target/debug/app", "src/main.rs"])));
        assert!(!known.all_ignored(&paths(&root, &["src/main.rs"])));
    }

    #[test]
    fn ignored_folders_are_remembered_until_forgotten() {
        let (_dir, root) = repository();
        let mut known = ignored(&root);
        let other = root.join("target/release/other");
        assert!(!known.is_known(&other));
        known.all_ignored(&paths(&root, &["target/debug/app", "src/run.log"]));
        assert!(known.is_known(&other));
        assert!(known.is_known(&root.join("target")));
        assert!(!known.is_known(&root.join("src/main.rs")));
        known.forget();
        assert!(!known.is_known(&other));
    }

    #[test]
    fn tracked_files_in_ignored_folders_matter() {
        let (_dir, root) = repository();
        write(&root.join("target/kept"));
        git(&root, &["add", "-f", "target/kept"]);
        let mut known = ignored(&root);
        assert!(known.all_ignored(&paths(&root, &["target/debug/app"])));
        assert!(!known.is_known(&root.join("target/kept")));
        assert!(!known.all_ignored(&paths(&root, &["target/kept"])));
    }

    #[test]
    #[cfg(unix)] // Windows allows neither character in a name.
    fn names_with_special_characters_are_taken_literally() {
        let (_dir, root) = repository();
        let mut known = ignored(&root);
        assert!(known.all_ignored(&paths(&root, &[":a.log", ":(top)*.log"])));
        assert!(!known.all_ignored(&paths(&root, &["*", ":!b"])));
    }

    #[test]
    fn without_an_answer_every_change_matters() {
        let (_dir, root) = repository();
        let app = paths(&root, &["target/debug/app"]);
        let missing = GitRunner::new("cherry-git-no-such-git-binary".into());
        assert!(!IgnoredPaths::new(missing, root.clone()).all_ignored(&app));
        let outside = tempfile::tempdir().unwrap();
        let outside = fs::canonicalize(outside.path()).unwrap();
        assert!(!ignored(&outside).all_ignored(&paths(&outside, &["a"])));
        assert!(!ignored(&root).all_ignored(&paths(&outside, &["a"])));
    }
}
