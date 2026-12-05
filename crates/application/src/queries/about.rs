//! What the About dialog shows: application identity, project links, the
//! computer it runs on, release notes, and third-party licenses.

use std::path::PathBuf;
use std::sync::Arc;

use cherry_git_domain::{
    AppMetadata, LicenseText, ProjectLinks, ReleaseNotes, SystemInfo, ThirdPartyComponent,
    sort_release_notes,
};

use crate::ports::about::{LicenseCatalog, LogLocation, ReleaseNotesSource, SystemInfoProvider};

/// Everything the About dialog's main view shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AboutInfo {
    /// The application's identity and build.
    pub app: AppMetadata,
    /// The project's links (missing ones are not shown).
    pub links: ProjectLinks,
    /// The computer and runtime.
    pub system: SystemInfo,
    /// The folder logs are written to, if any (Open Logs Folder).
    pub log_folder: Option<PathBuf>,
}

/// Loads [`AboutInfo`]. May query the OS; run it off the UI thread.
#[derive(Clone)]
pub struct LoadAboutInfo {
    app: AppMetadata,
    links: ProjectLinks,
    system: Arc<dyn SystemInfoProvider>,
    logs: Arc<dyn LogLocation>,
}

impl LoadAboutInfo {
    /// Creates the query with the application's identity and links and
    /// the injected ports.
    #[must_use]
    pub fn new(
        app: AppMetadata,
        links: ProjectLinks,
        system: Arc<dyn SystemInfoProvider>,
        logs: Arc<dyn LogLocation>,
    ) -> Self {
        Self {
            app,
            links,
            system,
            logs,
        }
    }

    /// The application's identity, without querying the OS.
    #[must_use]
    pub fn app(&self) -> &AppMetadata {
        &self.app
    }

    /// The project's links, without querying the OS.
    #[must_use]
    pub fn links(&self) -> ProjectLinks {
        self.links.clone()
    }

    /// The About information.
    #[must_use]
    pub fn execute(&self) -> AboutInfo {
        AboutInfo {
            app: self.app.clone(),
            links: self.links.clone(),
            system: self.system.system_info(),
            log_folder: self.logs.log_folder(),
        }
    }
}

/// Loads the bundled release notes, newest first.
#[derive(Clone)]
pub struct LoadReleaseNotes {
    source: Arc<dyn ReleaseNotesSource>,
}

impl LoadReleaseNotes {
    /// Creates the query with the injected port.
    #[must_use]
    pub fn new(source: Arc<dyn ReleaseNotesSource>) -> Self {
        Self { source }
    }

    /// The release notes, newest version first.
    #[must_use]
    pub fn execute(&self) -> Vec<ReleaseNotes> {
        let mut notes = self.source.release_notes();
        sort_release_notes(&mut notes);
        notes
    }
}

/// The application's license and its third-party components.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LicenseOverview {
    /// The application's own license.
    pub own: LicenseText,
    /// Third-party components, sorted by name (ignoring case), then version.
    pub components: Vec<ThirdPartyComponent>,
}

/// Loads the license overview and license texts.
#[derive(Clone)]
pub struct LoadLicenses {
    catalog: Arc<dyn LicenseCatalog>,
}

impl LoadLicenses {
    /// Creates the query with the injected port.
    #[must_use]
    pub fn new(catalog: Arc<dyn LicenseCatalog>) -> Self {
        Self { catalog }
    }

