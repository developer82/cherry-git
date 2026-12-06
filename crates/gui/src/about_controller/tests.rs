//! Tests for the About controller and its dialogs.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cherry_git_application::{
    Clipboard, ClipboardError, FolderOpenError, FolderOpener, LicenseCatalog, LogLocation,
    ReleaseNotesSource, SystemInfoProvider, UrlOpenError, UrlOpener,
};
use cherry_git_domain::{
    AppMetadata, AppVersion, BuildInfo, LicenseText, ProjectLinks, ReleaseNotes, SystemInfo,
    ThirdPartyComponent,
};
use slint::{ComponentHandle, Model};

use super::*;
use crate::repository_controller::tests::immediate_spawner;
use crate::ui::{
    AboutLinkKind as SlintLinkKind, AboutStatus as SlintStatus,
    AboutUpdateState as SlintUpdateState, ReadmeBlockKind,
};

struct System;
impl SystemInfoProvider for System {
    fn system_info(&self) -> SystemInfo {
        SystemInfo {
            os_name: "macOS".to_owned(),
            os_version: Some("15.1".to_owned()),
            architecture: "aarch64".to_owned(),
            runtime: Some("rustc 1.95.0".to_owned()),
            framework: Some("Slint 1.19.0".to_owned()),
            build_profile: Some("release".to_owned()),
            language: None,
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
        vec![
            ReleaseNotes {
                version: AppVersion::new(0, 1, 0),
                markdown: "# 0.1.0\n\n- First".to_owned(),
            },
            ReleaseNotes {
                version: AppVersion::new(0, 2, 0),
                markdown: "# 0.2.0\n\n- Second".to_owned(),
            },
        ]
    }
}

struct Catalog;
impl LicenseCatalog for Catalog {
    fn own_license(&self) -> LicenseText {
        LicenseText {
            id: "own".to_owned(),
            title: "MIT License".to_owned(),
            text: "MIT License\n\nCopyright (c) 2026 Someone".to_owned(),
        }
    }
    fn components(&self) -> Vec<ThirdPartyComponent> {
        let component = |name: &str, license: &str, homepage: Option<&str>| ThirdPartyComponent {
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
            license: license.to_owned(),
            homepage: homepage.map(str::to_owned),
            texts: vec![format!("spdx:{license}")],
        };
        vec![
            component("zeta", "MIT", None),
            component("alpha", "Apache-2.0", Some("https://alpha.example")),
            component("beta", "MIT", None),
        ]
    }
    fn text(&self, id: &str) -> Option<LicenseText> {
        Some(LicenseText {
            id: id.to_owned(),
            title: id.trim_start_matches("spdx:").to_owned(),
            text: format!("The {id} text"),
        })
    }
}

#[derive(Default)]
struct FakeClipboard {
    text: Mutex<Option<String>>,
    fail: Mutex<bool>,
}
impl Clipboard for FakeClipboard {
    fn read_text(&self) -> Result<Option<String>, ClipboardError> {
        Ok(self.text.lock().unwrap().clone())
    }
    fn write_text(&self, text: &str) -> Result<(), ClipboardError> {
        if *self.fail.lock().unwrap() {
            return Err(ClipboardError("busy".to_owned()));
        }
        *self.text.lock().unwrap() = Some(text.to_owned());
        Ok(())
    }
}

#[derive(Default)]
struct Folders {
    opened: Mutex<Vec<PathBuf>>,
    fail: Mutex<bool>,
}
impl FolderOpener for Folders {
    fn open(&self, folder: &Path) -> Result<(), FolderOpenError> {
        if *self.fail.lock().unwrap() {
            return Err(FolderOpenError(std::io::Error::other("no file manager")));
        }
        self.opened.lock().unwrap().push(folder.to_owned());
        Ok(())
    }
}

#[derive(Default)]
struct Urls {
    opened: Mutex<Vec<String>>,
    fail: Mutex<bool>,
}
impl UrlOpener for Urls {
    fn open(&self, url: &str) -> Result<(), UrlOpenError> {
        if *self.fail.lock().unwrap() {
            return Err(UrlOpenError(std::io::Error::other("no browser")));
        }
        self.opened.lock().unwrap().push(url.to_owned());
        Ok(())
    }
}

struct Setup {
    window: MainWindow,
    about: Rc<AboutController>,
    clipboard: Arc<FakeClipboard>,
    folders: Arc<Folders>,
    urls: Arc<Urls>,
    log_folder: PathBuf,
}

impl Setup {
    fn bridge(&self) -> AboutBridge<'_> {
        self.window.global::<AboutBridge>()
    }

