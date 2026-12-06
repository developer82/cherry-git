//! About view models → the Slint `AboutBridge` global.

use slint::{ComponentHandle, ModelRc, VecModel};

use super::main_area::model;
use super::readme::block_data;
use crate::ui::{
    AboutBridge, AboutLinkData, AboutLinkKind as SlintLinkKind, AboutStatus as SlintStatus,
    AboutUpdateState as SlintUpdateState, LicenseRowData, MainWindow,
};
use crate::view_models::{
    AboutLinkKind, AboutLinkView, AboutStatus, AboutUpdateState, AboutUpdateView, AboutViewModel,
    LicenseRowView, ReadmeBlockView,
};

/// Shows `view` in the About dialog. Must be called on the Slint event
/// loop thread.
pub(crate) fn apply_about(window: &MainWindow, view: &AboutViewModel) {
    let bridge = window.global::<AboutBridge>();
    bridge.set_app_name(view.name.as_str().into());
    bridge.set_version(view.version.as_str().into());
    bridge.set_build_number(view.build_number.as_str().into());
    bridge.set_build_date(view.build_date.as_str().into());
    bridge.set_copyright_year(view.copyright_year.as_str().into());
    bridge.set_developer(view.developer.as_str().into());
    bridge.set_os_name(view.os_name.as_str().into());
    bridge.set_os_version(view.os_version.as_str().into());
    bridge.set_architecture(view.architecture.as_str().into());
    bridge.set_runtime(view.runtime.as_str().into());
    bridge.set_framework(view.framework.as_str().into());
    bridge.set_build_profile(view.build_profile.as_str().into());
    bridge.set_language(view.language.as_str().into());
    bridge.set_system_loaded(view.system_loaded);
    bridge.set_links(model(&view.links, link_data));
    bridge.set_bug_report_url(view.bug_report_url.as_str().into());
    bridge.set_privacy_url(view.privacy_url.as_str().into());
    bridge.set_terms_url(view.terms_url.as_str().into());
    bridge.set_has_log_folder(view.has_log_folder);
}

/// Shows `status` under the Support buttons (`None` hides it).
pub(crate) fn apply_about_status(window: &MainWindow, status: AboutStatus) {
    window
        .global::<AboutBridge>()
        .set_status(status_to_slint(status));
}

fn status_to_slint(status: AboutStatus) -> SlintStatus {
    match status {
        AboutStatus::None => SlintStatus::None,
        AboutStatus::Copied => SlintStatus::Copied,
        AboutStatus::CopyFailed => SlintStatus::CopyFailed,
        AboutStatus::LinkFailed => SlintStatus::LinkFailed,
        AboutStatus::LogsFailed => SlintStatus::LogsFailed,
    }
}

fn link_data(link: &AboutLinkView) -> AboutLinkData {
    AboutLinkData {
        kind: match link.kind {
            AboutLinkKind::Website => SlintLinkKind::Website,
            AboutLinkKind::Repository => SlintLinkKind::Repository,
            AboutLinkKind::Documentation => SlintLinkKind::Documentation,
            AboutLinkKind::SupportEmail => SlintLinkKind::SupportEmail,
            AboutLinkKind::FeatureRequest => SlintLinkKind::FeatureRequest,
        },
        url: link.url.as_str().into(),
        display: link.display.as_str().into(),
    }
}

fn update_state_to_slint(state: AboutUpdateState) -> SlintUpdateState {
    match state {
        AboutUpdateState::Idle => SlintUpdateState::Idle,
        AboutUpdateState::Checking => SlintUpdateState::Checking,
        AboutUpdateState::UpToDate => SlintUpdateState::UpToDate,
        AboutUpdateState::Failed => SlintUpdateState::Failed,
        AboutUpdateState::Unsupported => SlintUpdateState::Unsupported,
        AboutUpdateState::Available => SlintUpdateState::Available,
        AboutUpdateState::Downloading => SlintUpdateState::Downloading,
        AboutUpdateState::Ready => SlintUpdateState::Ready,
        AboutUpdateState::Installing => SlintUpdateState::Installing,
    }
}

/// Shows `view` in the About dialog's update row. Must be called on the
/// Slint event loop thread.
pub(crate) fn apply_about_update(window: &MainWindow, view: &AboutUpdateView) {
    let bridge = window.global::<AboutBridge>();
    bridge.set_update_state(update_state_to_slint(view.state));
    bridge.set_update_version(view.version.as_str().into());
    bridge.set_update_percent(i32::from(view.percent));
}

