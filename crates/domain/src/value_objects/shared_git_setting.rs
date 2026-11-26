//! The git settings a repository may share through its committed
//! `.gitconfig`, and the safety classification of every other key.
//!
//! Git never reads a committed file on its own: a clone applies it through
//! `include.path`. Because git configuration can name programs to run
//! (`core.fsmonitor`, `core.sshCommand`, `!` aliases, filter drivers, …),
//! Cherry Git edits only the allow-listed keys below and warns about any
//! other key it finds before a clone applies the file.

use std::fmt;

/// Prefix of every section Cherry Git stores its own data in.
pub const CHERRY_GIT_SECTION_PREFIX: &str = "cherrygit";

/// File name of the shared git configuration, at the repository root.
pub const SHARED_GITCONFIG_FILE_NAME: &str = ".gitconfig";

/// The `include.path` value a clone adds to `.git/config` to apply the
/// shared file (relative paths resolve from the `.git` directory).
pub const SHARED_GITCONFIG_INCLUDE_PATH: &str = "../.gitconfig";

/// The `.gitconfig` Cherry Git writes when a repository enables shared
/// settings and has none yet.
pub const DEFAULT_SHARED_GITCONFIG: &str = "\
# Shared Git settings for this repository.
# Git applies this file only after each clone opts in with:
#   git config --local include.path ../.gitconfig
# Cherry Git offers to do this when it opens the repository.
# Sections named cherrygit* hold Cherry Git data; Git ignores them.
[cherrygit]
\tversion = 1
";

/// How settings are grouped on the repository settings page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingGroup {
    /// Pull, push, and fetch behavior.
    Sync,
    /// Merge and rebase behavior.
    MergeRebase,
    /// Diff and blame output.
    DiffBlame,
    /// Commit template, submodules, and line endings.
    CommitMisc,
}

/// What values a setting accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKind {
    /// `true` or `false`.
    Bool,
    /// One of a fixed list of values.
    Choice(&'static [&'static str]),
    /// A path relative to the repository root, inside it.
    RepoPath,
}

/// Why a value cannot be stored for a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SharedValueError {
    /// A boolean setting got something other than a boolean.
    NotBoolean,
    /// The value is not one of the setting's choices.
    UnknownChoice,
    /// The path is empty, absolute, home-relative, or leaves the repository.
    InvalidPath,
}

impl fmt::Display for SharedValueError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotBoolean => "value must be true or false",
            Self::UnknownChoice => "value is not one of the allowed choices",
            Self::InvalidPath => "path must be relative and stay inside the repository",
        })
    }
}

impl std::error::Error for SharedValueError {}

/// A git setting the repository may share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SharedGitSetting {
    /// `pull.rebase`
    PullRebase,
    /// `pull.ff`
    PullFastForward,
    /// `fetch.prune`
    FetchPrune,
    /// `fetch.pruneTags`
    FetchPruneTags,
    /// `push.autoSetupRemote`
    PushAutoSetupRemote,
    /// `push.followTags`
    PushFollowTags,
    /// `merge.ff`
    MergeFastForward,
    /// `merge.conflictStyle`
    MergeConflictStyle,
    /// `rebase.autoStash`
    RebaseAutoStash,
    /// `rebase.updateRefs`
    RebaseUpdateRefs,
    /// `rerere.enabled`
    RerereEnabled,
    /// `diff.algorithm`
    DiffAlgorithm,
    /// `diff.colorMoved`
    DiffColorMoved,
    /// `blame.ignoreRevsFile`
    BlameIgnoreRevsFile,
    /// `commit.template`
    CommitTemplate,
    /// `submodule.recurse`
    SubmoduleRecurse,
    /// `core.autocrlf`
    CoreAutocrlf,
}

const FAST_FORWARD: &[&str] = &["true", "false", "only"];

impl SharedGitSetting {
    /// Every shareable setting, in display order.
    pub const ALL: [Self; 17] = [
        Self::PullRebase,
        Self::PullFastForward,
        Self::FetchPrune,
        Self::FetchPruneTags,
        Self::PushAutoSetupRemote,
        Self::PushFollowTags,
        Self::MergeFastForward,
        Self::MergeConflictStyle,
        Self::RebaseAutoStash,
        Self::RebaseUpdateRefs,
        Self::RerereEnabled,
        Self::DiffAlgorithm,
        Self::DiffColorMoved,
        Self::BlameIgnoreRevsFile,
        Self::CommitTemplate,
        Self::SubmoduleRecurse,
        Self::CoreAutocrlf,
    ];

