//! Branch profiles: the banner above the main content, the push
//! confirmation (`ProfileBridge`), and the Profiles page of the repository
//! settings dialog (`RepoSettingsBridge`).

use cherry_git_domain::{BranchProfileProblem, ProfileColor, TextTone};
use slint::{Color, ComponentHandle, Model};

use super::main_area::{model, slint_int};
use crate::ui::{
    DropdownItem, MainWindow, ProfileBadgeData, ProfileBridge, ProfileProblemData, ProfileRowData,
    ProfileSwatchData, RepoSettingsBridge,
};
use crate::view_models::{ProfileBadge, ProfileDraftView, ProfileRow};

/// Near-black text on light profile colors.
const DARK_TEXT: Color = Color::from_rgb_u8(0x14, 0x16, 0x1b);
/// White text on dark profile colors.
const LIGHT_TEXT: Color = Color::from_rgb_u8(0xff, 0xff, 0xff);

fn color(color: ProfileColor) -> Color {
    Color::from_rgb_u8(color.red(), color.green(), color.blue())
}

/// The Slint form of `badge`.
pub(crate) fn badge_data(badge: &ProfileBadge) -> ProfileBadgeData {
    ProfileBadgeData {
        name: badge.name.as_str().into(),
        subject: badge.subject.as_str().into(),
        icon: slint_int(badge.icon),
        background: color(badge.background),
        foreground: match badge.foreground {
            TextTone::Dark => DARK_TEXT,
            TextTone::Light => LIGHT_TEXT,
        },
    }
}

/// Shows the checked-out branch's profile above the main content, or hides
/// it (`None`). The last profile stays set while the banner closes.
pub(crate) fn apply_profile_banner(window: &MainWindow, banner: Option<&ProfileBadge>) {
    let bridge = window.global::<ProfileBridge>();
    if let Some(badge) = banner {
        bridge.set_banner(badge_data(badge));
    }
    bridge.set_banner_shown(banner.is_some());
}

/// Opens the push confirmation for `branch` with its profile, or closes it
/// (`None`).
pub(crate) fn apply_push_confirm(window: &MainWindow, ask: Option<(&str, &ProfileBadge)>) {
    let bridge = window.global::<ProfileBridge>();
    if let Some((branch, badge)) = ask {
        bridge.set_push_branch(branch.into());
        bridge.set_push_profile(badge_data(badge));
    }
    bridge.set_push_confirm_open(ask.is_some());
}

/// Shows the saved profiles and the branches a new profile can be for.
pub(crate) fn apply_profile_rows(window: &MainWindow, rows: &[ProfileRow], branches: &[String]) {
    let bridge = window.global::<RepoSettingsBridge>();
    bridge.set_profiles(model(rows, |row| ProfileRowData {
        branch: row.branch.as_str().into(),
        badge: badge_data(&row.badge),
        confirm_push: row.confirm_push,
        branch_missing: row.branch_missing,
    }));
    bridge.set_profile_branches(model(branches, |branch| DropdownItem {
        label: branch.as_str().into(),
        enabled: true,
    }));
}

/// Opens the profile editor with its fields reset: the first branch, the
/// first swatch color and icon, and no confirmation.
pub(crate) fn open_profile_editor(window: &MainWindow, swatches: &[(String, ProfileColor)]) {
    let bridge = window.global::<RepoSettingsBridge>();
    bridge.set_profile_swatches(model(swatches, |(hex, swatch)| ProfileSwatchData {
        hex: hex.as_str().into(),
        color: color(*swatch),
    }));
    let has_branches = bridge.get_profile_branches().row_count() > 0;
    bridge.set_profile_branch(if has_branches { 0 } else { -1 });
    bridge.set_profile_name("".into());
    bridge.set_profile_subject("".into());
    bridge.set_profile_color(
        swatches
            .first()
            .map(|(hex, _)| hex.as_str())
            .unwrap_or_default()
            .into(),
    );
    bridge.set_profile_icon(0);
    bridge.set_profile_confirm_push(false);
    bridge.set_profile_editor_open(true);
}

/// Closes the profile editor.
pub(crate) fn close_profile_editor(window: &MainWindow) {
    window
        .global::<RepoSettingsBridge>()
        .set_profile_editor_open(false);
}

/// Shows whether the edited profile can be added and how it will look.
pub(crate) fn apply_profile_draft(window: &MainWindow, draft: &ProfileDraftView) {
    let bridge = window.global::<RepoSettingsBridge>();
    bridge.set_profile_problem(profile_problem_data(draft.problem));
    bridge.set_profile_preview(badge_data(&draft.preview));
}

fn profile_problem_data(problem: Option<BranchProfileProblem>) -> ProfileProblemData {
    match problem {
        None => ProfileProblemData::None,
        Some(BranchProfileProblem::EmptyBranch) => ProfileProblemData::EmptyBranch,
        Some(BranchProfileProblem::EmptyName) => ProfileProblemData::EmptyName,
        Some(BranchProfileProblem::NameTooLong) => ProfileProblemData::NameTooLong,
        Some(BranchProfileProblem::SubjectTooLong) => ProfileProblemData::SubjectTooLong,
        Some(BranchProfileProblem::InvalidColor) => ProfileProblemData::InvalidColor,
        Some(BranchProfileProblem::DuplicateBranch) => ProfileProblemData::DuplicateBranch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn badge(foreground: TextTone) -> ProfileBadge {
        ProfileBadge {
            name: "Production".to_owned(),
            subject: "Live".to_owned(),
            icon: 3,
            background: ProfileColor::rgb(1, 2, 3),
            foreground,
        }
    }

    #[test]
    fn badges_map_colors_and_text_tones() {
        let dark = badge_data(&badge(TextTone::Dark));
        assert_eq!(dark.name, "Production");
        assert_eq!(dark.subject, "Live");
        assert_eq!(dark.icon, 3);
        assert_eq!(dark.background, Color::from_rgb_u8(1, 2, 3));
        assert_eq!(dark.foreground, DARK_TEXT);
        assert_eq!(badge_data(&badge(TextTone::Light)).foreground, LIGHT_TEXT);
    }

    #[test]
    fn every_problem_maps_to_its_slint_value() {
        let cases = [
            (None, ProfileProblemData::None),
            (
                Some(BranchProfileProblem::EmptyBranch),
                ProfileProblemData::EmptyBranch,
            ),
            (
                Some(BranchProfileProblem::EmptyName),
                ProfileProblemData::EmptyName,
            ),
            (
                Some(BranchProfileProblem::NameTooLong),
                ProfileProblemData::NameTooLong,
            ),
            (
                Some(BranchProfileProblem::SubjectTooLong),
                ProfileProblemData::SubjectTooLong,
            ),
            (
                Some(BranchProfileProblem::InvalidColor),
                ProfileProblemData::InvalidColor,
            ),
            (
                Some(BranchProfileProblem::DuplicateBranch),
                ProfileProblemData::DuplicateBranch,
            ),
        ];
        for (problem, expected) in cases {
            assert_eq!(profile_problem_data(problem), expected);
        }
    }
}
