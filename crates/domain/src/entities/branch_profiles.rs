//! Branch profiles: a name, color, icon and optional subject given to a
//! local branch, shared through the repository's `.gitconfig`. The profile
//! of the checked-out branch is shown above the main content, and a profile
//! can ask for confirmation before the branch is pushed.
//!
//! Stored as (one section per branch, in list order):
//!
//! ```ini
//! [cherrygit-profile "main"]
//!     name = "Production"
//!     color = "#d32f2f"
//!     icon = "warning"
//!     subject = "Deploys on push"
//!     confirm-push = true
//! ```
//!
//! `subject` is left out when empty and `confirm-push` when false.

use std::fmt;

use thiserror::Error;

use crate::services::gitconfig_text::{quote, replace_sections, strip_prefix_ignore_case};

/// Section (with the branch name as subsection) holding one profile.
pub const BRANCH_PROFILE_SECTION: &str = "cherrygit-profile";
/// Longest profile name, in characters.
pub const MAX_PROFILE_NAME_CHARS: usize = 60;
/// Longest profile subject, in characters.
pub const MAX_PROFILE_SUBJECT_CHARS: usize = 200;

/// A profile's color: an opaque RGB color, written `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProfileColor {
    red: u8,
    green: u8,
    blue: u8,
}

impl ProfileColor {
    /// Used when a shared file holds a color that cannot be read.
    pub const FALLBACK: Self = Self::rgb(0x5c, 0x6b, 0xc0);

    /// The color with these components.
    #[must_use]
    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        Self { red, green, blue }
    }

    /// Reads `#rrggbb` (or `rrggbb`), ignoring case and surrounding spaces.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let hex = text.strip_prefix('#').unwrap_or(text);
        if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let component = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).ok();
        Some(Self::rgb(
            component(0..2)?,
            component(2..4)?,
            component(4..6)?,
        ))
    }

    /// The red component.
    #[must_use]
    pub const fn red(self) -> u8 {
        self.red
    }

    /// The green component.
    #[must_use]
    pub const fn green(self) -> u8 {
        self.green
    }

    /// The blue component.
    #[must_use]
    pub const fn blue(self) -> u8 {
        self.blue
    }
}

impl fmt::Display for ProfileColor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "#{:02x}{:02x}{:02x}",
            self.red, self.green, self.blue
        )
    }
}

/// The icon shown with a profile, from a fixed set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ProfileIcon {
    /// A warning triangle.
    #[default]
    Warning,
    /// A "no entry" sign.
    Block,
    /// A cloud.
    Cloud,
    /// A deployed package.
    Deployed,
    /// A release badge.
    Release,
    /// A bug.
    Bug,
    /// A light bulb.
    Idea,
    /// A bookmark.
    Bookmark,
    /// A tag.
    Tag,
    /// Code brackets.
    Code,
    /// A terminal prompt.
    Terminal,
    /// A globe.
    Globe,
    /// A box.
    Archive,
    /// A branching tree.
    Tree,
    /// A check mark in a circle.
    Check,
    /// A pin.
    Pin,
}

impl ProfileIcon {
    /// Every icon, in the order the picker shows them.
    pub const ALL: [Self; 16] = [
        Self::Warning,
        Self::Block,
        Self::Cloud,
        Self::Deployed,
        Self::Release,
        Self::Bug,
        Self::Idea,
        Self::Bookmark,
        Self::Tag,
        Self::Code,
        Self::Terminal,
        Self::Globe,
        Self::Archive,
        Self::Tree,
        Self::Check,
        Self::Pin,
    ];

    /// The stable name written to the file.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Warning => "warning",
            Self::Block => "block",
            Self::Cloud => "cloud",
            Self::Deployed => "deployed",
            Self::Release => "release",
            Self::Bug => "bug",
            Self::Idea => "idea",
            Self::Bookmark => "bookmark",
            Self::Tag => "tag",
            Self::Code => "code",
            Self::Terminal => "terminal",
            Self::Globe => "globe",
            Self::Archive => "archive",
            Self::Tree => "tree",
            Self::Check => "check",
            Self::Pin => "pin",
        }
    }

    /// The icon written as `id` (ignoring case), if known.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        let id = id.trim();
        Self::ALL
            .into_iter()
            .find(|icon| icon.id().eq_ignore_ascii_case(id))
    }

    /// The icon's position in [`Self::ALL`].
    #[must_use]
    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|icon| *icon == self)
            .unwrap_or_default()
    }

    /// The icon at `index` in [`Self::ALL`], if any.
    #[must_use]
    pub fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }
}

