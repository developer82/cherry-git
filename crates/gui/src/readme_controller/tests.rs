//! Tests for the Readme controller.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cherry_git_application::{
    FindReadme, LoadReadme, OpenLink, RepositoryFileError, RepositoryFiles, UrlOpenError, UrlOpener,
};
use cherry_git_domain::RecentRepositories;
use slint::{ComponentHandle, Model};

use super::*;
use crate::bindings::{active_view_from_slint, apply_active_view};
use crate::presenters::fixtures::fixture_snapshot;
use crate::repository_controller::tests::{FakePicker, controller, immediate_spawner};
use crate::ui::{ReadmeBlockKind as SlintBlockKind, ReadmeBridge, ReadmeLoad as SlintLoad};
use crate::ui::{ToastData, WorkspaceKind as SlintWorkspaceKind};

/// Files by name; names are found ignoring case, like on macOS.
#[derive(Default)]
struct Files {
    files: Mutex<BTreeMap<String, String>>,
    fail_reads: Mutex<bool>,
}

impl Files {
    fn set(&self, name: &str, text: &str) {
        self.files
            .lock()
            .unwrap()
            .insert(name.to_owned(), text.to_owned());
    }

    fn clear(&self) {
        self.files.lock().unwrap().clear();
    }
}

impl RepositoryFiles for Files {
    fn read_text(&self, _: &Path, relative: &str) -> Result<Option<String>, RepositoryFileError> {
        if *self.fail_reads.lock().unwrap() {
            return Err(RepositoryFileError::Io {
                path: relative.to_owned(),
                source: std::io::Error::other("denied"),
            });
        }
        Ok(self.files.lock().unwrap().get(relative).cloned())
    }

    fn write_text(&self, _: &Path, _: &str, _: &str) -> Result<(), RepositoryFileError> {
        Ok(())
    }

    fn read_bytes(&self, _: &Path, _: &str) -> Result<Option<Vec<u8>>, RepositoryFileError> {
        Ok(None)
    }

    fn write_bytes(&self, _: &Path, _: &str, _: &[u8]) -> Result<(), RepositoryFileError> {
        Ok(())
    }

    fn find_root_file(
        &self,
        _: &Path,
        names: &[&str],
    ) -> Result<Option<String>, RepositoryFileError> {
        Ok(self
            .files
            .lock()
            .unwrap()
            .keys()
            .find(|name| names.contains(&name.to_lowercase().as_str()))
            .cloned())
    }

    fn remove(&self, _: &Path, _: &str) -> Result<(), RepositoryFileError> {
        Ok(())
    }
}

/// Records opened links; fails when `fail` is set.
#[derive(Default)]
struct Opener {
    opened: Mutex<Vec<String>>,
    fail: Mutex<bool>,
}

impl UrlOpener for Opener {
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
    files: Arc<Files>,
    opener: Arc<Opener>,
    repository: Rc<RepositoryController>,
    readme: Rc<ReadmeController>,
}

impl Setup {
    fn bridge(&self) -> ReadmeBridge<'_> {
        self.window.global::<ReadmeBridge>()
    }

    fn open(&self) {
        self.repository.open(fixture_snapshot().root);
    }

    fn workspace(&self) -> Vec<(SlintWorkspaceKind, bool)> {
        let items = self.window.get_sidebar().workspace;
        (0..items.row_count())
            .filter_map(|row| items.row_data(row))
            .map(|item| (item.kind, item.selected))
            .collect()
    }

    fn select(&self, view: ActiveView) {
        self.window
            .global::<ChangesBridge>()
            .invoke_view_selected(view);
    }

    fn toasts(&self) -> Vec<ToastData> {
        let toasts = self.window.get_toasts();
        (0..toasts.row_count())
            .filter_map(|row| toasts.row_data(row))
            .collect()
    }

    fn readme_view_exists(&self) -> bool {
        i_slint_backend_testing::ElementHandle::find_by_element_type_name(
            &self.window,
            "ReadmeView",
        )
        .next()
        .is_some()
    }
}