    fn status(&self) -> SlintStatus {
        self.bridge().get_status()
    }

    fn license_names(&self) -> Vec<String> {
        let rows = self.bridge().get_licenses();
        (0..rows.row_count())
            .filter_map(|row| rows.row_data(row))
            .map(|row| row.name.to_string())
            .collect()
    }
}

fn app(build: BuildInfo) -> AppMetadata {
    AppMetadata {
        name: "Cherry Git".to_owned(),
        version: AppVersion::new(0, 1, 0),
        build,
        copyright_year: "2026".to_owned(),
        developer: "Someone".to_owned(),
    }
}

fn setup_with(build: BuildInfo, links: ProjectLinks, logs: bool) -> Setup {
    i_slint_backend_testing::init_no_event_loop();
    let window = MainWindow::new().unwrap();
    let clipboard = Arc::new(FakeClipboard::default());
    let folders = Arc::new(Folders::default());
    let urls = Arc::new(Urls::default());
    let log_folder = std::env::temp_dir().join("cherry-git-test-logs");
    let logs: Arc<dyn LogLocation> = Arc::new(Logs(logs.then(|| log_folder.clone())));
    let services = AboutServices {
        load_info: LoadAboutInfo::new(app(build), links, Arc::new(System), Arc::clone(&logs)),
        load_release_notes: LoadReleaseNotes::new(Arc::new(Notes)),
        load_licenses: LoadLicenses::new(Arc::new(Catalog)),
        copy_report: CopySystemReport::new(Arc::clone(&clipboard) as _),
        open_log_folder: OpenLogFolder::new(logs, Arc::clone(&folders) as _),
        open_link: OpenProjectLink::new(Arc::clone(&urls) as _),
    };
    let about = AboutController::new(
        window.as_weak(),
        services,
        Rc::new(RepositoryWorker::inline()),
        immediate_spawner(),
        Rc::new(|| Language::Hebrew),
    );
    wire_about(&window, &about);
    Setup {
        window,
        about,
        clipboard,
        folders,
        urls,
        log_folder,
    }
}

fn setup() -> Setup {
    setup_with(
        BuildInfo::new(Some("abc1234"), Some("2026-12-05")),
        ProjectLinks::from_github("owner/repo", Some("https://example.com")),
        true,
    )
}

#[test]
fn identity_and_links_show_before_the_dialog_opens() {
    let setup = setup();
    let bridge = setup.bridge();
    assert_eq!(bridge.get_version(), "0.1.0");
    assert_eq!(bridge.get_build_number(), "abc1234");
    assert_eq!(bridge.get_build_date(), "2026-12-05");
    assert_eq!(bridge.get_copyright_year(), "2026");
    assert_eq!(bridge.get_developer(), "Someone");
    assert!(!bridge.get_system_loaded());
    let links = bridge.get_links();
    let kinds: Vec<SlintLinkKind> = (0..links.row_count())
        .filter_map(|row| links.row_data(row))
        .map(|link| link.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            SlintLinkKind::Website,
            SlintLinkKind::Repository,
            SlintLinkKind::FeatureRequest
        ]
    );
    assert_eq!(
        bridge.get_bug_report_url(),
        "https://github.com/owner/repo/issues/new?labels=bug"
    );
    assert_eq!(bridge.get_privacy_url(), "");
    assert_eq!(bridge.get_terms_url(), "");
}

#[test]
fn opening_reads_the_system_details_and_the_current_language() {
    let setup = setup();
    setup.bridge().invoke_opened();
    let bridge = setup.bridge();
    assert!(bridge.get_system_loaded());
    assert_eq!(bridge.get_os_name(), "macOS");
    assert_eq!(bridge.get_os_version(), "15.1");
    assert_eq!(bridge.get_architecture(), "aarch64");
    assert_eq!(bridge.get_runtime(), "rustc 1.95.0");
    assert_eq!(bridge.get_framework(), "Slint 1.19.0");
    assert_eq!(bridge.get_build_profile(), "release");
    assert_eq!(bridge.get_language(), "Hebrew (he)");
    assert!(bridge.get_has_log_folder());
}