/// Why a profile is not valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum BranchProfileProblem {
    /// No branch was chosen.
    #[error("no branch chosen")]
    EmptyBranch,
    /// The name is empty.
    #[error("profile name is empty")]
    EmptyName,
    /// The name is longer than [`MAX_PROFILE_NAME_CHARS`].
    #[error("profile name is too long")]
    NameTooLong,
    /// The subject is longer than [`MAX_PROFILE_SUBJECT_CHARS`].
    #[error("profile subject is too long")]
    SubjectTooLong,
    /// The color is not `#rrggbb`.
    #[error("color is not #rrggbb")]
    InvalidColor,
    /// The branch already has a profile.
    #[error("the branch already has a profile")]
    DuplicateBranch,
}

/// Why a change to the profiles failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum BranchProfileError {
    /// The new profile is not valid.
    #[error(transparent)]
    Invalid(#[from] BranchProfileProblem),
    /// No profile for that branch.
    #[error("no profile for that branch")]
    NotFound,
}

/// The profile of one local branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchProfile {
    branch: String,
    name: String,
    color: ProfileColor,
    icon: ProfileIcon,
    subject: String,
    confirm_push: bool,
}

impl BranchProfile {
    /// A valid profile. The name and subject are trimmed; line breaks in
    /// them become spaces.
    ///
    /// # Errors
    ///
    /// The first problem of the branch, then the name, then the subject,
    /// then the color.
    pub fn new(
        branch: &str,
        name: &str,
        color: &str,
        icon: ProfileIcon,
        subject: &str,
        confirm_push: bool,
    ) -> Result<Self, BranchProfileProblem> {
        let branch = branch.trim();
        if branch.is_empty() {
            return Err(BranchProfileProblem::EmptyBranch);
        }
        let name = single_line(name);
        if name.is_empty() {
            return Err(BranchProfileProblem::EmptyName);
        }
        if name.chars().count() > MAX_PROFILE_NAME_CHARS {
            return Err(BranchProfileProblem::NameTooLong);
        }
        let subject = single_line(subject);
        if subject.chars().count() > MAX_PROFILE_SUBJECT_CHARS {
            return Err(BranchProfileProblem::SubjectTooLong);
        }
        let color = ProfileColor::parse(color).ok_or(BranchProfileProblem::InvalidColor)?;
        Ok(Self {
            branch: branch.to_owned(),
            name,
            color,
            icon,
            subject,
            confirm_push,
        })
    }

    /// The branch the profile belongs to.
    #[must_use]
    pub fn branch(&self) -> &str {
        &self.branch
    }

    /// The profile's name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The background color.
    #[must_use]
    pub fn color(&self) -> ProfileColor {
        self.color
    }

    /// The icon.
    #[must_use]
    pub fn icon(&self) -> ProfileIcon {
        self.icon
    }

    /// The subject; empty when there is none.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// Whether pushing the branch asks for confirmation first.
    #[must_use]
    pub fn confirm_push(&self) -> bool {
        self.confirm_push
    }
}

/// Text on one line: line breaks and tabs become spaces, ends trimmed.
fn single_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// The profiles of a repository, at most one per branch, in list order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BranchProfiles {
    profiles: Vec<BranchProfile>,
}

impl BranchProfiles {
    /// Every profile, in list order.
    #[must_use]
    pub fn profiles(&self) -> &[BranchProfile] {
        &self.profiles
    }

