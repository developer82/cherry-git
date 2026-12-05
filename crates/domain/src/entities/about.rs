//! What the About dialog shows: the application's identity, its project
//! links, the computer it runs on, its release notes, and the third-party
//! components it ships with.

use crate::value_objects::app_version::AppVersion;

/// The build a running copy came from. Each part is known only when the
/// build recorded it (for example, `git` was not available).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildInfo {
    /// Build identifier, such as a short commit hash (`a1b2c3d`, or
    /// `a1b2c3d-dirty` for uncommitted changes) or a CI build number.
    pub number: Option<String>,
    /// UTC date the build was made, `YYYY-MM-DD`.
    pub date: Option<String>,
}

impl BuildInfo {
    /// Build information from optional recorded values; blank values count
    /// as missing.
    #[must_use]
    pub fn new(number: Option<&str>, date: Option<&str>) -> Self {
        let present = |value: Option<&str>| {
            value
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        Self {
            number: present(number),
            date: present(date),
        }
    }
}

/// The application's identity, as the About dialog presents it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppMetadata {
    /// Product name, such as `Cherry Git`.
    pub name: String,
    /// The running version.
    pub version: AppVersion,
    /// Where the running copy was built.
    pub build: BuildInfo,
    /// Year (or years, `2026–2027`) of the copyright notice.
    pub copyright_year: String,
    /// Developer or company that holds the copyright.
    pub developer: String,
}

/// A kind of project link, in the order the About dialog lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LinkKind {
    /// The official website.
    Website,
    /// The source repository.
    Repository,
    /// User documentation.
    Documentation,
    /// Support by email (a `mailto:` address).
    SupportEmail,
    /// The issue tracker.
    Issues,
    /// A form to report a bug.
    BugReport,
    /// A form to request a feature.
    FeatureRequest,
    /// The privacy policy.
    PrivacyPolicy,
    /// The terms of use.
    TermsOfUse,
}

/// The project's web links; a link the project does not have is `None`
/// and is not shown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectLinks {
    /// The official website.
    pub website: Option<String>,
    /// The source repository.
    pub repository: Option<String>,
    /// User documentation.
    pub documentation: Option<String>,
    /// Support email address (without `mailto:`).
    pub support_email: Option<String>,
    /// The issue tracker.
    pub issues: Option<String>,
    /// A form to report a bug.
    pub bug_report: Option<String>,
    /// A form to request a feature.
    pub feature_request: Option<String>,
    /// The privacy policy.
    pub privacy_policy: Option<String>,
    /// The terms of use.
    pub terms_of_use: Option<String>,
}

impl ProjectLinks {
    /// Links for a project hosted on GitHub as `owner/name`, with an
    /// optional website: the repository, its issues, and new-issue forms
    /// for bugs and feature requests (labelled `bug` and `enhancement`).
    /// A `repository` that is not `owner/name` gives no GitHub links.
    #[must_use]
    pub fn from_github(repository: &str, website: Option<&str>) -> Self {
        let website = website
            .map(str::trim)
            .filter(|url| is_https_url(url) || url.starts_with("http://"))
            .map(str::to_owned);
        let Some((owner, name)) = repository
            .split_once('/')
            .filter(|(owner, name)| is_github_segment(owner) && is_github_segment(name))
        else {
            return Self {
                website,
                ..Self::default()
            };
        };
        let base = format!("https://github.com/{owner}/{name}");
        Self {
            website,
            issues: Some(format!("{base}/issues")),
            bug_report: Some(format!("{base}/issues/new?labels=bug")),
            feature_request: Some(format!("{base}/issues/new?labels=enhancement")),
            repository: Some(base),
            ..Self::default()
        }
    }

    /// The links the project has, in [`LinkKind`] order, as addresses to
    /// open (`mailto:` for the support email).
    #[must_use]
    pub fn available(&self) -> Vec<(LinkKind, String)> {
        [
            (LinkKind::Website, &self.website),
            (LinkKind::Repository, &self.repository),
            (LinkKind::Documentation, &self.documentation),
            (LinkKind::SupportEmail, &self.support_email),
            (LinkKind::Issues, &self.issues),
            (LinkKind::BugReport, &self.bug_report),
            (LinkKind::FeatureRequest, &self.feature_request),
            (LinkKind::PrivacyPolicy, &self.privacy_policy),
            (LinkKind::TermsOfUse, &self.terms_of_use),
        ]
        .into_iter()
        .filter_map(|(kind, value)| {
            let value = value.as_deref()?.trim();
            if value.is_empty() {
                return None;
            }
            let address = if kind == LinkKind::SupportEmail {
                format!("mailto:{value}")
            } else {
                value.to_owned()
            };
            Some((kind, address))
        })
        .collect()
    }

    /// The address of the link of `kind`, if the project has it.
    #[must_use]
    pub fn get(&self, kind: LinkKind) -> Option<String> {
        self.available()
            .into_iter()
            .find_map(|(found, address)| (found == kind).then_some(address))
    }
}

fn is_https_url(url: &str) -> bool {
    url.starts_with("https://") && url.len() > "https://".len()
}

/// A GitHub owner or repository name: letters, digits, `-`, `_`, `.`.
fn is_github_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The computer and runtime the application runs on. Holds no paths, user
/// names, or other personal data, so it can be copied into a bug report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SystemInfo {
    /// Operating system name, such as `macOS`, `Windows`, or `Linux`.
    pub os_name: String,
    /// Operating system release, such as `15.1` or `Ubuntu 24.04`.
    pub os_version: Option<String>,
    /// Processor architecture, such as `aarch64` or `x86_64`.
    pub architecture: String,
    /// The compiler the application was built with, such as `rustc 1.95.0`.
    pub runtime: Option<String>,
    /// The UI framework, such as `Slint 1.19.0`.
    pub framework: Option<String>,
    /// Build profile, `release` or `debug`.
    pub build_profile: Option<String>,
    /// The interface language, such as `English`.
    pub language: Option<String>,
}