#[test]
fn missing_optional_details_are_left_empty() {
    let setup = setup_with(BuildInfo::default(), ProjectLinks::default(), false);
    setup.bridge().invoke_opened();
    let bridge = setup.bridge();
    assert_eq!(bridge.get_build_number(), "");
    assert_eq!(bridge.get_build_date(), "");
    assert_eq!(bridge.get_links().row_count(), 0);
    assert_eq!(bridge.get_bug_report_url(), "");
    assert!(!bridge.get_has_log_folder());
}

#[test]
fn copying_puts_the_report_on_the_clipboard_and_confirms() {
    let setup = setup();
    setup.bridge().invoke_copy_system_info();
    let copied = setup.clipboard.text.lock().unwrap().clone().unwrap();
    assert!(copied.starts_with("Application: Cherry Git\nVersion: 0.1.0\nBuild: abc1234\n"));
    assert!(copied.contains("Platform: macOS\n"));
    assert!(copied.contains("Language: Hebrew (he)\n"));
    assert_eq!(setup.status(), SlintStatus::Copied);
    // The status clears after a few seconds.
    i_slint_backend_testing::mock_elapsed_time(STATUS_DURATION - Duration::from_millis(100));
    slint::platform::update_timers_and_animations();
    assert_eq!(setup.status(), SlintStatus::Copied);
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(200));
    slint::platform::update_timers_and_animations();
    assert_eq!(setup.status(), SlintStatus::None);
}

#[test]
fn a_clipboard_failure_shows_an_error() {
    let setup = setup();
    *setup.clipboard.fail.lock().unwrap() = true;
    setup.bridge().invoke_copy_system_info();
    assert_eq!(setup.status(), SlintStatus::CopyFailed);
}

#[test]
fn the_log_folder_opens_in_the_file_manager() {
    let setup = setup();
    setup.bridge().invoke_opened();
    setup.bridge().invoke_open_log_folder();
    assert_eq!(
        *setup.folders.opened.lock().unwrap(),
        std::slice::from_ref(&setup.log_folder)
    );
    assert_eq!(setup.status(), SlintStatus::None);
}

#[test]
fn a_file_manager_failure_is_reported() {
    let setup = setup();
    setup.bridge().invoke_opened();
    *setup.folders.fail.lock().unwrap() = true;
    setup.bridge().invoke_open_log_folder();
    assert_eq!(setup.status(), SlintStatus::LogsFailed);
}

#[test]
fn without_a_log_folder_nothing_opens_and_no_error_shows() {
    let setup = setup_with(BuildInfo::default(), ProjectLinks::default(), false);
    setup.bridge().invoke_open_log_folder();
    assert!(setup.folders.opened.lock().unwrap().is_empty());
    assert_eq!(setup.status(), SlintStatus::None);
}

#[test]
fn web_and_mail_links_open_and_others_are_refused() {
    let setup = setup();
    setup
        .bridge()
        .invoke_link_clicked("https://github.com/owner/repo".into());
    setup
        .bridge()
        .invoke_link_clicked("mailto:help@example.com".into());
    setup
        .bridge()
        .invoke_link_clicked("file:///etc/hosts".into());
    assert_eq!(
        *setup.urls.opened.lock().unwrap(),
        ["https://github.com/owner/repo", "mailto:help@example.com"]
    );
    assert_eq!(setup.status(), SlintStatus::None);
}

#[test]
fn a_browser_failure_is_reported() {
    let setup = setup();
    *setup.urls.fail.lock().unwrap() = true;
    setup
        .bridge()
        .invoke_link_clicked("https://example.com".into());
    assert_eq!(setup.status(), SlintStatus::LinkFailed);
}

