//! Branch profiles for display: badges with a readable text tone, the
//! settings page rows, the branches that can get a profile, and the
//! profile editor's checks and preview.

use cherry_git_domain::{
    BranchProfile, BranchProfileError, BranchProfiles, LocalBranch, ProfileColor, ProfileIcon,
    readable_text_tone,
};

use crate::view_models::{ProfileBadge, ProfileDraftView, ProfileRow};

/// Preset profile colors offered as swatches, `#rrggbb`.
pub const PROFILE_SWATCHES: [&str; 12] = [
    "#d32f2f", "#f57c00", "#fbc02d", "#388e3c", "#00897b", "#0288d1", "#1976d2", "#303f9f",
    "#7b1fa2", "#c2185b", "#5d4037", "#455a64",
];

/// The swatch colors, parsed.
#[must_use]
pub fn profile_swatches() -> Vec<(String, ProfileColor)> {
    PROFILE_SWATCHES
        .iter()
        .filter_map(|hex| ProfileColor::parse(hex).map(|color| ((*hex).to_owned(), color)))
        .collect()
}

/// How `profile` looks.
#[must_use]
pub fn profile_badge(profile: &BranchProfile) -> ProfileBadge {
    badge(
        profile.name(),
        profile.subject(),
        profile.icon(),
        profile.color(),
    )
}

fn badge(name: &str, subject: &str, icon: ProfileIcon, color: ProfileColor) -> ProfileBadge {
    ProfileBadge {
        name: name.to_owned(),
        subject: subject.to_owned(),
        icon: icon.index(),
        background: color,
        foreground: readable_text_tone(color),
    }
}

/// The badge of `branch`'s profile, if the branch is checked out (`Some`)
/// and has one.
#[must_use]
pub fn profile_banner(profiles: &BranchProfiles, branch: Option<&str>) -> Option<ProfileBadge> {
    branch
        .and_then(|branch| profiles.for_branch(branch))
        .map(profile_badge)
}

/// The settings page rows, noting profiles whose branch is not among
/// `branches`.
#[must_use]
pub fn present_profile_rows(
    profiles: &BranchProfiles,
    branches: &[LocalBranch],
) -> Vec<ProfileRow> {
    profiles
        .profiles()
        .iter()
        .map(|profile| ProfileRow {
            branch: profile.branch().to_owned(),
            badge: profile_badge(profile),
            confirm_push: profile.confirm_push(),
            branch_missing: !branches
                .iter()
                .any(|branch| branch.name == profile.branch()),
        })
        .collect()
}

/// The local branches that have no profile yet, in their order.
#[must_use]
pub fn profile_branch_choices(profiles: &BranchProfiles, branches: &[LocalBranch]) -> Vec<String> {
    branches
        .iter()
        .filter(|branch| profiles.for_branch(&branch.name).is_none())
        .map(|branch| branch.name.clone())
        .collect()
}

/// The fields of the profile editor.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProfileDraft<'a> {
    /// The chosen branch (empty when none).
    pub branch: &'a str,
    /// The name.
    pub name: &'a str,
    /// The subject.
    pub subject: &'a str,
    /// The color as typed.
    pub color: &'a str,
    /// Position of the icon in `ProfileIcon::ALL`.
    pub icon: usize,
    /// Whether pushing asks first.
    pub confirm_push: bool,
}

