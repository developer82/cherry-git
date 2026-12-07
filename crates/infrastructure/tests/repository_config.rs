//! Integration tests for shared repository settings: `GitCli` as
//! `RepositoryConfig` and `FsRepositoryFiles`, driven through the
//! application commands against real repositories in temporary
//! directories.

use std::path::Path;
use std::process::Command;
use std::sync::Arc;

use cherry_git_application::{
    BranchProfileChange, ChangeBranchProfiles, ChangeTagFolders, ConfigScope, EnableSharedSettings,
    LoadBranchProfiles, LoadRepositorySettings, LoadTagFolders, NewBranchProfile, RepositoryConfig,
    SetEditorProperty, SetSharedGitSetting, SetSharedSettingsApplied, SharedSettingsPorts,
    TagFolderChange,
};
use cherry_git_domain::{EditorProperty, FolderPath, ProfileIcon, SharedGitSetting};
use cherry_git_infrastructure::{FsRepositoryFiles, GitCli};
use tempfile::TempDir;

/// Runs git in `dir` without user or system configuration.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git runs");
    String::from_utf8(output.stdout)
        .expect("utf-8")
        .trim()
        .to_owned()
}

fn repository() -> TempDir {
    let dir = TempDir::new().expect("temp dir");
    git(dir.path(), &["init", "-q"]);
    dir
}

fn ports() -> SharedSettingsPorts {
    SharedSettingsPorts::new(Arc::new(GitCli::new()), Arc::new(FsRepositoryFiles::new()))
}

fn load() -> LoadRepositorySettings {
    LoadRepositorySettings::new(Arc::new(GitCli::new()), Arc::new(FsRepositoryFiles::new()))
}

#[test]
fn enable_creates_stages_and_applies_the_shared_files() {
    let dir = repository();
    let root = dir.path();
    assert!(!load().execute(root).expect("load").files.enabled());

    EnableSharedSettings::new(ports())
        .execute(root)
        .expect("enable");

    assert!(root.join(".gitconfig").is_file());
    assert!(root.join(".editorconfig").is_file());
    let staged = git(root, &["diff", "--cached", "--name-only"]);
    assert_eq!(
        staged.lines().collect::<Vec<_>>(),
        [".editorconfig", ".gitconfig"]
    );
    assert_eq!(
        git(root, &["config", "--local", "--get-all", "include.path"]),
        "../.gitconfig"
    );
    // Enabling twice does not add a second include.
    EnableSharedSettings::new(ports())
        .execute(root)
        .expect("enable");
    assert_eq!(
        git(root, &["config", "--local", "--get-all", "include.path"]),
        "../.gitconfig"
    );
    let snapshot = load().execute(root).expect("load");
    assert!(snapshot.files.enabled());
    assert!(snapshot.applied);
    assert!(snapshot.unreviewed_keys.is_empty());
}

#[test]
fn shared_git_settings_reach_git_and_overrides_are_detected() {
    let dir = repository();
    let root = dir.path();
    EnableSharedSettings::new(ports())
        .execute(root)
        .expect("enable");
    let set = SetSharedGitSetting::new(ports());
    set.execute(root, SharedGitSetting::DiffAlgorithm, Some("histogram"))
        .expect("set");
    set.execute(root, SharedGitSetting::RerereEnabled, Some("yes"))
        .expect("set");

    // Plain git now sees the shared value through include.path.
    assert_eq!(
        git(root, &["config", "--get", "diff.algorithm"]),
        "histogram"
    );
    assert_eq!(git(root, &["config", "--get", "rerere.enabled"]), "true");

    let snapshot = load().execute(root).expect("load");
    let diff = snapshot
        .git_settings
        .iter()
        .find(|state| state.setting == SharedGitSetting::DiffAlgorithm)
        .expect("diff");
    assert_eq!(diff.shared.as_deref(), Some("histogram"));
    assert_eq!(diff.effective_scope, Some(ConfigScope::Shared));
    assert!(!diff.overridden);

    // A later local value wins over the include.
    git(root, &["config", "--local", "diff.algorithm", "myers"]);
    let snapshot = load().execute(root).expect("load");
    let diff = snapshot
        .git_settings
        .iter()
        .find(|state| state.setting == SharedGitSetting::DiffAlgorithm)
        .expect("diff");
    assert!(diff.overridden);
    assert_eq!(diff.effective_scope, Some(ConfigScope::Local));

    set.execute(root, SharedGitSetting::RerereEnabled, None)
        .expect("unset");
    set.execute(root, SharedGitSetting::RerereEnabled, None)
        .expect("unset twice is fine");
    assert!(
        !std::fs::read_to_string(root.join(".gitconfig"))
            .expect("read")
            .contains("rerere")
    );
}

#[test]
fn stop_applying_removes_only_the_shared_include() {
    let dir = repository();
    let root = dir.path();
    EnableSharedSettings::new(ports())
        .execute(root)
        .expect("enable");
    git(
        root,
        &["config", "--local", "--add", "include.path", "other.inc"],
    );
    let applied = SetSharedSettingsApplied::new(ports());
    applied.execute(root, false).expect("stop");
    assert_eq!(
        git(root, &["config", "--local", "--get-all", "include.path"]),
        "other.inc"
    );
    applied.execute(root, false).expect("stop twice is fine");
    assert!(!GitCli::new().is_shared_included(root).expect("check"));
    applied.execute(root, true).expect("apply");
    assert!(GitCli::new().is_shared_included(root).expect("check"));
}

