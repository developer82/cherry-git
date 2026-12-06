//! About presenter: the About dialog's identity, links, system details,
//! and update row; the license list; and the changelog.

use cherry_git_application::UpdatePhase;
use cherry_git_domain::{
    AppMetadata, Language, LicenseText, LinkKind, ProjectLinks, ReleaseNotes, SystemInfo,
    ThirdPartyComponent, component_matches, parse_readme,
};

use crate::presenters::readme::present_readme;
use crate::view_models::{
    AboutLinkKind, AboutLinkView, AboutUpdateState, AboutUpdateView, AboutViewModel,
    LicenseRowView, ReadmeBlockView,
};

/// How the last update check ended, for the About dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CheckOutcome {
    /// No check has finished since the last one started.
    #[default]
    None,
    /// Nothing newer was found.
    UpToDate,
    /// The check failed.
    Failed,
    /// This copy cannot update itself.
    Unsupported,
}

/// The About dialog for `app` with `links`; `system` once it has been
/// read. Missing values are left empty (and are not shown).
#[must_use]
pub fn present_about(
    app: &AppMetadata,
    links: &ProjectLinks,
    system: Option<&SystemInfo>,
    has_log_folder: bool,
) -> AboutViewModel {
    let link = |kind| links.get(kind).unwrap_or_default();
    let mut row: Vec<AboutLinkView> = links
        .available()
        .into_iter()
        .filter_map(|(kind, url)| {
            let kind = match kind {
                LinkKind::Website => AboutLinkKind::Website,
                LinkKind::Repository => AboutLinkKind::Repository,
                LinkKind::Documentation => AboutLinkKind::Documentation,
                LinkKind::SupportEmail => AboutLinkKind::SupportEmail,
                LinkKind::FeatureRequest => AboutLinkKind::FeatureRequest,
                // Report a Bug covers the issue tracker; Report a Bug,
                // privacy, and terms are actions or footer links.
                LinkKind::Issues
                | LinkKind::BugReport
                | LinkKind::PrivacyPolicy
                | LinkKind::TermsOfUse => return None,
            };
            let display = display_url(&url);
            Some(AboutLinkView { kind, url, display })
        })
        .collect();
    // Website, source, documentation, feature requests, then support.
    row.sort_by_key(|link| link_rank(link.kind));
    let text = |value: Option<&String>| value.cloned().unwrap_or_default();
    let mut view = AboutViewModel {
        name: app.name.clone(),
        version: app.version.to_string(),
        build_number: text(app.build.number.as_ref()),
        build_date: text(app.build.date.as_ref()),
        copyright_year: app.copyright_year.clone(),
        developer: app.developer.clone(),
        links: row,
        bug_report_url: link(LinkKind::BugReport),
        privacy_url: link(LinkKind::PrivacyPolicy),
        terms_url: link(LinkKind::TermsOfUse),
        has_log_folder,
        ..AboutViewModel::default()
    };
    if let Some(system) = system {
        view.system_loaded = true;
        view.os_name.clone_from(&system.os_name);
        view.os_version = text(system.os_version.as_ref());
        view.architecture.clone_from(&system.architecture);
        view.runtime = text(system.runtime.as_ref());
        view.framework = text(system.framework.as_ref());
        view.build_profile = text(system.build_profile.as_ref());
        view.language = text(system.language.as_ref());
    }
    view
}

/// The interface language as the system report names it (English, with
/// its tag): `Hebrew (he)`.
#[must_use]
pub fn report_language(language: Language) -> String {
    let name = match language {
        Language::EnglishUs => "English (US)",
        Language::Spanish => "Spanish",
        Language::ChineseSimplified => "Chinese (Simplified)",
        Language::Hindi => "Hindi",
        Language::Russian => "Russian",
        Language::Hebrew => "Hebrew",
    };
    format!("{name} ({})", language.code())
}