/// Shows the changelog's `blocks` (`None`: still loading). Must be called
/// on the Slint event loop thread.
pub(crate) fn apply_changelog(window: &MainWindow, blocks: Option<&[ReadmeBlockView]>) {
    let bridge = window.global::<AboutBridge>();
    bridge.set_changelog_loaded(blocks.is_some());
    bridge.set_changelog_blocks(model(blocks.unwrap_or_default(), block_data));
}

/// What the Open Source Licenses dialog shows.
pub(crate) struct LicensesView<'a> {
    /// Whether the list has been read.
    pub loaded: bool,
    /// Cherry Git's own license.
    pub own: &'a str,
    /// Components matching the search.
    pub rows: Vec<LicenseRowView>,
    /// Number of components in all.
    pub total: usize,
    /// Selected row in `rows`, if any.
    pub selected: Option<usize>,
    /// License texts of the selected component.
    pub text: &'a str,
}

/// Shows `view` in the Open Source Licenses dialog. Must be called on the
/// Slint event loop thread.
pub(crate) fn apply_licenses(window: &MainWindow, view: &LicensesView<'_>) {
    let bridge = window.global::<AboutBridge>();
    bridge.set_licenses_loaded(view.loaded);
    bridge.set_own_license(view.own.into());
    let rows: Vec<LicenseRowData> = view.rows.iter().map(license_row_data).collect();
    bridge.set_licenses(ModelRc::new(VecModel::from(rows)));
    bridge.set_license_total(i32::try_from(view.total).unwrap_or(i32::MAX));
    bridge.set_selected_license(
        view.selected
            .and_then(|index| i32::try_from(index).ok())
            .unwrap_or(-1),
    );
    bridge.set_license_text(view.text.into());
}

/// Shows the selected component and its license texts, keeping the list.
/// Must be called on the Slint event loop thread.
pub(crate) fn apply_license_selection(window: &MainWindow, selected: Option<usize>, text: &str) {
    let bridge = window.global::<AboutBridge>();
    bridge.set_selected_license(
        selected
            .and_then(|index| i32::try_from(index).ok())
            .unwrap_or(-1),
    );
    bridge.set_license_text(text.into());
}

fn license_row_data(row: &LicenseRowView) -> LicenseRowData {
    LicenseRowData {
        name: row.name.as_str().into(),
        version: row.version.as_str().into(),
        license: row.license.as_str().into(),
        homepage: row.homepage.as_str().into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_update_state_maps() {
        let pairs = [
            (AboutUpdateState::Idle, SlintUpdateState::Idle),
            (AboutUpdateState::Checking, SlintUpdateState::Checking),
            (AboutUpdateState::UpToDate, SlintUpdateState::UpToDate),
            (AboutUpdateState::Failed, SlintUpdateState::Failed),
            (AboutUpdateState::Unsupported, SlintUpdateState::Unsupported),
            (AboutUpdateState::Available, SlintUpdateState::Available),
            (AboutUpdateState::Downloading, SlintUpdateState::Downloading),
            (AboutUpdateState::Ready, SlintUpdateState::Ready),
            (AboutUpdateState::Installing, SlintUpdateState::Installing),
        ];
        for (state, expected) in pairs {
            assert_eq!(update_state_to_slint(state), expected);
        }
    }

    #[test]
    fn every_status_maps() {
        let pairs = [
            (AboutStatus::None, SlintStatus::None),
            (AboutStatus::Copied, SlintStatus::Copied),
            (AboutStatus::CopyFailed, SlintStatus::CopyFailed),
            (AboutStatus::LinkFailed, SlintStatus::LinkFailed),
            (AboutStatus::LogsFailed, SlintStatus::LogsFailed),
        ];
        for (status, expected) in pairs {
            assert_eq!(status_to_slint(status), expected);
        }
    }

    #[test]
    fn every_link_kind_maps() {
        let pairs = [
            (AboutLinkKind::Website, SlintLinkKind::Website),
            (AboutLinkKind::Repository, SlintLinkKind::Repository),
            (AboutLinkKind::Documentation, SlintLinkKind::Documentation),
            (AboutLinkKind::SupportEmail, SlintLinkKind::SupportEmail),
            (AboutLinkKind::FeatureRequest, SlintLinkKind::FeatureRequest),
        ];
        for (kind, expected) in pairs {
            let data = link_data(&AboutLinkView {
                kind,
                url: "https://a".to_owned(),
                display: "a".to_owned(),
            });
            assert_eq!(data.display, "a");
            assert_eq!(data.kind, expected);
            assert_eq!(data.url, "https://a");
        }
    }
}