    /// The git key, in git's canonical spelling.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::PullRebase => "pull.rebase",
            Self::PullFastForward => "pull.ff",
            Self::FetchPrune => "fetch.prune",
            Self::FetchPruneTags => "fetch.pruneTags",
            Self::PushAutoSetupRemote => "push.autoSetupRemote",
            Self::PushFollowTags => "push.followTags",
            Self::MergeFastForward => "merge.ff",
            Self::MergeConflictStyle => "merge.conflictStyle",
            Self::RebaseAutoStash => "rebase.autoStash",
            Self::RebaseUpdateRefs => "rebase.updateRefs",
            Self::RerereEnabled => "rerere.enabled",
            Self::DiffAlgorithm => "diff.algorithm",
            Self::DiffColorMoved => "diff.colorMoved",
            Self::BlameIgnoreRevsFile => "blame.ignoreRevsFile",
            Self::CommitTemplate => "commit.template",
            Self::SubmoduleRecurse => "submodule.recurse",
            Self::CoreAutocrlf => "core.autocrlf",
        }
    }

    /// The setting for `key`. Section and variable names compare without
    /// case, as git does.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|setting| setting.key().eq_ignore_ascii_case(key))
    }

    /// The page group the setting is shown in.
    #[must_use]
    pub const fn group(self) -> SettingGroup {
        match self {
            Self::PullRebase
            | Self::PullFastForward
            | Self::FetchPrune
            | Self::FetchPruneTags
            | Self::PushAutoSetupRemote
            | Self::PushFollowTags => SettingGroup::Sync,
            Self::MergeFastForward
            | Self::MergeConflictStyle
            | Self::RebaseAutoStash
            | Self::RebaseUpdateRefs
            | Self::RerereEnabled => SettingGroup::MergeRebase,
            Self::DiffAlgorithm | Self::DiffColorMoved | Self::BlameIgnoreRevsFile => {
                SettingGroup::DiffBlame
            }
            Self::CommitTemplate | Self::SubmoduleRecurse | Self::CoreAutocrlf => {
                SettingGroup::CommitMisc
            }
        }
    }

    /// The values the setting accepts.
    #[must_use]
    pub const fn kind(self) -> SettingKind {
        match self {
            Self::FetchPrune
            | Self::FetchPruneTags
            | Self::PushAutoSetupRemote
            | Self::PushFollowTags
            | Self::RebaseAutoStash
            | Self::RebaseUpdateRefs
            | Self::RerereEnabled
            | Self::SubmoduleRecurse => SettingKind::Bool,
            Self::PullRebase => SettingKind::Choice(&["false", "true", "merges"]),
            Self::PullFastForward | Self::MergeFastForward => SettingKind::Choice(FAST_FORWARD),
            Self::MergeConflictStyle => SettingKind::Choice(&["merge", "diff3", "zdiff3"]),
            Self::DiffAlgorithm => {
                SettingKind::Choice(&["myers", "minimal", "patience", "histogram"])
            }
            Self::DiffColorMoved => {
                SettingKind::Choice(&["no", "default", "plain", "blocks", "zebra", "dimmed-zebra"])
            }
            Self::CoreAutocrlf => SettingKind::Choice(&["false", "true", "input"]),
            Self::BlameIgnoreRevsFile | Self::CommitTemplate => SettingKind::RepoPath,
        }
    }

    /// The value Cherry Git suggests for teams, if it has an opinion.
    #[must_use]
    pub const fn recommended(self) -> Option<&'static str> {
        match self {
            Self::PullRebase
            | Self::FetchPrune
            | Self::PushAutoSetupRemote
            | Self::RebaseAutoStash
            | Self::RebaseUpdateRefs
            | Self::RerereEnabled => Some("true"),
            Self::MergeConflictStyle => Some("zdiff3"),
            Self::DiffAlgorithm => Some("histogram"),
            Self::DiffColorMoved => Some("zebra"),
            Self::BlameIgnoreRevsFile => Some(".git-blame-ignore-revs"),
            Self::PullFastForward
            | Self::FetchPruneTags
            | Self::PushFollowTags
            | Self::MergeFastForward
            | Self::CommitTemplate
            | Self::SubmoduleRecurse
            | Self::CoreAutocrlf => None,
        }
    }

    /// Checks `value` and returns it in canonical form (booleans become
    /// `true`/`false`, choices lowercase).
    ///
    /// # Errors
    ///
    /// The value does not fit the setting's [`SettingKind`].
    pub fn normalize(self, value: &str) -> Result<String, SharedValueError> {
        let trimmed = value.trim();
        match self.kind() {
            SettingKind::Bool => parse_bool(trimmed)
                .map(|flag| flag.to_string())
                .ok_or(SharedValueError::NotBoolean),
            SettingKind::Choice(choices) => {
                let lower = trimmed.to_ascii_lowercase();
                // Git accepts boolean spellings for true/false choices.
                let lower = match parse_bool(&lower) {
                    Some(flag) if choices.contains(&"true") => flag.to_string(),
                    _ => lower,
                };
                if choices.contains(&lower.as_str()) {
                    Ok(lower)
                } else {
                    Err(SharedValueError::UnknownChoice)
                }
            }
            SettingKind::RepoPath => {
                if is_repo_relative(trimmed) {
                    Ok(trimmed.replace('\\', "/"))
                } else {
                    Err(SharedValueError::InvalidPath)
                }
            }
        }
    }
}