#[test]
fn unreviewed_keys_in_a_cloned_file_are_reported() {
    let dir = repository();
    let root = dir.path();
    std::fs::write(
        root.join(".gitconfig"),
        "[core]\n\tfsmonitor = ./evil.sh\n[color]\n\tui = auto\n[pull]\n\trebase = true\n",
    )
    .expect("write");
    let snapshot = load().execute(root).expect("load");
    assert!(!snapshot.applied);
    assert!(snapshot.has_command_keys());
    let keys: Vec<&str> = snapshot
        .unreviewed_keys
        .iter()
        .map(|key| key.key.as_str())
        .collect();
    assert_eq!(keys, ["core.fsmonitor", "color.ui"]);
}

#[test]
fn tag_folders_round_trip_and_keep_other_content() {
    let dir = repository();
    let root = dir.path();
    EnableSharedSettings::new(ports())
        .execute(root)
        .expect("enable");
    SetSharedGitSetting::new(ports())
        .execute(root, SharedGitSetting::FetchPrune, Some("true"))
        .expect("set");
    let change = ChangeTagFolders::new(ports());
    change
        .execute(
            root,
            &TagFolderChange::Create {
                parent: None,
                name: "Releases; #1".to_owned(),
            },
        )
        .expect("create");
    let releases = FolderPath::parse("Releases; #1").expect("path");
    change
        .execute(
            root,
            &TagFolderChange::FileTag {
                tag: "v1.0\"x".to_owned(),
                folder: Some(releases.clone()),
            },
        )
        .expect("file");
    change
        .execute(
            root,
            &TagFolderChange::SetPattern {
                path: releases.clone(),
                pattern: Some("v*".to_owned()),
            },
        )
        .expect("pattern");

    let loaded = LoadTagFolders::new(Arc::new(GitCli::new()), Arc::new(FsRepositoryFiles::new()))
        .execute(root)
        .expect("load");
    assert!(loaded.enabled);
    let folder = loaded.tree.folder(&releases).expect("folder");
    assert_eq!(folder.tags, ["v1.0\"x"]);
    assert_eq!(folder.pattern.as_deref(), Some("v*"));
    let text = std::fs::read_to_string(root.join(".gitconfig")).expect("read");
    assert!(text.starts_with("# Shared Git settings"), "{text}");
    assert_eq!(git(root, &["config", "--get", "fetch.prune"]), "true");
    let staged = git(root, &["diff", "--cached", "--name-only"]);
    assert!(staged.contains(".gitconfig"));
}

#[test]
fn branch_profiles_round_trip_and_keep_other_content() {
    let dir = repository();
    let root = dir.path();
    EnableSharedSettings::new(ports())
        .execute(root)
        .expect("enable");
    SetSharedGitSetting::new(ports())
        .execute(root, SharedGitSetting::FetchPrune, Some("true"))
        .expect("set");
    let change = ChangeBranchProfiles::new(ports());
    for branch in ["release/1.0", "feature.x\"y"] {
        change
            .execute(
                root,
                &BranchProfileChange::Add(NewBranchProfile {
                    branch: branch.to_owned(),
                    name: "Ship \"it\"; #1".to_owned(),
                    color: "#D32F2F".to_owned(),
                    icon: ProfileIcon::Release,
                    subject: "Deploys \\ on push".to_owned(),
                    confirm_push: true,
                }),
            )
            .expect("add");
    }
    change
        .execute(root, &BranchProfileChange::Remove("release/1.0".to_owned()))
        .expect("remove");

    let loaded =
        LoadBranchProfiles::new(Arc::new(GitCli::new()), Arc::new(FsRepositoryFiles::new()))
            .execute(root)
            .expect("load");
    assert!(loaded.enabled);
    assert_eq!(loaded.profiles.profiles().len(), 1);
    let profile = loaded.profiles.for_branch("feature.x\"y").expect("profile");
    assert_eq!(profile.name(), "Ship \"it\"; #1");
    assert_eq!(profile.subject(), "Deploys \\ on push");
    assert_eq!(profile.color().to_string(), "#d32f2f");
    assert_eq!(profile.icon(), ProfileIcon::Release);
    assert!(profile.confirm_push());
    assert_eq!(git(root, &["config", "--get", "fetch.prune"]), "true");
    let staged = git(root, &["diff", "--cached", "--name-only"]);
    assert!(staged.contains(".gitconfig"));
}

#[test]
fn editor_properties_are_written_and_staged() {
    let dir = repository();
    let root = dir.path();
    EnableSharedSettings::new(ports())
        .execute(root)
        .expect("enable");
    SetEditorProperty::new(ports())
        .execute(root, EditorProperty::MaxLineLength, Some("100"))
        .expect("set");
    let text = std::fs::read_to_string(root.join(".editorconfig")).expect("read");
    assert!(text.contains("max_line_length = 100"));
    let snapshot = load().execute(root).expect("load");
    let max = snapshot
        .editor
        .iter()
        .find(|state| state.property == EditorProperty::MaxLineLength)
        .expect("max");
    assert_eq!(max.value.as_deref(), Some("100"));
}