/// The About dialog's update row for `phase`, after a check that ended
/// with `outcome`.
#[must_use]
pub fn present_about_update(phase: &UpdatePhase, outcome: CheckOutcome) -> AboutUpdateView {
    let view = |state, version: String, percent| AboutUpdateView {
        state,
        version,
        percent,
    };
    match phase {
        UpdatePhase::Idle => view(
            match outcome {
                CheckOutcome::None => AboutUpdateState::Idle,
                CheckOutcome::UpToDate => AboutUpdateState::UpToDate,
                CheckOutcome::Failed => AboutUpdateState::Failed,
                CheckOutcome::Unsupported => AboutUpdateState::Unsupported,
            },
            String::new(),
            0,
        ),
        UpdatePhase::Checking { .. } => view(AboutUpdateState::Checking, String::new(), 0),
        UpdatePhase::Available(candidate) => view(
            AboutUpdateState::Available,
            candidate.version.to_string(),
            0,
        ),
        UpdatePhase::Downloading { candidate, percent } => view(
            AboutUpdateState::Downloading,
            candidate.version.to_string(),
            *percent,
        ),
        UpdatePhase::Ready(pending) => {
            view(AboutUpdateState::Ready, pending.version.to_string(), 100)
        }
        UpdatePhase::Installing(pending) => view(
            AboutUpdateState::Installing,
            pending.version.to_string(),
            100,
        ),
    }
}

/// Indexes into `components` of those matching `query`, in order.
#[must_use]
pub fn matching_components(components: &[ThirdPartyComponent], query: &str) -> Vec<usize> {
    components
        .iter()
        .enumerate()
        .filter(|(_, component)| component_matches(component, query))
        .map(|(index, _)| index)
        .collect()
}

/// The list row of `component`.
#[must_use]
pub fn license_row(component: &ThirdPartyComponent) -> LicenseRowView {
    LicenseRowView {
        name: component.name.clone(),
        version: component.version.clone(),
        license: component.license.clone(),
        homepage: component.homepage.clone().unwrap_or_default(),
    }
}

/// The license texts of one component, one after another under their
/// titles.
#[must_use]
pub fn license_document(texts: &[LicenseText]) -> String {
    texts
        .iter()
        .map(|text| format!("── {} ──\n\n{}", text.title, text.text.trim_end()))
        .collect::<Vec<_>>()
        .join("\n\n\n")
}

/// The changelog: each release's notes, newest first, as README blocks.
#[must_use]
pub fn present_changelog(notes: &[ReleaseNotes]) -> Vec<ReadmeBlockView> {
    notes
        .iter()
        .flat_map(|note| present_readme(&parse_readme(&note.markdown)))
        .collect()
}

fn link_rank(kind: AboutLinkKind) -> u8 {
    match kind {
        AboutLinkKind::Website => 0,
        AboutLinkKind::Repository => 1,
        AboutLinkKind::Documentation => 2,
        AboutLinkKind::FeatureRequest => 3,
        AboutLinkKind::SupportEmail => 4,
    }
}