#[test]
fn the_changelog_opens_with_the_newest_release_first() {
    let setup = setup();
    assert!(!setup.bridge().get_changelog_open());
    setup.bridge().invoke_changelog_requested();
    let bridge = setup.bridge();
    assert!(bridge.get_changelog_open());
    assert!(bridge.get_changelog_loaded());
    let blocks = bridge.get_changelog_blocks();
    let headings: Vec<String> = (0..blocks.row_count())
        .filter_map(|row| blocks.row_data(row))
        .filter(|block| block.kind == ReadmeBlockKind::Heading)
        .map(|block| block.plain.to_string())
        .collect();
    assert_eq!(headings, ["0.2.0", "0.1.0"]);
    // Opening again keeps the notes read the first time.
    bridge.set_changelog_open(false);
    setup.about.show_changelog();
    assert!(setup.bridge().get_changelog_open());
    assert_eq!(
        setup.bridge().get_changelog_blocks().row_count(),
        blocks.row_count()
    );
}

#[test]
fn licenses_list_every_component_sorted_with_the_own_license() {
    let setup = setup();
    setup.bridge().invoke_licenses_requested();
    let bridge = setup.bridge();
    assert!(bridge.get_licenses_open());
    assert!(bridge.get_licenses_loaded());
    assert!(bridge.get_own_license().starts_with("MIT License"));
    assert_eq!(setup.license_names(), ["alpha", "beta", "zeta"]);
    assert_eq!(bridge.get_license_total(), 3);
    assert_eq!(bridge.get_selected_license(), -1);
    let first = bridge.get_licenses().row_data(0).unwrap();
    assert_eq!(first.homepage, "https://alpha.example");
    assert_eq!(first.license, "Apache-2.0");
    let second = bridge.get_licenses().row_data(1).unwrap();
    assert_eq!(second.homepage, "");
}

#[test]
fn selecting_a_component_shows_its_license_texts() {
    let setup = setup();
    setup.bridge().invoke_licenses_requested();
    setup.bridge().invoke_license_selected(1);
    let bridge = setup.bridge();
    assert_eq!(bridge.get_selected_license(), 1);
    assert_eq!(bridge.get_license_text(), "── MIT ──\n\nThe spdx:MIT text");
    // Out of range: nothing changes.
    bridge.invoke_license_selected(7);
    bridge.invoke_license_selected(-1);
    assert_eq!(setup.bridge().get_selected_license(), 1);
}

#[test]
fn searching_filters_the_list_and_clears_the_selection() {
    let setup = setup();
    setup.bridge().invoke_licenses_requested();
    setup.bridge().invoke_license_selected(0);
    setup.bridge().invoke_license_search_edited("mit".into());
    let bridge = setup.bridge();
    assert_eq!(setup.license_names(), ["beta", "zeta"]);
    assert_eq!(bridge.get_selected_license(), -1);
    assert_eq!(bridge.get_license_text(), "");
    assert_eq!(bridge.get_license_total(), 3, "the total stays");
    // Selection indexes the filtered list.
    bridge.invoke_license_selected(1);
    assert_eq!(setup.bridge().get_selected_license(), 1);
    setup
        .bridge()
        .invoke_license_search_edited("nothing".into());
    assert!(setup.license_names().is_empty());
    setup
        .bridge()
        .invoke_license_search_edited(String::new().into());
    assert_eq!(setup.license_names().len(), 3);
}

#[test]
fn a_search_before_the_list_is_read_applies_once_it_is() {
    let setup = setup();
    setup.about.search_licenses("zeta");
    setup.about.show_licenses();
    assert_eq!(setup.license_names(), ["zeta"]);
}

// ── Rendered dialog ─────────────────────────────────────────────────────

fn advance(window: &MainWindow, ms: u64) {
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(ms));
    window.window().request_redraw();
}

fn shown(setup: &Setup) {
    setup.window.show().unwrap();
    setup
        .window
        .window()
        .set_size(slint::LogicalSize::new(1240.0, 900.0));
    setup.window.set_about_open(true);
    advance(&setup.window, 1000);
}

fn find(window: &MainWindow, label: &str) -> Option<i_slint_backend_testing::ElementHandle> {
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label).next()
}