/// Git's boolean spellings.
fn parse_bool(text: &str) -> Option<bool> {
    match text.to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

/// Whether `path` is relative and cannot leave the repository.
fn is_repo_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.starts_with('\\')
        && !path.starts_with('~')
        && !path.contains(':')
        && !path.chars().any(char::is_control)
        && path.split(['/', '\\']).all(|part| part != "..")
}

/// How Cherry Git treats a key found in a shared `.gitconfig`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyClass {
    /// An allow-listed setting.
    Shareable(SharedGitSetting),
    /// Cherry Git's own data (a `cherrygit*` section); git ignores it.
    CherryGit,
    /// Not allow-listed: shown to the user before the file is applied.
    Unreviewed {
        /// The key can make git run a program or load more configuration.
        runs_commands: bool,
    },
}

/// Classifies a key as `git config --list` prints it
/// (`section[.subsection].name`).
#[must_use]
pub fn classify_key(key: &str) -> KeyClass {
    if let Some(setting) = SharedGitSetting::from_key(key) {
        return KeyClass::Shareable(setting);
    }
    let lower = key.to_ascii_lowercase();
    let section = lower.split('.').next().unwrap_or_default();
    if section.starts_with(CHERRY_GIT_SECTION_PREFIX) {
        return KeyClass::CherryGit;
    }
    KeyClass::Unreviewed {
        runs_commands: runs_commands(&lower),
    }
}