fn setup(readme: Option<(&str, &str)>, enabled: bool) -> Setup {
    i_slint_backend_testing::init_no_event_loop();
    let window = MainWindow::new().unwrap();
    let files = Arc::new(Files::default());
    if let Some((name, text)) = readme {
        files.set(name, text);
    }
    let opener = Arc::new(Opener::default());
    let repository = controller(
        &window,
        Rc::new(FakePicker::default()),
        RecentRepositories::default(),
    );
    let readme = ReadmeController::new(ReadmeParts {
        window: window.as_weak(),
        services: ReadmeServices {
            find: FindReadme::new(Arc::clone(&files) as _),
            load: LoadReadme::new(Arc::clone(&files) as _),
            open_link: OpenLink::new(Arc::clone(&opener) as _),
        },
        worker: Rc::new(RepositoryWorker::inline()),
        spawn: immediate_spawner(),
        repository: Rc::clone(&repository),
        toasts: ToastController::new(&window),
        enabled,
    });
    wire_readme(&window, &readme, &repository);
    // The sidebar's view switching, as `app::wire_changes` does it.
    let weak = window.as_weak();
    let views = Rc::clone(&repository);
    let shown = Rc::clone(&readme);
    window
        .global::<ChangesBridge>()
        .on_view_selected(move |view| {
            let view = active_view_from_slint(view);
            views.set_active_view(view);
            if let Some(window) = weak.upgrade() {
                apply_active_view(&window, view);
            }
            shown.view_shown(view);
        });
    Setup {
        window,
        files,
        opener,
        repository,
        readme,
    }
}

const TEXT: &str =
    "# Orbit\n\nA **fast** API. See [docs](https://example.com/docs).\n\n- one\n\n```\nmake\n```";

#[test]
fn a_readme_offers_the_entry_below_the_dashboard() {
    let setup = setup(Some(("ReadMe.MD", TEXT)), true);
    setup.open();
    assert_eq!(
        setup.workspace(),
        [
            (SlintWorkspaceKind::Dashboard, false),
            (SlintWorkspaceKind::Readme, false),
            (SlintWorkspaceKind::Changes, false),
            (SlintWorkspaceKind::History, true),
        ]
    );
}

#[test]
fn no_readme_offers_no_entry() {
    let setup = setup(None, true);
    setup.open();
    assert!(
        setup
            .workspace()
            .iter()
            .all(|(kind, _)| *kind != SlintWorkspaceKind::Readme)
    );
    assert_eq!(setup.workspace().len(), 3);
}

#[test]
fn the_setting_hides_and_shows_the_entry() {
    let setup = setup(Some(("README.md", TEXT)), false);
    setup.open();
    assert_eq!(setup.workspace().len(), 3);
    setup.readme.set_enabled(true);
    assert_eq!(setup.workspace()[1].0, SlintWorkspaceKind::Readme);
    setup.readme.set_enabled(false);
    assert_eq!(setup.workspace().len(), 3);
}

#[test]
fn showing_the_screen_reads_and_formats_the_readme() {
    let setup = setup(Some(("readme.md", TEXT)), true);
    setup.open();
    assert_eq!(setup.bridge().get_load(), SlintLoad::Idle);
    setup.select(ActiveView::Readme);
    assert_eq!(setup.bridge().get_load(), SlintLoad::Ready);
    assert_eq!(setup.bridge().get_file_name(), "readme.md");
    assert!(!setup.bridge().get_truncated());
    let blocks = setup.bridge().get_blocks();
    let kinds: Vec<_> = (0..blocks.row_count())
        .filter_map(|row| blocks.row_data(row))
        .map(|block| block.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            SlintBlockKind::Heading,
            SlintBlockKind::Paragraph,
            SlintBlockKind::ListItem,
            SlintBlockKind::Code,
        ]
    );
    let heading = blocks.row_data(0).unwrap();
    assert_eq!((heading.level, heading.plain.as_str()), (1, "Orbit"));
    assert_eq!(blocks.row_data(3).unwrap().plain, "make");
    assert_eq!(
        setup.workspace()[1],
        (SlintWorkspaceKind::Readme, true),
        "the entry is selected"
    );
}

#[test]
fn edits_are_read_again_when_the_repository_reloads() {
    let setup = setup(Some(("README.md", "# Old")), true);
    setup.open();
    setup.select(ActiveView::Readme);
    setup.files.set("README.md", "# New");
    setup.open();
    let blocks = setup.bridge().get_blocks();
    assert_eq!(blocks.row_data(0).unwrap().plain, "New");
    assert_eq!(setup.bridge().get_load(), SlintLoad::Ready);
}