/// Checks the profile being added against `profiles` and shows how it will
/// look. The preview uses the branch name while the name is empty, and the
/// fallback color while the color is not valid.
#[must_use]
pub fn present_profile_draft(
    profiles: &BranchProfiles,
    draft: &ProfileDraft<'_>,
) -> ProfileDraftView {
    let icon = ProfileIcon::from_index(draft.icon).unwrap_or_default();
    let checked = BranchProfile::new(
        draft.branch,
        draft.name,
        draft.color,
        icon,
        draft.subject,
        draft.confirm_push,
    )
    .and_then(|profile| {
        let mut others = profiles.clone();
        others
            .add(profile.clone())
            .map(|()| profile)
            .map_err(|error| match error {
                BranchProfileError::Invalid(problem) => problem,
                // Not returned by `add`.
                BranchProfileError::NotFound => {
                    cherry_git_domain::BranchProfileProblem::DuplicateBranch
                }
            })
    });
    let name = draft.name.trim();
    let shown_name = if name.is_empty() {
        draft.branch.trim()
    } else {
        name
    };
    let color = ProfileColor::parse(draft.color).unwrap_or(ProfileColor::FALLBACK);
    ProfileDraftView {
        problem: checked.err(),
        preview: badge(shown_name, draft.subject.trim(), icon, color),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cherry_git_domain::{BranchProfileProblem, TextTone};

    fn branch(name: &str) -> LocalBranch {
        LocalBranch {
            name: name.to_owned(),
            tip: "0".repeat(40),
            upstream: cherry_git_domain::UpstreamState::None,
        }
    }

    fn profiles() -> BranchProfiles {
        let mut profiles = BranchProfiles::default();
        profiles
            .add(
                BranchProfile::new(
                    "main",
                    "Production",
                    "#fbc02d",
                    ProfileIcon::Warning,
                    "Live",
                    true,
                )
                .expect("valid"),
            )
            .expect("added");
        profiles
            .add(
                BranchProfile::new("gone", "Old", "#1a237e", ProfileIcon::Pin, "", false)
                    .expect("valid"),
            )
            .expect("added");
        profiles
    }

    #[test]
    fn swatches_are_valid_colors() {
        let swatches = profile_swatches();
        assert_eq!(swatches.len(), PROFILE_SWATCHES.len());
        assert_eq!(swatches[0].1.to_string(), swatches[0].0);
    }

    #[test]
    fn badges_pick_a_readable_text_tone() {
        let profiles = profiles();
        let yellow = profile_banner(&profiles, Some("main")).expect("banner");
        assert_eq!(yellow.name, "Production");
        assert_eq!(yellow.subject, "Live");
        assert_eq!(yellow.icon, 0);
        assert_eq!(yellow.foreground, TextTone::Dark);
        let navy = profile_banner(&profiles, Some("gone")).expect("banner");
        assert_eq!(navy.foreground, TextTone::Light);
        assert_eq!(navy.icon, ProfileIcon::Pin.index());
    }

    #[test]
    fn only_a_checked_out_branch_with_a_profile_has_a_banner() {
        let profiles = profiles();
        assert_eq!(profile_banner(&profiles, None), None);
        assert_eq!(profile_banner(&profiles, Some("dev")), None);
    }

    #[test]
    fn rows_note_profiles_of_missing_branches() {
        let rows = present_profile_rows(&profiles(), &[branch("main"), branch("dev")]);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].branch, "main");
        assert!(rows[0].confirm_push);
        assert!(!rows[0].branch_missing);
        assert!(!rows[1].confirm_push);
        assert!(rows[1].branch_missing);
    }

    #[test]
    fn branches_with_a_profile_are_not_offered() {
        let choices = profile_branch_choices(
            &profiles(),
            &[branch("dev"), branch("main"), branch("feature")],
        );
        assert_eq!(choices, ["dev", "feature"]);
    }

    #[test]
    fn a_valid_draft_has_no_problem_and_previews_as_typed() {
        let view = present_profile_draft(
            &profiles(),
            &ProfileDraft {
                branch: "dev",
                name: " Staging ",
                subject: "Test",
                color: "#FFFFFF",
                icon: 2,
                confirm_push: false,
            },
        );
        assert_eq!(view.problem, None);
        assert_eq!(view.preview.name, "Staging");
        assert_eq!(view.preview.subject, "Test");
        assert_eq!(view.preview.icon, 2);
        assert_eq!(view.preview.background, ProfileColor::rgb(255, 255, 255));
        assert_eq!(view.preview.foreground, TextTone::Dark);
    }

    #[test]
    fn draft_problems_are_reported_with_a_fallback_preview() {
        let cases = [
            (
                ProfileDraft {
                    name: "x",
                    color: "#000000",
                    ..ProfileDraft::default()
                },
                BranchProfileProblem::EmptyBranch,
            ),
            (
                ProfileDraft {
                    branch: "dev",
                    color: "#000000",
                    ..ProfileDraft::default()
                },
                BranchProfileProblem::EmptyName,
            ),
            (
                ProfileDraft {
                    branch: "dev",
                    name: "x",
                    color: "red",
                    ..ProfileDraft::default()
                },
                BranchProfileProblem::InvalidColor,
            ),
            (
                ProfileDraft {
                    branch: "main",
                    name: "x",
                    color: "#000000",
                    ..ProfileDraft::default()
                },
                BranchProfileProblem::DuplicateBranch,
            ),
        ];
        for (draft, problem) in cases {
            let view = present_profile_draft(&profiles(), &draft);
            assert_eq!(view.problem, Some(problem), "{draft:?}");
        }
        let view = present_profile_draft(
            &profiles(),
            &ProfileDraft {
                branch: "dev",
                color: "nope",
                icon: 99,
                ..ProfileDraft::default()
            },
        );
        assert_eq!(view.preview.name, "dev");
        assert_eq!(view.preview.background, ProfileColor::FALLBACK);
        assert_eq!(view.preview.icon, 0);
    }
}
