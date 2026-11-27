//! [`RepositoryConfig`] through the git CLI: the shared `.gitconfig` is
//! read and edited with `git config --file`, so git's own quoting rules
//! apply and comments are kept.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use cherry_git_application::{ConfigEntry, ConfigScope, GitError, RepositoryConfig, ScopedEntry};
use cherry_git_domain::{SHARED_GITCONFIG_FILE_NAME, SHARED_GITCONFIG_INCLUDE_PATH};

use super::GitCli;
use super::runner;

/// git config exit code for "key not found" with `--unset`, `--get-all`.
const EXIT_NOT_FOUND: i32 = 1;
/// Value pattern (a regular expression) matching exactly
/// [`SHARED_GITCONFIG_INCLUDE_PATH`].
const SHARED_INCLUDE_PATTERN: &str = r"^\.\./\.gitconfig$";
/// git config exit code for "nothing to unset".
const EXIT_NOTHING_TO_UNSET: i32 = 5;

impl GitCli {
    fn shared_path(root: &Path) -> PathBuf {
        root.join(SHARED_GITCONFIG_FILE_NAME)
    }

    /// Runs `git config` and accepts the listed non-zero exit codes as
    /// success (returning `None`).
    fn config_command(
        &self,
        root: &Path,
        args: &[&str],
        accepted: &[i32],
    ) -> Result<Option<String>, GitError> {
        let output = self.runner.run_raw(root, args)?;
        match output.code {
            Some(0) => Ok(Some(output.text())),
            Some(code) if accepted.contains(&code) => Ok(None),
            _ => Err(GitError::CommandFailed {
                command: runner::subcommand(args),
                message: output.stderr,
            }),
        }
    }

    fn include_values(&self, root: &Path) -> Result<Vec<String>, GitError> {
        Ok(self
            .config_command(
                root,
                &["config", "--local", "--get-all", "include.path"],
                &[EXIT_NOT_FOUND],
            )?
            .map(|text| text.lines().map(str::to_owned).collect())
            .unwrap_or_default())
    }
}

impl RepositoryConfig for GitCli {
    fn shared_entries(&self, root: &Path) -> Result<Vec<ConfigEntry>, GitError> {
        let path = Self::shared_path(root);
        if !path.is_file() {
            return Ok(Vec::new());
        }
        let path = path.to_string_lossy();
        let text = self.text(root, &["config", "--file", &path, "--list", "-z"])?;
        Ok(parse_list(&text))
    }

    fn set_shared_value(
        &self,
        root: &Path,
        key: &str,
        value: Option<&str>,
    ) -> Result<(), GitError> {
        let path = Self::shared_path(root);
        let path = path.to_string_lossy();
        match value {
            Some(value) => {
                self.config_command(
                    root,
                    &["config", "--file", &path, "--replace-all", key, value],
                    &[],
                )?;
            }
            None => {
                self.config_command(
                    root,
                    &["config", "--file", &path, "--unset-all", key],
                    &[EXIT_NOTHING_TO_UNSET],
                )?;
            }
        }
        Ok(())
    }

    fn effective_entries(&self, root: &Path) -> Result<Vec<ScopedEntry>, GitError> {
        let text = self.text(
            root,
            &["config", "--list", "--show-scope", "--show-origin", "-z"],
        )?;
        let shared = std::fs::canonicalize(Self::shared_path(root)).ok();
        let mut origins: HashMap<String, bool> = HashMap::new();
        let mut is_shared = |origin: &str| {
            *origins.entry(origin.to_owned()).or_insert_with(|| {
                origin_file(origin).is_some_and(|file| {
                    shared.is_some() && std::fs::canonicalize(root.join(file)).ok() == shared
                })
            })
        };
        Ok(parse_scoped_list(&text)
            .into_iter()
            .map(|(scope, origin, entry)| ScopedEntry {
                scope: if is_shared(origin) {
                    ConfigScope::Shared
                } else {
                    scope
                },
                key: entry.key,
                value: entry.value,
            })
            .collect())
    }

    fn is_shared_included(&self, root: &Path) -> Result<bool, GitError> {
        Ok(self
            .include_values(root)?
            .iter()
            .any(|value| value == SHARED_GITCONFIG_INCLUDE_PATH))
    }

    fn include_shared(&self, root: &Path) -> Result<(), GitError> {
        if !self.is_shared_included(root)? {
            self.config_command(
                root,
                &[
                    "config",
                    "--local",
                    "--add",
                    "include.path",
                    SHARED_GITCONFIG_INCLUDE_PATH,
                ],
                &[],
            )?;
        }
        Ok(())
    }