/// Scrolls the About body by `delta` (negative: down), as the mouse wheel
/// over the dialog would. Rows scrolled out of view are not found.
fn scroll_about(window: &MainWindow, delta: f32) {
    let card = find(window, "About Cherry Git").unwrap();
    let (position, size) = (card.absolute_position(), card.size());
    window
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new(
                position.x + size.width / 2.0,
                position.y + size.height / 2.0,
            ),
            delta_x: 0.0,
            delta_y: delta,
        });
    advance(window, 1000);
}

fn height_of(window: &MainWindow, label: &str) -> f32 {
    find(window, label)
        .unwrap_or_else(|| panic!("no element labelled {label:?}"))
        .size()
        .height
}

#[test]
fn the_dialog_shows_version_build_actions_and_hides_missing_ones() {
    let setup = setup();
    shown(&setup);
    let window = &setup.window;
    assert!(find(window, "Version 0.1.0").is_some());
    assert!(find(window, "Built 2026-12-05 · commit abc1234").is_some());
    // Each link row names the address it opens, without the scheme.
    let website = find(window, "Website").unwrap();
    assert_eq!(
        website.accessible_description().as_deref(),
        Some("example.com")
    );
    for label in [
        "Website",
        "Source code on GitHub",
        "Request a feature",
        "Check for Updates",
        "System Information",
    ] {
        assert!(find(window, label).is_some(), "{label} shown");
    }
    // The body scrolls; the rest shows at the bottom.
    scroll_about(window, -2000.0);
    for label in [
        "Report a Bug",
        "Open Logs Folder",
        "Copy System Information",
        "Made with Slint.",
        "Developed by Someone",
        "© 2026 Someone",
        "Released under the MIT License.",
        "What's New",
        "Open Source Licenses",
    ] {
        assert!(find(window, label).is_some(), "{label} shown");
    }
    assert_eq!(
        find(window, "Report a Bug")
            .unwrap()
            .accessible_description()
            .as_deref(),
        Some("Open the issue tracker in your browser")
    );
    for label in [
        "Issue tracker",
        "Documentation",
        "Contact support",
        "Privacy Policy",
        "Terms of Use",
    ] {
        assert!(find(window, label).is_none(), "{label} hidden");
    }
}

#[test]
fn the_dialog_without_build_details_shows_only_the_version() {
    let setup = setup_with(BuildInfo::default(), ProjectLinks::default(), false);
    shown(&setup);
    assert!(find(&setup.window, "Version 0.1.0").is_some());
    assert!(
        i_slint_backend_testing::ElementHandle::find_by_element_type_name(&setup.window, "Text")
            .filter_map(|text| text.accessible_label())
            .all(|label| !label.starts_with("Built ") && !label.starts_with("Commit ")),
        "no build line"
    );
    assert!(find(&setup.window, "Website").is_none());
    assert!(find(&setup.window, "Links").is_none(), "no links section");
    assert!(find(&setup.window, "System Information").is_some());
    scroll_about(&setup.window, -2000.0);
    assert!(find(&setup.window, "Report a Bug").is_none());
    assert!(find(&setup.window, "Open Logs Folder").is_none());
}

#[test]
fn system_information_expands_and_collapses_with_animation() {
    let setup = setup();
    shown(&setup);
    let window = &setup.window;
    assert!(find(window, "Operating system: macOS").is_none(), "closed");
    scroll_about(window, -2000.0);
    // Before the details are read, it says they are being collected.
    setup.bridge().set_system_loaded(false);
    find(window, "System Information")
        .unwrap()
        .invoke_accessible_default_action();
    advance(window, 1000);
    assert!(find(window, "Collecting system information…").is_some());
    setup.bridge().invoke_opened();
    advance(window, 100);
    assert!(find(window, "Collecting system information…").is_none());
    assert!(find(window, "Application: Cherry Git").is_some());
    find(window, "System Information")
        .unwrap()
        .invoke_accessible_default_action();
    advance(window, 1000);

    let header = find(window, "System Information").unwrap();
    header.invoke_accessible_default_action();
    advance(window, 100);
    // Partly open: the first rows show, the last is still clipped away.
    assert!(
        height_of(window, "Application: Cherry Git") > 0.0,
        "opening"
    );
    assert!(
        find(window, "Build profile: release").is_none(),
        "not fully open yet"
    );
    advance(window, 1000);
    assert!(find(window, "Build profile: release").is_some());
    assert!(find(window, "Language: Hebrew (he)").is_some());
    assert!(find(window, "Architecture: aarch64").is_some());

    // Closing keeps the details until the animation ends, then removes them.
    find(window, "System Information")
        .unwrap()
        .invoke_accessible_default_action();
    advance(window, 100);
    assert!(
        find(window, "Application: Cherry Git").is_some(),
        "still closing"
    );
    advance(window, 1000);
    assert!(find(window, "Version: 0.1.0").is_none(), "removed");
    assert_eq!(
        i_slint_backend_testing::ElementHandle::find_by_element_type_name(window, "SystemInfoRow")
            .filter(|row| row.size().height > 0.0)
            .count(),
        0,
        "nothing left to read once closed"
    );
}

