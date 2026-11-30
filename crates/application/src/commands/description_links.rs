//! Command changing the repository's description links (stored in the
//! shared `.gitconfig`, which is staged after every change).

use std::path::Path;

use cherry_git_domain::{DescriptionLink, DescriptionLinks, SHARED_GITCONFIG_FILE_NAME};

use crate::commands::repository_settings::SharedSettingsPorts;
use crate::errors::ApplicationError;
use crate::queries::description_links::load_links;

/// One change to the description links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DescriptionLinkChange {
    /// Append a rule.
    Add {
        /// The rule's name.
        name: String,
        /// Its regular expression.
        pattern: String,
        /// Its link template, with `{value}` where the match goes.
        url: String,
    },
    /// Replace the rule at `index`.
    Update {
        /// Position of the rule.
        index: usize,
        /// The new name.
        name: String,
        /// The new regular expression.
        pattern: String,
        /// The new link template.
        url: String,
    },
    /// Remove the rule at this position.
    Remove(usize),
    /// Move a rule to another position.
    Move {
        /// Current position.
        from: usize,
        /// New position.
        to: usize,
    },
}

/// Applies a [`DescriptionLinkChange`] to the shared `.gitconfig` and
/// stages it.
///
/// Blocks on git and the file system; run it off the UI thread.
#[derive(Clone)]
pub struct ChangeDescriptionLinks {
    ports: SharedSettingsPorts,
}

impl ChangeDescriptionLinks {
    /// Creates the command.
    #[must_use]
    pub fn new(ports: SharedSettingsPorts) -> Self {
        Self { ports }
    }

    /// Applies `change` and returns the new rules.
    ///
    /// # Errors
    ///
    /// Settings are not enabled, the change is invalid, or git or the file
    /// system fails. Nothing is written when the change is rejected.
    pub fn execute(
        &self,
        root: &Path,
        change: &DescriptionLinkChange,
    ) -> Result<DescriptionLinks, ApplicationError> {
        self.ports.ensure_gitconfig(root)?;
        let mut links = load_links(self.ports.config(), root)?;
        apply(&mut links, change)?;
        let text = self
            .ports
            .files()
            .read_text(root, SHARED_GITCONFIG_FILE_NAME)?
            .unwrap_or_default();
        self.ports.files().write_text(
            root,
            SHARED_GITCONFIG_FILE_NAME,
            &links.write_into(&text),
        )?;
        self.ports
            .config()
            .stage(root, &[SHARED_GITCONFIG_FILE_NAME])?;
        tracing::info!(links = links.links().len(), "changed description links");
        Ok(links)
    }
}

fn apply(
    links: &mut DescriptionLinks,
    change: &DescriptionLinkChange,
) -> Result<(), ApplicationError> {
    match change {
        DescriptionLinkChange::Add { name, pattern, url } => {
            links.add(DescriptionLink::new(name, pattern, url).map_err(rejected)?)?;
        }
        DescriptionLinkChange::Update {
            index,
            name,
            pattern,
            url,
        } => {
            links.update(
                *index,
                DescriptionLink::new(name, pattern, url).map_err(rejected)?,
            )?;
        }
        DescriptionLinkChange::Remove(index) => {
            links.remove(*index)?;
        }
        DescriptionLinkChange::Move { from, to } => links.move_link(*from, *to)?,
    }
    Ok(())
}