    /// Whether there are no profiles.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.profiles.is_empty()
    }

    /// The profile of `branch`, if it has one.
    #[must_use]
    pub fn for_branch(&self, branch: &str) -> Option<&BranchProfile> {
        self.profiles
            .iter()
            .find(|profile| profile.branch == branch)
    }

    /// Adds `profile` at the end.
    ///
    /// # Errors
    ///
    /// [`BranchProfileProblem::DuplicateBranch`] when the branch already
    /// has a profile.
    pub fn add(&mut self, profile: BranchProfile) -> Result<(), BranchProfileError> {
        if self.for_branch(&profile.branch).is_some() {
            return Err(BranchProfileProblem::DuplicateBranch.into());
        }
        self.profiles.push(profile);
        Ok(())
    }

    /// Removes the profile of `branch` and returns it.
    ///
    /// # Errors
    ///
    /// [`BranchProfileError::NotFound`] when the branch has no profile.
    pub fn remove(&mut self, branch: &str) -> Result<BranchProfile, BranchProfileError> {
        let index = self
            .profiles
            .iter()
            .position(|profile| profile.branch == branch)
            .ok_or(BranchProfileError::NotFound)?;
        Ok(self.profiles.remove(index))
    }

    /// Reads the profiles from `git config --list` entries (keys such as
    /// `cherrygit-profile.main.name`), in the order they first appear. A
    /// color or icon that cannot be read falls back to a default, and a
    /// missing name to the branch name, so the profile still shows.
    pub fn from_config_entries<'a, I>(entries: I) -> Self
    where
        I: IntoIterator<Item = (&'a str, &'a str)>,
    {
        let prefix = format!("{BRANCH_PROFILE_SECTION}.");
        let mut profiles: Vec<BranchProfile> = Vec::new();
        for (key, value) in entries {
            let Some(rest) = strip_prefix_ignore_case(key, &prefix) else {
                continue;
            };
            let Some((branch, field)) = rest.rsplit_once('.') else {
                continue;
            };
            if branch.trim().is_empty() {
                continue;
            }
            let index = match profiles.iter().position(|p| p.branch == branch) {
                Some(index) => index,
                None => {
                    profiles.push(BranchProfile {
                        branch: branch.to_owned(),
                        name: String::new(),
                        color: ProfileColor::FALLBACK,
                        icon: ProfileIcon::default(),
                        subject: String::new(),
                        confirm_push: false,
                    });
                    profiles.len() - 1
                }
            };
            let profile = &mut profiles[index];
            match field.to_ascii_lowercase().as_str() {
                "name" => profile.name = single_line(value),
                "color" => {
                    profile.color = ProfileColor::parse(value).unwrap_or(ProfileColor::FALLBACK);
                }
                "icon" => profile.icon = ProfileIcon::from_id(value).unwrap_or_default(),
                "subject" => profile.subject = single_line(value),
                "confirm-push" => profile.confirm_push = is_true(value),
                _ => {}
            }
        }
        for profile in &mut profiles {
            if profile.name.is_empty() {
                profile.name.clone_from(&profile.branch);
            }
        }
        Self { profiles }
    }

    /// The `.gitconfig` text for the profiles, empty when there are none.
    #[must_use]
    pub fn to_config_text(&self) -> String {
        let mut text = String::new();
        for profile in &self.profiles {
            text.push_str(&format!(
                "[{BRANCH_PROFILE_SECTION} {}]\n\tname = {}\n\tcolor = {}\n\ticon = {}\n",
                quote(&profile.branch),
                quote(&profile.name),
                quote(&profile.color.to_string()),
                profile.icon.id(),
            ));
            if !profile.subject.is_empty() {
                text.push_str(&format!("\tsubject = {}\n", quote(&profile.subject)));
            }
            if profile.confirm_push {
                text.push_str("\tconfirm-push = true\n");
            }
        }
        text
    }

    /// `gitconfig` (the text of a shared `.gitconfig`) with its profile
    /// sections replaced by these profiles. Every other line is kept as
    /// written; the profiles go at the end.
    #[must_use]
    pub fn write_into(&self, gitconfig: &str) -> String {
        replace_sections(gitconfig, &[BRANCH_PROFILE_SECTION], &self.to_config_text())
    }
}

