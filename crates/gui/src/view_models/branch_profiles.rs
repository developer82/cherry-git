//! View models for branch profiles: the badge shown in the banner, the
//! settings page and the push confirmation, and the profile editor.

use cherry_git_domain::{BranchProfileProblem, ProfileColor, TextTone};

/// A profile as shown: its texts, icon, and colors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileBadge {
    /// The profile's name.
    pub name: String,
    /// Its subject; empty when there is none.
    pub subject: String,
    /// Position of its icon in `ProfileIcon::ALL`.
    pub icon: usize,
    /// The background color.
    pub background: ProfileColor,
    /// The text tone that reads best on `background`.
    pub foreground: TextTone,
}

/// One saved profile on the settings page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRow {
    /// The branch it belongs to.
    pub branch: String,
    /// How it looks.
    pub badge: ProfileBadge,
    /// Pushing the branch asks for confirmation.
    pub confirm_push: bool,
    /// No local branch has this name.
    pub branch_missing: bool,
}

/// The profile being added: whether it can be added and how it will look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileDraftView {
    /// Why it cannot be added; `None` when it can.
    pub problem: Option<BranchProfileProblem>,
    /// How it will look (with a fallback color while the color is not
    /// valid).
    pub preview: ProfileBadge,
}
