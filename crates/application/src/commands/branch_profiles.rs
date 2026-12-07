//! Command changing the repository's branch profiles (stored in the shared
//! `.gitconfig`, which is staged after every change).

use std::path::Path;

use cherry_git_domain::{BranchProfile, BranchProfiles, ProfileIcon, SHARED_GITCONFIG_FILE_NAME};

use crate::commands::repository_settings::SharedSettingsPorts;
use crate::errors::ApplicationError;
use crate::queries::branch_profiles::load_profiles;

/// A profile to add, as entered by the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBranchProfile {
    /// The local branch it belongs to.
    pub branch: String,
    /// The profile's name.
    pub name: String,
    /// Its color, `#rrggbb`.
    pub color: String,
    /// Its icon.
    pub icon: ProfileIcon,
    /// Its subject; may be empty.
    pub subject: String,
    /// Whether pushing the branch asks for confirmation first.
    pub confirm_push: bool,
}

/// One change to the branch profiles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BranchProfileChange {
    /// Append a profile.
    Add(NewBranchProfile),
    /// Remove the profile of this branch.
    Remove(String),
}

/// Applies a [`BranchProfileChange`] to the shared `.gitconfig` and stages
/// it.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct ChangeBranchProfiles {
    ports: SharedSettingsPorts,
}

impl ChangeBranchProfiles {
    /// Creates the command.
    #[must_use]
    pub fn new(ports: SharedSettingsPorts) -> Self {
        Self { ports }
    }

    /// Applies `change` and returns the new profiles.
    ///
    /// # Errors
    ///
    /// Settings are not enabled, the change is invalid, or git or the file
    /// system fails. Nothing is written when the change is rejected.
    pub fn execute(
        &self,
        root: &Path,
        change: &BranchProfileChange,
    ) -> Result<BranchProfiles, ApplicationError> {
        // Validate before creating anything.
        let added = match change {
            BranchProfileChange::Add(new) => Some(
                BranchProfile::new(
                    &new.branch,
                    &new.name,
                    &new.color,
                    new.icon,
                    &new.subject,
                    new.confirm_push,
                )
                .map_err(|problem| ApplicationError::BranchProfile(problem.into()))?,
            ),
            BranchProfileChange::Remove(_) => None,
        };
        self.ports.ensure_gitconfig(root)?;
        let mut profiles = load_profiles(self.ports.config(), root)?;
        if let Some(profile) = added {
            profiles.add(profile)?;
        } else if let BranchProfileChange::Remove(branch) = change {
            profiles.remove(branch)?;
        }
        let text = self
            .ports
            .files()
            .read_text(root, SHARED_GITCONFIG_FILE_NAME)?
            .unwrap_or_default();
        self.ports.files().write_text(
            root,
            SHARED_GITCONFIG_FILE_NAME,
            &profiles.write_into(&text),
        )?;
        self.ports
            .config()
            .stage(root, &[SHARED_GITCONFIG_FILE_NAME])?;
        tracing::info!(
            profiles = profiles.profiles().len(),
            "changed branch profiles"
        );
        Ok(profiles)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::ports::repository_config::ConfigEntry;
    use crate::queries::repository_settings::fakes::{FakeConfig, FakeFiles};
    use cherry_git_domain::{BranchProfileError, BranchProfileProblem};

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    fn setup(files: &[(&str, &str)]) -> (Arc<FakeConfig>, Arc<FakeFiles>, ChangeBranchProfiles) {
        let config = Arc::new(FakeConfig::default());
        *config.shared.lock().expect("lock") = vec![
            ConfigEntry::new("cherrygit-profile.main.name", "Production"),
            ConfigEntry::new("cherrygit-profile.main.color", "#d32f2f"),
        ];
        let files = Arc::new(FakeFiles::with(files));
        let command =
            ChangeBranchProfiles::new(SharedSettingsPorts::new(config.clone(), files.clone()));
        (config, files, command)
    }

    fn add(branch: &str, color: &str) -> BranchProfileChange {
        BranchProfileChange::Add(NewBranchProfile {
            branch: branch.to_owned(),
            name: "Staging".to_owned(),
            color: color.to_owned(),
            icon: ProfileIcon::Cloud,
            subject: "Test here".to_owned(),
            confirm_push: true,
        })
    }

    fn branches(profiles: &BranchProfiles) -> Vec<&str> {
        profiles
            .profiles()
            .iter()
            .map(BranchProfile::branch)
            .collect()
    }

    #[test]
    fn adding_writes_the_profile_and_stages() {
        let (config, files, command) = setup(&[(
            ".gitconfig",
            "[pull]\n\trebase = true\n[cherrygit-profile \"main\"]\n\tname = x\n",
        )]);
        let profiles = command
            .execute(root(), &add("staging", "#00AA00"))
            .expect("add");
        assert_eq!(branches(&profiles), ["main", "staging"]);
        let text = files.text(".gitconfig").expect("written");
        assert!(text.starts_with("[pull]\n\trebase = true\n[cherrygit-profile \"main\"]\n"));
        assert!(text.ends_with(
            "[cherrygit-profile \"staging\"]\n\tname = \"Staging\"\n\tcolor = \"#00aa00\"\n\
             \ticon = cloud\n\tsubject = \"Test here\"\n\tconfirm-push = true\n"
        ));
        assert_eq!(*config.staged.lock().expect("lock"), [".gitconfig"]);
    }

    #[test]
    fn removing_drops_the_section() {
        let (_, files, command) = setup(&[(".gitconfig", "[cherrygit-profile \"main\"]\n")]);
        let profiles = command
            .execute(root(), &BranchProfileChange::Remove("main".to_owned()))
            .expect("remove");
        assert!(profiles.is_empty());
        assert_eq!(files.text(".gitconfig").as_deref(), Some(""));
    }

    #[test]
    fn a_missing_gitconfig_is_created_when_editorconfig_enables_settings() {
        let (_, files, command) = setup(&[(".editorconfig", "")]);
        command
            .execute(root(), &add("dev", "#000000"))
            .expect("add");
        assert!(
            files
                .text(".gitconfig")
                .is_some_and(|text| text.contains("[cherrygit-profile \"dev\"]"))
        );
    }

    #[test]
    fn without_settings_nothing_is_added() {
        let (_, files, command) = setup(&[]);
        let result = command.execute(root(), &add("dev", "#000000"));
        assert!(matches!(
            result,
            Err(ApplicationError::SharedSettingsNotEnabled)
        ));
        assert_eq!(files.text(".gitconfig"), None);
    }

    #[test]
    fn rejected_changes_write_nothing() {
        let (config, files, command) = setup(&[(".gitconfig", "# kept\n")]);
        let cases = [
            (
                add("dev", "red"),
                BranchProfileError::Invalid(BranchProfileProblem::InvalidColor),
            ),
            (
                add("main", "#000000"),
                BranchProfileError::Invalid(BranchProfileProblem::DuplicateBranch),
            ),
            (
                BranchProfileChange::Remove("dev".to_owned()),
                BranchProfileError::NotFound,
            ),
        ];
        for (change, expected) in cases {
            let result = command.execute(root(), &change);
            assert!(
                matches!(result, Err(ApplicationError::BranchProfile(error)) if error == expected),
                "{change:?}"
            );
        }
        assert_eq!(files.text(".gitconfig").as_deref(), Some("# kept\n"));
        assert!(config.staged.lock().expect("lock").is_empty());
    }
}