/// Whether a git config value means true (`git config --list` prints a
/// bare key as `true`).
fn is_true(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "true" | "yes" | "on" | "1" | ""
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(branch: &str, name: &str) -> BranchProfile {
        BranchProfile::new(branch, name, "#123456", ProfileIcon::Cloud, "", false)
            .expect("valid profile")
    }

    #[test]
    fn colors_parse_with_or_without_hash_and_print_lowercase() {
        let color = ProfileColor::parse(" #D32F2F ").expect("valid");
        assert_eq!(color, ProfileColor::rgb(0xd3, 0x2f, 0x2f));
        assert_eq!(color.to_string(), "#d32f2f");
        assert_eq!(
            ProfileColor::parse("00ff7f"),
            Some(ProfileColor::rgb(0, 255, 127))
        );
        assert_eq!(color.red(), 0xd3);
        assert_eq!(color.green(), 0x2f);
        assert_eq!(color.blue(), 0x2f);
    }

    #[test]
    fn colors_that_are_not_six_hex_digits_are_rejected() {
        for text in ["", "#", "#fff", "#12345g", "#1234567", "red", "#ééé"] {
            assert_eq!(ProfileColor::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn icon_ids_and_indexes_round_trip() {
        for (index, icon) in ProfileIcon::ALL.into_iter().enumerate() {
            assert_eq!(ProfileIcon::from_id(icon.id()), Some(icon));
            assert_eq!(ProfileIcon::from_id(&icon.id().to_uppercase()), Some(icon));
            assert_eq!(icon.index(), index);
            assert_eq!(ProfileIcon::from_index(index), Some(icon));
        }
        assert_eq!(ProfileIcon::from_id("rocket"), None);
        assert_eq!(ProfileIcon::from_index(ProfileIcon::ALL.len()), None);
    }

    #[test]
    fn new_profiles_are_validated_in_order() {
        let new = |branch: &str, name: &str, color: &str, subject: &str| {
            BranchProfile::new(branch, name, color, ProfileIcon::Warning, subject, true)
        };
        assert_eq!(
            new(" ", "", "x", ""),
            Err(BranchProfileProblem::EmptyBranch)
        );
        assert_eq!(
            new("main", " \n", "x", ""),
            Err(BranchProfileProblem::EmptyName)
        );
        let long_name = "n".repeat(MAX_PROFILE_NAME_CHARS + 1);
        assert_eq!(
            new("main", &long_name, "x", ""),
            Err(BranchProfileProblem::NameTooLong)
        );
        let long_subject = "s".repeat(MAX_PROFILE_SUBJECT_CHARS + 1);
        assert_eq!(
            new("main", "Prod", "x", &long_subject),
            Err(BranchProfileProblem::SubjectTooLong)
        );
        assert_eq!(
            new("main", "Prod", "x", ""),
            Err(BranchProfileProblem::InvalidColor)
        );
    }

    #[test]
    fn new_profiles_trim_and_flatten_text() {
        let profile = BranchProfile::new(
            " main ",
            "  Prod\nuction ",
            "#ABCDEF",
            ProfileIcon::Bug,
            "\tDeploys\non push ",
            true,
        )
        .expect("valid");
        assert_eq!(profile.branch(), "main");
        assert_eq!(profile.name(), "Prod uction");
        assert_eq!(profile.subject(), "Deploys on push");
        assert_eq!(profile.color().to_string(), "#abcdef");
        assert_eq!(profile.icon(), ProfileIcon::Bug);
        assert!(profile.confirm_push());
    }

    #[test]
    fn a_branch_has_at_most_one_profile() {
        let mut profiles = BranchProfiles::default();
        assert!(profiles.is_empty());
        profiles.add(profile("main", "Prod")).expect("added");
        assert_eq!(
            profiles.add(profile("main", "Other")),
            Err(BranchProfileError::Invalid(
                BranchProfileProblem::DuplicateBranch
            ))
        );
        profiles.add(profile("dev", "Dev")).expect("added");
        assert_eq!(profiles.profiles().len(), 2);
        assert_eq!(
            profiles.for_branch("dev").map(BranchProfile::name),
            Some("Dev")
        );
        assert_eq!(profiles.for_branch("Dev"), None);
    }

    #[test]
    fn profiles_are_removed_by_branch() {
        let mut profiles = BranchProfiles::default();
        profiles.add(profile("main", "Prod")).expect("added");
        assert_eq!(profiles.remove("dev"), Err(BranchProfileError::NotFound));
        assert_eq!(
            profiles.remove("main").map(|p| p.name().to_owned()),
            Ok("Prod".to_owned())
        );
        assert!(profiles.is_empty());
    }

    #[test]
    fn config_text_round_trips_through_config_entries() {
        let mut profiles = BranchProfiles::default();
        profiles
            .add(
                BranchProfile::new(
                    "release/1.0",
                    "Say \"hi\" \\ there",
                    "#ff0000",
                    ProfileIcon::Release,
                    "Ships; #1",
                    true,
                )
                .expect("valid"),
            )
            .expect("added");
        profiles.add(profile("main", "Prod")).expect("added");
        let text = profiles.to_config_text();
        assert_eq!(
            text,
            "[cherrygit-profile \"release/1.0\"]\n\tname = \"Say \\\"hi\\\" \\\\ there\"\n\
             \tcolor = \"#ff0000\"\n\ticon = release\n\tsubject = \"Ships; #1\"\n\
             \tconfirm-push = true\n\
             [cherrygit-profile \"main\"]\n\tname = \"Prod\"\n\tcolor = \"#123456\"\n\
             \ticon = cloud\n"
        );
        // What `git config --list` prints for that text (values unquoted).
        let entries = [
            ("cherrygit-profile.release/1.0.name", "Say \"hi\" \\ there"),
            ("cherrygit-profile.release/1.0.color", "#ff0000"),
            ("cherrygit-profile.release/1.0.icon", "release"),
            ("cherrygit-profile.release/1.0.subject", "Ships; #1"),
            ("cherrygit-profile.release/1.0.confirm-push", "true"),
            ("cherrygit-profile.main.name", "Prod"),
            ("cherrygit-profile.main.color", "#123456"),
            ("cherrygit-profile.main.icon", "cloud"),
        ];
        assert_eq!(BranchProfiles::from_config_entries(entries), profiles);
    }

    #[test]
    fn unreadable_fields_fall_back_so_the_profile_still_shows() {
        let entries = [
            ("core.editor", "vim"),
            ("CherryGit-Profile.feature.x.Color", "not a color"),
            ("cherrygit-profile.feature.x.icon", "rocket"),
            ("cherrygit-profile.feature.x.confirm-push", "no"),
            ("cherrygit-profile.feature.x.unknown", "ignored"),
            ("cherrygit-profile.nofield", "ignored"),
            ("cherrygit-profile. .name", "blank branch"),
        ];
        let profiles = BranchProfiles::from_config_entries(entries);
        assert_eq!(profiles.profiles().len(), 1);
        let profile = &profiles.profiles()[0];
        assert_eq!(profile.branch(), "feature.x");
        assert_eq!(profile.name(), "feature.x");
        assert_eq!(profile.color(), ProfileColor::FALLBACK);
        assert_eq!(profile.icon(), ProfileIcon::Warning);
        assert!(!profile.confirm_push());
    }

    #[test]
    fn true_values_follow_git() {
        for value in ["true", "Yes", "on", "1", ""] {
            assert!(is_true(value), "{value:?}");
        }
        for value in ["false", "no", "off", "0"] {
            assert!(!is_true(value), "{value:?}");
        }
    }

    #[test]
    fn writing_replaces_only_profile_sections() {
        let mut profiles = BranchProfiles::default();
        profiles.add(profile("main", "Prod")).expect("added");
        let gitconfig = "[pull]\n\trebase = true\n[cherrygit-profile \"old\"]\n\tname = \"Old\"\n\n\
                         [cherrygit-link \"JIRA\"]\n\tpattern = \"x\"\n";
        assert_eq!(
            profiles.write_into(gitconfig),
            "[pull]\n\trebase = true\n[cherrygit-link \"JIRA\"]\n\tpattern = \"x\"\n\
             [cherrygit-profile \"main\"]\n\tname = \"Prod\"\n\tcolor = \"#123456\"\n\
             \ticon = cloud\n"
        );
        assert_eq!(
            BranchProfiles::default().write_into("[cherrygit-profile \"a\"]\n\tname = x\n"),
            ""
        );
    }
}