/// Whether a (lowercased) key can make git execute something or read more
/// configuration.
fn runs_commands(key: &str) -> bool {
    const EXACT: &[&str] = &[
        "core.fsmonitor",
        "core.hookspath",
        "core.sshcommand",
        "core.editor",
        "core.pager",
        "core.askpass",
        "core.gitproxy",
        "core.worktree",
        "sequence.editor",
        "gpg.program",
        "gpg.ssh.program",
        "gpg.x509.program",
        "uploadpack.packobjectshook",
        "protocol.allow",
    ];
    const PREFIXES: &[&str] = &[
        "alias.",
        "include",
        "filter.",
        "credential",
        "url.",
        "http.",
        "remote.",
        "protocol.",
        "pager.",
    ];
    const SUFFIXES: &[&str] = &[
        ".textconv",
        ".command",
        ".driver",
        ".cmd",
        ".tool",
        ".path",
        ".program",
        ".helper",
        ".receivepack",
        ".uploadpack",
        ".proxy",
    ];
    EXACT.contains(&key)
        || PREFIXES.iter().any(|prefix| key.starts_with(prefix))
        || SUFFIXES.iter().any(|suffix| key.ends_with(suffix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_round_trips_through_its_key() {
        for setting in SharedGitSetting::ALL {
            assert_eq!(SharedGitSetting::from_key(setting.key()), Some(setting));
        }
    }

    #[test]
    fn keys_compare_without_case() {
        assert_eq!(
            SharedGitSetting::from_key("merge.conflictstyle"),
            Some(SharedGitSetting::MergeConflictStyle)
        );
        assert_eq!(SharedGitSetting::from_key("user.name"), None);
    }

    #[test]
    fn every_group_has_settings() {
        for group in [
            SettingGroup::Sync,
            SettingGroup::MergeRebase,
            SettingGroup::DiffBlame,
            SettingGroup::CommitMisc,
        ] {
            assert!(SharedGitSetting::ALL.iter().any(|s| s.group() == group));
        }
    }

    #[test]
    fn recommended_values_are_valid() {
        for setting in SharedGitSetting::ALL {
            if let Some(value) = setting.recommended() {
                assert_eq!(setting.normalize(value).as_deref(), Ok(value));
            }
        }
    }

    #[test]
    fn booleans_accept_git_spellings() {
        let setting = SharedGitSetting::FetchPrune;
        assert_eq!(setting.normalize("yes").as_deref(), Ok("true"));
        assert_eq!(setting.normalize(" Off ").as_deref(), Ok("false"));
        assert_eq!(setting.normalize("1").as_deref(), Ok("true"));
        assert_eq!(
            setting.normalize("maybe"),
            Err(SharedValueError::NotBoolean)
        );
    }

    #[test]
    fn choices_are_lowercased_and_checked() {
        let setting = SharedGitSetting::DiffAlgorithm;
        assert_eq!(setting.normalize("Histogram").as_deref(), Ok("histogram"));
        assert_eq!(
            setting.normalize("fast"),
            Err(SharedValueError::UnknownChoice)
        );
    }

    #[test]
    fn boolean_choices_accept_boolean_spellings() {
        let setting = SharedGitSetting::PullRebase;
        assert_eq!(setting.normalize("yes").as_deref(), Ok("true"));
        assert_eq!(setting.normalize("merges").as_deref(), Ok("merges"));
        // `merge.conflictStyle` has no true/false choice.
        assert_eq!(
            SharedGitSetting::MergeConflictStyle.normalize("yes"),
            Err(SharedValueError::UnknownChoice)
        );
    }

    #[test]
    fn paths_must_stay_in_the_repository() {
        let setting = SharedGitSetting::CommitTemplate;
        assert_eq!(
            setting.normalize("docs\\template.txt").as_deref(),
            Ok("docs/template.txt")
        );
        for bad in [
            "",
            "/etc/passwd",
            "~/t",
            "../t",
            "a/../../t",
            "C:\\t",
            "\\\\s\\t",
        ] {
            assert_eq!(
                setting.normalize(bad),
                Err(SharedValueError::InvalidPath),
                "{bad}"
            );
        }
    }

    #[test]
    fn classify_recognises_shareable_and_cherry_git_keys() {
        assert_eq!(
            classify_key("pull.rebase"),
            KeyClass::Shareable(SharedGitSetting::PullRebase)
        );
        assert_eq!(classify_key("cherrygit.version"), KeyClass::CherryGit);
        assert_eq!(
            classify_key("cherrygit-tag-folder.Releases/2026.tag"),
            KeyClass::CherryGit
        );
    }

    #[test]
    fn classify_flags_command_capable_keys() {
        for key in [
            "core.fsmonitor",
            "core.hooksPath",
            "core.sshCommand",
            "alias.st",
            "include.path",
            "includeIf.gitdir:~/.path",
            "filter.lfs.clean",
            "diff.word.textconv",
            "merge.ours.driver",
            "credential.helper",
            "url.https://x/.insteadOf",
        ] {
            assert_eq!(
                classify_key(key),
                KeyClass::Unreviewed {
                    runs_commands: true
                },
                "{key}"
            );
        }
    }

    #[test]
    fn classify_marks_harmless_unknown_keys_unreviewed() {
        assert_eq!(
            classify_key("color.ui"),
            KeyClass::Unreviewed {
                runs_commands: false
            }
        );
    }

    #[test]
    fn errors_describe_themselves() {
        for error in [
            SharedValueError::NotBoolean,
            SharedValueError::UnknownChoice,
            SharedValueError::InvalidPath,
        ] {
            assert!(!error.to_string().is_empty());
        }
    }
}