/// `url` as shown next to a link: without `https://`, `http://`, or
/// `mailto:`, and without a trailing slash.
#[must_use]
pub fn display_url(url: &str) -> String {
    let rest = ["https://", "http://", "mailto:"]
        .iter()
        .find_map(|scheme| url.strip_prefix(scheme))
        .unwrap_or(url);
    rest.strip_suffix('/').unwrap_or(rest).to_owned()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use cherry_git_domain::{AppVersion, BuildInfo, PendingUpdate, ReleaseAsset, UpdateCandidate};

    use super::*;
    use crate::view_models::ReadmeBlockKind;

    fn app(build: BuildInfo) -> AppMetadata {
        AppMetadata {
            name: "Cherry Git".to_owned(),
            version: AppVersion::new(0, 1, 0),
            build,
            copyright_year: "2026".to_owned(),
            developer: "Dev".to_owned(),
        }
    }

    #[test]
    fn identity_and_links_are_shown_before_the_system_is_read() {
        let links = ProjectLinks::from_github("o/r", Some("https://example.com"));
        let view = present_about(
            &app(BuildInfo::new(Some("abc1234"), Some("2026-12-05"))),
            &links,
            None,
            true,
        );
        assert_eq!(view.name, "Cherry Git");
        assert_eq!(view.version, "0.1.0");
        assert_eq!(view.build_number, "abc1234");
        assert_eq!(view.build_date, "2026-12-05");
        assert_eq!(view.copyright_year, "2026");
        assert_eq!(view.developer, "Dev");
        assert!(!view.system_loaded);
        assert!(view.os_name.is_empty());
        assert!(view.has_log_folder);
        let kinds: Vec<AboutLinkKind> = view.links.iter().map(|link| link.kind).collect();
        assert_eq!(
            kinds,
            [
                AboutLinkKind::Website,
                AboutLinkKind::Repository,
                AboutLinkKind::FeatureRequest
            ]
        );
        assert_eq!(
            view.bug_report_url,
            "https://github.com/o/r/issues/new?labels=bug"
        );
        assert!(view.privacy_url.is_empty());
        assert!(view.terms_url.is_empty());
    }

    #[test]
    fn missing_build_details_and_links_stay_empty() {
        let view = present_about(
            &app(BuildInfo::default()),
            &ProjectLinks::default(),
            None,
            false,
        );
        assert!(view.build_number.is_empty());
        assert!(view.build_date.is_empty());
        assert!(view.links.is_empty());
        assert!(view.bug_report_url.is_empty());
        assert!(!view.has_log_folder);
    }

    #[test]
    fn displayed_links_drop_the_scheme_and_trailing_slash() {
        assert_eq!(
            display_url("https://github.com/owner/repo"),
            "github.com/owner/repo"
        );
        assert_eq!(
            display_url("http://cherrygit.susita.com/"),
            "cherrygit.susita.com"
        );
        assert_eq!(display_url("mailto:help@example.com"), "help@example.com");
        assert_eq!(display_url("ftp://x"), "ftp://x");
        assert_eq!(display_url(""), "");
    }

    #[test]
    fn support_and_legal_links_go_to_their_actions() {
        let links = ProjectLinks {
            documentation: Some("https://docs".to_owned()),
            support_email: Some("help@example.com".to_owned()),
            privacy_policy: Some("https://privacy".to_owned()),
            terms_of_use: Some("https://terms".to_owned()),
            ..ProjectLinks::default()
        };
        let view = present_about(&app(BuildInfo::default()), &links, None, false);
        assert_eq!(
            view.links,
            [
                AboutLinkView {
                    kind: AboutLinkKind::Documentation,
                    url: "https://docs".to_owned(),
                    display: "docs".to_owned(),
                },
                AboutLinkView {
                    kind: AboutLinkKind::SupportEmail,
                    url: "mailto:help@example.com".to_owned(),
                    display: "help@example.com".to_owned(),
                }
            ]
        );
        assert_eq!(view.privacy_url, "https://privacy");
        assert_eq!(view.terms_url, "https://terms");
    }

    #[test]
    fn system_details_are_shown_once_read() {
        let system = SystemInfo {
            os_name: "macOS".to_owned(),
            os_version: Some("15.1".to_owned()),
            architecture: "aarch64".to_owned(),
            runtime: Some("rustc 1.95.0".to_owned()),
            framework: None,
            build_profile: Some("debug".to_owned()),
            language: Some("Hebrew (he)".to_owned()),
        };
        let view = present_about(
            &app(BuildInfo::default()),
            &ProjectLinks::default(),
            Some(&system),
            false,
        );
        assert!(view.system_loaded);
        assert_eq!(view.os_name, "macOS");
        assert_eq!(view.os_version, "15.1");
        assert_eq!(view.architecture, "aarch64");
        assert_eq!(view.runtime, "rustc 1.95.0");
        assert_eq!(view.framework, "");
        assert_eq!(view.build_profile, "debug");
        assert_eq!(view.language, "Hebrew (he)");
    }

    #[test]
    fn report_languages_name_the_language_and_tag() {
        assert_eq!(report_language(Language::EnglishUs), "English (US) (en-US)");
        assert_eq!(report_language(Language::Hebrew), "Hebrew (he)");
        for language in Language::ALL {
            assert!(report_language(language).ends_with(&format!("({})", language.code())));
        }
    }

    fn candidate() -> UpdateCandidate {
        let asset = ReleaseAsset {
            name: "a".into(),
            download_url: "https://example.com/a".into(),
            size: 1,
        };
        UpdateCandidate {
            version: AppVersion::parse("1.2.0").unwrap(),
            archive: asset.clone(),
            checksums: asset,
        }
    }

    fn pending() -> PendingUpdate {
        PendingUpdate {
            version: AppVersion::parse("1.2.0").unwrap(),
            archive_path: PathBuf::from("a"),
            sha256: [0; 32],
        }
    }

    #[test]
    fn idle_shows_the_last_check_outcome() {
        let pairs = [
            (CheckOutcome::None, AboutUpdateState::Idle),
            (CheckOutcome::UpToDate, AboutUpdateState::UpToDate),
            (CheckOutcome::Failed, AboutUpdateState::Failed),
            (CheckOutcome::Unsupported, AboutUpdateState::Unsupported),
        ];
        for (outcome, state) in pairs {
            let view = present_about_update(&UpdatePhase::Idle, outcome);
            assert_eq!(
                view,
                AboutUpdateView {
                    state,
                    ..AboutUpdateView::default()
                }
            );
        }
    }

    #[test]
    fn every_phase_maps_to_its_state_and_version() {
        let checking = UpdatePhase::Checking {
            manual: false,
            previous: Some(candidate()),
        };
        assert_eq!(
            present_about_update(&checking, CheckOutcome::UpToDate).state,
            AboutUpdateState::Checking
        );
        let available =
            present_about_update(&UpdatePhase::Available(candidate()), CheckOutcome::None);
        assert_eq!(available.state, AboutUpdateState::Available);
        assert_eq!(available.version, "1.2.0");
        let downloading = present_about_update(
            &UpdatePhase::Downloading {
                candidate: candidate(),
                percent: 42,
            },
            CheckOutcome::None,
        );
        assert_eq!(
            (downloading.state, downloading.percent),
            (AboutUpdateState::Downloading, 42)
        );
        let ready = present_about_update(&UpdatePhase::Ready(pending()), CheckOutcome::None);
        assert_eq!(
            (ready.state, ready.version.as_str()),
            (AboutUpdateState::Ready, "1.2.0")
        );
        let installing =
            present_about_update(&UpdatePhase::Installing(pending()), CheckOutcome::None);
        assert_eq!(installing.state, AboutUpdateState::Installing);
    }

    fn component(name: &str, license: &str, homepage: Option<&str>) -> ThirdPartyComponent {
        ThirdPartyComponent {
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
            license: license.to_owned(),
            homepage: homepage.map(str::to_owned),
            texts: Vec::new(),
        }
    }

    #[test]
    fn license_search_keeps_matching_components_in_order() {
        let components = [
            component("serde", "MIT OR Apache-2.0", None),
            component("slint", "GPL-3.0-only OR LicenseRef-Slint", None),
            component("notify", "CC0-1.0", None),
        ];
        assert_eq!(matching_components(&components, ""), [0, 1, 2]);
        assert_eq!(matching_components(&components, "s"), [0, 1]);
        assert_eq!(matching_components(&components, "cc0"), [2]);
        assert!(matching_components(&components, "zzz").is_empty());
    }

    #[test]
    fn license_rows_show_a_missing_homepage_as_empty() {
        let row = license_row(&component("a", "MIT", None));
        assert_eq!(row.homepage, "");
        assert_eq!((row.name.as_str(), row.version.as_str()), ("a", "1.0.0"));
        let row = license_row(&component("a", "MIT", Some("https://a")));
        assert_eq!(row.homepage, "https://a");
        assert_eq!(row.license, "MIT");
    }

    #[test]
    fn license_documents_join_texts_under_their_titles() {
        let text = |title: &str, body: &str| LicenseText {
            id: title.to_owned(),
            title: title.to_owned(),
            text: body.to_owned(),
        };
        assert_eq!(license_document(&[]), "");
        assert_eq!(
            license_document(&[text("MIT", "M\n"), text("NOTICE", "N")]),
            "── MIT ──\n\nM\n\n\n── NOTICE ──\n\nN"
        );
    }

    #[test]
    fn the_changelog_lists_each_release_in_order() {
        let notes = [
            ReleaseNotes {
                version: AppVersion::new(0, 2, 0),
                markdown: "# 0.2.0\n\n- New".to_owned(),
            },
            ReleaseNotes {
                version: AppVersion::new(0, 1, 0),
                markdown: "# 0.1.0".to_owned(),
            },
        ];
        let blocks = present_changelog(&notes);
        let headings: Vec<&str> = blocks
            .iter()
            .filter(|block| block.kind == ReadmeBlockKind::Heading)
            .map(|block| block.plain.as_str())
            .collect();
        assert_eq!(headings, ["0.2.0", "0.1.0"]);
        assert!(present_changelog(&[]).is_empty());
    }
}