#[test]
fn a_removed_readme_leaves_the_screen_for_the_dashboard() {
    let setup = setup(Some(("README.md", TEXT)), true);
    setup.open();
    setup.select(ActiveView::Readme);
    setup.files.clear();
    setup.open();
    assert_eq!(setup.repository.active_view(), WorkspaceKind::Dashboard);
    assert_eq!(
        setup.window.global::<ChangesBridge>().get_active_view(),
        ActiveView::Dashboard
    );
    assert!(
        setup
            .workspace()
            .iter()
            .all(|(kind, _)| *kind != SlintWorkspaceKind::Readme)
    );
}

#[test]
fn turning_the_setting_off_leaves_the_screen_for_the_dashboard() {
    let setup = setup(Some(("README.md", TEXT)), true);
    setup.open();
    setup.select(ActiveView::Readme);
    setup.readme.set_enabled(false);
    assert_eq!(setup.repository.active_view(), WorkspaceKind::Dashboard);
}

#[test]
fn turning_the_setting_off_elsewhere_keeps_the_screen() {
    let setup = setup(Some(("README.md", TEXT)), true);
    setup.open();
    setup.select(ActiveView::Changes);
    setup.readme.set_enabled(false);
    assert_eq!(setup.repository.active_view(), WorkspaceKind::Changes);
}

#[test]
fn read_failures_can_be_retried() {
    let setup = setup(Some(("README.md", TEXT)), true);
    *setup.files.fail_reads.lock().unwrap() = true;
    setup.open();
    setup.select(ActiveView::Readme);
    assert_eq!(setup.bridge().get_load(), SlintLoad::Failed);
    assert_eq!(setup.bridge().get_blocks().row_count(), 0);
    *setup.files.fail_reads.lock().unwrap() = false;
    setup.bridge().invoke_refresh();
    assert_eq!(setup.bridge().get_load(), SlintLoad::Ready);
}

#[test]
fn a_readme_deleted_before_reading_shows_missing() {
    let setup = setup(Some(("README.md", TEXT)), true);
    setup.open();
    setup.select(ActiveView::Readme);
    setup.files.clear();
    setup.bridge().invoke_refresh();
    assert_eq!(setup.bridge().get_load(), SlintLoad::Missing);
}

#[test]
fn web_links_open_in_the_browser_and_others_do_nothing() {
    let setup = setup(Some(("README.md", TEXT)), true);
    setup.open();
    setup
        .bridge()
        .invoke_link_clicked("https://example.com/docs".into());
    setup
        .bridge()
        .invoke_link_clicked("file:///etc/hosts".into());
    assert_eq!(
        *setup.opener.opened.lock().unwrap(),
        ["https://example.com/docs"]
    );
    assert!(setup.toasts().is_empty());
}

#[test]
fn about_dialog_links_open_in_the_browser() {
    let setup = setup(None, true);
    setup
        .window
        .invoke_about_link_clicked("https://github.com/developer82/cherry-git".into());
    setup
        .window
        .invoke_about_link_clicked("http://cherrygit.susita.com".into());
    assert_eq!(
        *setup.opener.opened.lock().unwrap(),
        [
            "https://github.com/developer82/cherry-git",
            "http://cherrygit.susita.com"
        ]
    );
}

#[test]
fn a_browser_that_does_not_start_shows_a_toast() {
    let setup = setup(Some(("README.md", TEXT)), true);
    *setup.opener.fail.lock().unwrap() = true;
    setup
        .bridge()
        .invoke_link_clicked("https://example.com".into());
    let toasts = setup.toasts();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].message, crate::ui::ToastMessage::LinkOpenFailed);
    assert_eq!(toasts[0].arg, "https://example.com");
}

/// Advances Slint's mock clock and runs pending animations.
fn advance(window: &MainWindow, millis: u64) {
    i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(millis));
    slint::platform::update_timers_and_animations();
    window.window().request_redraw();
}

#[test]
fn the_screen_fades_in_and_is_removed_after_fading_out() {
    let setup = setup(Some(("README.md", TEXT)), true);
    setup.window.show().unwrap();
    setup.open();
    assert!(!setup.readme_view_exists());
    setup.select(ActiveView::Readme);
    advance(&setup.window, 80);
    assert!(setup.readme_view_exists(), "shown while fading in");
    advance(&setup.window, 400);
    assert!(setup.readme_view_exists());
    setup.select(ActiveView::History);
    advance(&setup.window, 80);
    assert!(setup.readme_view_exists(), "kept while fading out");
    advance(&setup.window, 400);
    assert!(!setup.readme_view_exists(), "removed once faded out");
}