    /// The license overview.
    #[must_use]
    pub fn execute(&self) -> LicenseOverview {
        let mut components = self.catalog.components();
        components.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then_with(|| a.version.cmp(&b.version))
        });
        LicenseOverview {
            own: self.catalog.own_license(),
            components,
        }
    }

    /// The license texts that apply to `component`, in its order; texts
    /// that are not bundled are skipped.
    #[must_use]
    pub fn texts(&self, component: &ThirdPartyComponent) -> Vec<LicenseText> {
        component
            .texts
            .iter()
            .filter_map(|id| self.catalog.text(id))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::{AppVersion, BuildInfo};

    use super::*;

    struct System;
    impl SystemInfoProvider for System {
        fn system_info(&self) -> SystemInfo {
            SystemInfo {
                os_name: "TestOS".to_owned(),
                architecture: "arch".to_owned(),
                ..SystemInfo::default()
            }
        }
    }

    struct Logs(Option<PathBuf>);
    impl LogLocation for Logs {
        fn log_folder(&self) -> Option<PathBuf> {
            self.0.clone()
        }
    }

    struct Notes;
    impl ReleaseNotesSource for Notes {
        fn release_notes(&self) -> Vec<ReleaseNotes> {
            ["0.1.0", "0.3.0", "0.2.0"]
                .into_iter()
                .map(|version| ReleaseNotes {
                    version: AppVersion::parse(version).unwrap(),
                    markdown: format!("# {version}"),
                })
                .collect()
        }
    }

    struct Catalog;
    impl LicenseCatalog for Catalog {
        fn own_license(&self) -> LicenseText {
            text("own")
        }
        fn components(&self) -> Vec<ThirdPartyComponent> {
            vec![
                component("zeta", "1.0.0"),
                component("Alpha", "2.0.0"),
                component("alpha", "1.0.0"),
            ]
        }
        fn text(&self, id: &str) -> Option<LicenseText> {
            (id != "missing").then(|| text(id))
        }
    }

    fn text(id: &str) -> LicenseText {
        LicenseText {
            id: id.to_owned(),
            title: id.to_uppercase(),
            text: format!("{id} text"),
        }
    }

    fn component(name: &str, version: &str) -> ThirdPartyComponent {
        ThirdPartyComponent {
            name: name.to_owned(),
            version: version.to_owned(),
            license: "MIT".to_owned(),
            homepage: None,
            texts: vec!["MIT".to_owned(), "missing".to_owned(), "NOTICE".to_owned()],
        }
    }

    fn app() -> AppMetadata {
        AppMetadata {
            name: "App".to_owned(),
            version: AppVersion::new(1, 0, 0),
            build: BuildInfo::default(),
            copyright_year: "2026".to_owned(),
            developer: "Dev".to_owned(),
        }
    }

    #[test]
    fn about_info_combines_identity_links_system_and_logs() {
        let links = ProjectLinks::from_github("o/r", None);
        let query = LoadAboutInfo::new(
            app(),
            links.clone(),
            Arc::new(System),
            Arc::new(Logs(Some(std::env::temp_dir()))),
        );
        let info = query.execute();
        assert_eq!(info.log_folder, Some(std::env::temp_dir()));
        assert_eq!(info.app, app());
        assert_eq!(query.app(), &app());
        assert_eq!(query.links(), links);
        assert_eq!(info.links, links);
        assert_eq!(info.system.os_name, "TestOS");
    }

    #[test]
    fn about_info_reports_a_missing_log_folder() {
        let query = LoadAboutInfo::new(
            app(),
            ProjectLinks::default(),
            Arc::new(System),
            Arc::new(Logs(None)),
        );
        assert_eq!(query.execute().log_folder, None);
    }

    #[test]
    fn release_notes_are_newest_first() {
        let notes = LoadReleaseNotes::new(Arc::new(Notes)).execute();
        let versions: Vec<String> = notes.iter().map(|n| n.version.to_string()).collect();
        assert_eq!(versions, ["0.3.0", "0.2.0", "0.1.0"]);
        assert_eq!(notes[0].markdown, "# 0.3.0");
    }

    #[test]
    fn licenses_are_sorted_by_name_then_version() {
        let licenses = LoadLicenses::new(Arc::new(Catalog));
        let overview = licenses.execute();
        assert_eq!(overview.own.id, "own");
        let names: Vec<(&str, &str)> = overview
            .components
            .iter()
            .map(|c| (c.name.as_str(), c.version.as_str()))
            .collect();
        assert_eq!(
            names,
            [("alpha", "1.0.0"), ("Alpha", "2.0.0"), ("zeta", "1.0.0")]
        );
    }

    #[test]
    fn component_texts_skip_missing_ones() {
        let licenses = LoadLicenses::new(Arc::new(Catalog));
        let texts = licenses.texts(&component("a", "1"));
        let ids: Vec<&str> = texts.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["MIT", "NOTICE"]);
    }
}