/// One release's notes, as Markdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseNotes {
    /// The release they describe.
    pub version: AppVersion,
    /// The notes, in Markdown.
    pub markdown: String,
}

/// Sorts `notes` newest version first.
pub fn sort_release_notes(notes: &mut [ReleaseNotes]) {
    notes.sort_by(|a, b| b.version.cmp(&a.version));
}

/// A third-party component shipped with the application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThirdPartyComponent {
    /// Package name, such as `serde`.
    pub name: String,
    /// The shipped version.
    pub version: String,
    /// License as published by the project (an SPDX expression such as
    /// `MIT OR Apache-2.0`).
    pub license: String,
    /// Source repository or homepage, if published.
    pub homepage: Option<String>,
    /// Identifiers of the license texts ([`LicenseText::id`]) that apply.
    pub texts: Vec<String>,
}

/// The full text of a license (or a component's own notice file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LicenseText {
    /// Identifier components refer to.
    pub id: String,
    /// Heading, such as `MIT License`.
    pub title: String,
    /// The text, verbatim.
    pub text: String,
}

/// Whether `component` matches a search: `query` appears (ignoring case) in
/// its name or license. An empty query matches everything.
#[must_use]
pub fn component_matches(component: &ThirdPartyComponent, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || component.name.to_lowercase().contains(&query)
        || component.license.to_lowercase().contains(&query)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_info_ignores_blank_values() {
        assert_eq!(
            BuildInfo::new(Some(" abc1234 "), Some("")),
            BuildInfo {
                number: Some("abc1234".to_owned()),
                date: None
            }
        );
        assert_eq!(BuildInfo::new(None, None), BuildInfo::default());
    }

    #[test]
    fn github_links_are_derived_from_owner_and_name() {
        let links = ProjectLinks::from_github("owner/repo", Some("https://example.com"));
        assert_eq!(links.website.as_deref(), Some("https://example.com"));
        assert_eq!(
            links.repository.as_deref(),
            Some("https://github.com/owner/repo")
        );
        assert_eq!(
            links.issues.as_deref(),
            Some("https://github.com/owner/repo/issues")
        );
        assert_eq!(
            links.bug_report.as_deref(),
            Some("https://github.com/owner/repo/issues/new?labels=bug")
        );
        assert_eq!(
            links.feature_request.as_deref(),
            Some("https://github.com/owner/repo/issues/new?labels=enhancement")
        );
        assert!(links.documentation.is_none());
        assert!(links.support_email.is_none());
        assert!(links.privacy_policy.is_none());
        assert!(links.terms_of_use.is_none());
    }

    #[test]
    fn an_invalid_repository_gives_no_github_links() {
        for repository in ["", "owner", "owner/", "/repo", "a/b/c", "../x", "o w/n"] {
            let links = ProjectLinks::from_github(repository, None);
            assert_eq!(links, ProjectLinks::default(), "{repository}");
        }
    }

    #[test]
    fn a_website_must_be_a_web_address() {
        assert!(
            ProjectLinks::from_github("o/r", Some("javascript:alert(1)"))
                .website
                .is_none()
        );
        assert!(
            ProjectLinks::from_github("o/r", Some("https://"))
                .website
                .is_none()
        );
        assert_eq!(
            ProjectLinks::from_github("o/r", Some("http://example.com"))
                .website
                .as_deref(),
            Some("http://example.com")
        );
    }

    #[test]
    fn available_links_skip_missing_ones_and_keep_order() {
        let links = ProjectLinks {
            terms_of_use: Some("https://t".to_owned()),
            website: Some("https://w".to_owned()),
            support_email: Some("help@example.com".to_owned()),
            documentation: Some("  ".to_owned()),
            ..ProjectLinks::default()
        };
        assert_eq!(
            links.available(),
            vec![
                (LinkKind::Website, "https://w".to_owned()),
                (LinkKind::SupportEmail, "mailto:help@example.com".to_owned()),
                (LinkKind::TermsOfUse, "https://t".to_owned()),
            ]
        );
        assert_eq!(
            links.get(LinkKind::TermsOfUse).as_deref(),
            Some("https://t")
        );
        assert_eq!(links.get(LinkKind::Documentation), None);
        assert!(ProjectLinks::default().available().is_empty());
    }

    #[test]
    fn release_notes_sort_newest_first() {
        let note = |version: &str| ReleaseNotes {
            version: AppVersion::parse(version).unwrap(),
            markdown: String::new(),
        };
        let mut notes = vec![
            note("0.1.0"),
            note("0.10.0"),
            note("0.2.0-beta.1"),
            note("0.2.0"),
        ];
        sort_release_notes(&mut notes);
        let order: Vec<String> = notes.iter().map(|n| n.version.to_string()).collect();
        assert_eq!(order, ["0.10.0", "0.2.0", "0.2.0-beta.1", "0.1.0"]);
    }

    #[test]
    fn components_match_by_name_or_license_ignoring_case() {
        let component = ThirdPartyComponent {
            name: "serde_json".to_owned(),
            version: "1.0.0".to_owned(),
            license: "MIT OR Apache-2.0".to_owned(),
            homepage: None,
            texts: Vec::new(),
        };
        assert!(component_matches(&component, ""));
        assert!(component_matches(&component, "  "));
        assert!(component_matches(&component, "SERDE"));
        assert!(component_matches(&component, "apache"));
        assert!(!component_matches(&component, "gpl"));
    }
}