fn rejected(problem: cherry_git_domain::DescriptionLinkProblem) -> ApplicationError {
    ApplicationError::DescriptionLink(problem.into())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::ports::repository_config::ConfigEntry;
    use crate::queries::repository_settings::fakes::{FakeConfig, FakeFiles};
    use cherry_git_domain::{DescriptionLinkError, DescriptionLinkProblem};

    const URL: &str = "https://j.example.com/{value}";

    fn root() -> &'static Path {
        Path::new("/repo")
    }

    fn setup(files: &[(&str, &str)]) -> (Arc<FakeConfig>, Arc<FakeFiles>, ChangeDescriptionLinks) {
        let config = Arc::new(FakeConfig::default());
        *config.shared.lock().expect("lock") = vec![
            ConfigEntry::new("cherrygit-link.A.pattern", "A-\\d+"),
            ConfigEntry::new("cherrygit-link.A.url", URL),
            ConfigEntry::new("cherrygit-link.B.pattern", "B-\\d+"),
            ConfigEntry::new("cherrygit-link.B.url", URL),
        ];
        let files = Arc::new(FakeFiles::with(files));
        let command =
            ChangeDescriptionLinks::new(SharedSettingsPorts::new(config.clone(), files.clone()));
        (config, files, command)
    }

    fn add(name: &str) -> DescriptionLinkChange {
        DescriptionLinkChange::Add {
            name: name.to_owned(),
            pattern: "C-\\d+".to_owned(),
            url: URL.to_owned(),
        }
    }

    fn names(links: &DescriptionLinks) -> Vec<&str> {
        links.links().iter().map(DescriptionLink::name).collect()
    }

    #[test]
    fn adding_writes_the_rule_and_stages() {
        let (config, files, command) = setup(&[(
            ".gitconfig",
            "[pull]\n\trebase = true\n[cherrygit-link \"A\"]\n\tpattern = x\n",
        )]);
        let links = command.execute(root(), &add("C")).expect("add");
        assert_eq!(names(&links), ["A", "B", "C"]);
        let text = files.text(".gitconfig").expect("written");
        assert!(text.starts_with("[pull]\n\trebase = true\n[cherrygit-link \"A\"]\n"));
        assert!(text.ends_with(
            "[cherrygit-link \"C\"]\n\tpattern = \"C-\\\\d+\"\n\turl = \"https://j.example.com/{value}\"\n"
        ));
        assert_eq!(*config.staged.lock().expect("lock"), [".gitconfig"]);
    }

    #[test]
    fn every_change_kind_applies() {
        let cases = [
            (
                DescriptionLinkChange::Update {
                    index: 1,
                    name: "Z".to_owned(),
                    pattern: "Z".to_owned(),
                    url: URL.to_owned(),
                },
                vec!["A", "Z"],
            ),
            (DescriptionLinkChange::Remove(0), vec!["B"]),
            (
                DescriptionLinkChange::Move { from: 1, to: 0 },
                vec!["B", "A"],
            ),
        ];
        for (change, expected) in cases {
            let (_, _, command) = setup(&[(".gitconfig", "")]);
            let links = command.execute(root(), &change).expect("change");
            assert_eq!(names(&links), expected, "{change:?}");
        }
    }

    #[test]
    fn a_missing_gitconfig_is_created_when_editorconfig_enables_settings() {
        let (_, files, command) = setup(&[(".editorconfig", "")]);
        command.execute(root(), &add("C")).expect("add");
        assert!(
            files
                .text(".gitconfig")
                .is_some_and(|text| text.contains("[cherrygit-link \"C\"]"))
        );
    }

    #[test]
    fn rejected_changes_write_nothing() {
        let (config, files, command) = setup(&[(".gitconfig", "# kept\n")]);
        let invalid = DescriptionLinkChange::Add {
            name: "C".to_owned(),
            pattern: "(".to_owned(),
            url: URL.to_owned(),
        };
        let cases = [
            (
                invalid,
                DescriptionLinkError::Invalid(DescriptionLinkProblem::InvalidPattern),
            ),
            (
                add("a"),
                DescriptionLinkError::Invalid(DescriptionLinkProblem::DuplicateName),
            ),
            (
                DescriptionLinkChange::Update {
                    index: 0,
                    name: "A".to_owned(),
                    pattern: "x".to_owned(),
                    url: "ftp://{value}".to_owned(),
                },
                DescriptionLinkError::Invalid(DescriptionLinkProblem::NotWebLink),
            ),
            (
                DescriptionLinkChange::Remove(9),
                DescriptionLinkError::NotFound,
            ),
            (
                DescriptionLinkChange::Move { from: 0, to: 9 },
                DescriptionLinkError::NotFound,
            ),
        ];
        for (change, expected) in cases {
            let result = command.execute(root(), &change);
            assert!(
                matches!(result, Err(ApplicationError::DescriptionLink(error)) if error == expected),
                "{change:?}"
            );
        }
        assert_eq!(files.text(".gitconfig").as_deref(), Some("# kept\n"));
        assert!(config.staged.lock().expect("lock").is_empty());
    }

    #[test]
    fn settings_must_be_enabled() {
        let (_, files, command) = setup(&[]);
        let result = command.execute(root(), &add("C"));
        assert!(matches!(
            result,
            Err(ApplicationError::SharedSettingsNotEnabled)
        ));
        assert!(files.text(".gitconfig").is_none());
    }
}