#[test]
fn the_update_row_follows_the_update_state() {
    let setup = setup();
    shown(&setup);
    let window = &setup.window;
    let checks = Rc::new(std::cell::Cell::new(0));
    let counted = Rc::clone(&checks);
    setup
        .bridge()
        .on_check_for_updates(move || counted.set(counted.get() + 1));
    find(window, "Check for Updates")
        .unwrap()
        .invoke_accessible_default_action();
    assert_eq!(checks.get(), 1);

    let bridge = setup.bridge();
    bridge.set_update_state(SlintUpdateState::Checking);
    advance(window, 100);
    assert!(find(window, "Checking for updates…").is_some());
    bridge.set_update_state(SlintUpdateState::UpToDate);
    advance(window, 100);
    assert!(find(window, "You're up to date").is_some());
    assert!(find(window, "Check Again").is_some());
    bridge.set_update_state(SlintUpdateState::Failed);
    advance(window, 100);
    assert!(find(window, "Couldn't check for updates").is_some());
    assert!(find(window, "Try Again").is_some());
    bridge.set_update_version("0.2.0".into());
    bridge.set_update_state(SlintUpdateState::Available);
    advance(window, 100);
    assert!(find(window, "Version 0.2.0 is available (you have 0.1.0)").is_some());
    assert!(find(window, "Download").is_some());
    bridge.set_update_percent(42);
    bridge.set_update_state(SlintUpdateState::Downloading);
    advance(window, 100);
    assert!(find(window, "Downloading update… 42%").is_some());
    bridge.set_update_state(SlintUpdateState::Ready);
    advance(window, 100);
    assert!(find(window, "Update Now").is_some());
    bridge.set_update_state(SlintUpdateState::Unsupported);
    advance(window, 100);
    assert!(find(window, "This copy can't update itself").is_some());
    assert!(find(window, "Check for Updates").is_none());
}

#[test]
fn the_licenses_dialog_lists_components_and_closes_with_escape() {
    use slint::platform::{Key, WindowEvent};
    let setup = setup();
    shown(&setup);
    let window = &setup.window;
    scroll_about(window, -2000.0);
    find(window, "Open Source Licenses")
        .unwrap()
        .invoke_accessible_default_action();
    advance(window, 1000);
    assert!(setup.bridge().get_licenses_open());
    assert!(find(window, "alpha 1.0.0").is_some());
    assert!(find(window, "3 components").is_some());
    let text: slint::SharedString = Key::Escape.into();
    window
        .window()
        .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    window
        .window()
        .dispatch_event(WindowEvent::KeyReleased { text });
    assert!(!setup.bridge().get_licenses_open());
    assert!(window.get_about_open(), "the About dialog stays open");
}

#[test]
fn closing_the_changelog_returns_keyboard_focus_to_the_about_dialog() {
    use slint::platform::{Key, WindowEvent};
    let setup = setup();
    shown(&setup);
    let window = &setup.window;
    setup.bridge().invoke_changelog_requested();
    advance(window, 1000);
    let escape = || {
        let text: slint::SharedString = Key::Escape.into();
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    };
    escape();
    assert!(!setup.bridge().get_changelog_open());
    assert!(window.get_about_open());
    advance(window, 1000);
    escape();
    assert!(!window.get_about_open());
}