    fn remove_shared_include(&self, root: &Path) -> Result<(), GitError> {
        self.config_command(
            root,
            &[
                "config",
                "--local",
                "--unset-all",
                "include.path",
                SHARED_INCLUDE_PATTERN,
            ],
            &[EXIT_NOTHING_TO_UNSET],
        )?;
        Ok(())
    }

    fn stage(&self, root: &Path, paths: &[&str]) -> Result<(), GitError> {
        let mut args = vec!["add", "--"];
        args.extend_from_slice(paths);
        self.text(root, &args)?;
        Ok(())
    }

    fn stage_removal(&self, root: &Path, paths: &[&str]) -> Result<(), GitError> {
        // `git add` refuses a deleted path git never tracked; `rm --cached
        // --ignore-unmatch` stages the deletion of tracked paths and skips
        // the rest.
        let mut args = vec!["rm", "--cached", "--quiet", "--ignore-unmatch", "--"];
        args.extend_from_slice(paths);
        self.text(root, &args)?;
        Ok(())
    }
}

/// Parses `git config --list -z`: `key\nvalue\0`, or `key\0` for a key
/// without a value.
fn parse_list(text: &str) -> Vec<ConfigEntry> {
    text.split('\0')
        .filter(|record| !record.is_empty())
        .map(|record| {
            let (key, value) = record.split_once('\n').unwrap_or((record, ""));
            ConfigEntry::new(key, value)
        })
        .collect()
}

/// Parses `git config --list --show-scope --show-origin -z`:
/// `scope\0origin\0key\nvalue\0` records.
fn parse_scoped_list(text: &str) -> Vec<(ConfigScope, &str, ConfigEntry)> {
    let fields: Vec<&str> = text.split('\0').collect();
    fields
        .chunks_exact(3)
        .map(|record| {
            let (key, value) = record[2].split_once('\n').unwrap_or((record[2], ""));
            (
                parse_scope(record[0]),
                record[1],
                ConfigEntry::new(key, value),
            )
        })
        .collect()
}

fn parse_scope(scope: &str) -> ConfigScope {
    match scope {
        "global" => ConfigScope::Global,
        "local" => ConfigScope::Local,
        "worktree" => ConfigScope::Worktree,
        "command" => ConfigScope::Command,
        // "system", and "unknown" for git's built-in defaults file.
        _ => ConfigScope::System,
    }
}

/// The file of a `file:<path>` origin.
fn origin_file(origin: &str) -> Option<&Path> {
    origin.strip_prefix("file:").map(Path::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_parses_values_and_bare_keys() {
        let entries = parse_list("pull.rebase\ntrue\0a.b\0c.d\nmulti\nline\0");
        assert_eq!(
            entries,
            [
                ConfigEntry::new("pull.rebase", "true"),
                ConfigEntry::new("a.b", ""),
                ConfigEntry::new("c.d", "multi\nline"),
            ]
        );
        assert!(parse_list("").is_empty());
    }

    #[test]
    fn scoped_list_parses_scope_origin_and_entry() {
        let text = "global\0file:/home/u/.gitconfig\0user.name\nAnn\0local\0file:.git/../.gitconfig\0pull.rebase\ntrue\0unknown\0file:/x\0a.b\0worktree\0file:w\0c.d\nv\0command\0command line:\0e.f\n1\0system\0file:/etc\0g.h\n2\0";
        let parsed = parse_scoped_list(text);
        let scopes: Vec<ConfigScope> = parsed.iter().map(|(scope, _, _)| *scope).collect();
        assert_eq!(
            scopes,
            [
                ConfigScope::Global,
                ConfigScope::Local,
                ConfigScope::System,
                ConfigScope::Worktree,
                ConfigScope::Command,
                ConfigScope::System,
            ]
        );
        assert_eq!(parsed[1].1, "file:.git/../.gitconfig");
        assert_eq!(parsed[1].2, ConfigEntry::new("pull.rebase", "true"));
        assert_eq!(parsed[2].2, ConfigEntry::new("a.b", ""));
    }

    #[test]
    fn origins_name_files() {
        assert_eq!(
            origin_file("file:.git/config"),
            Some(Path::new(".git/config"))
        );
        assert_eq!(origin_file("command line:"), None);
    }
}
