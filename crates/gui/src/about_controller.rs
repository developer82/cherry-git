//! The About dialog and its Changelog and Open Source Licenses dialogs:
//! reading the system details, copying the system report, opening the log
//! folder and project links, and listing release notes and licenses.
//!
//! Thread ownership: the [`AboutController`] and its state live on the UI
//! thread. OS queries, the clipboard, starting the browser or file manager,
//! and reading the bundled notes and licenses run on the repository worker;
//! results come back as futures run with the injected local spawner. Update
//! actions are passed on to the [`UpdateController`](crate::update_controller::UpdateController).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use cherry_git_application::{
    AboutInfo, CopySystemReport, LicenseOverview, LoadAboutInfo, LoadLicenses, LoadReleaseNotes,
    LogFolderError, OpenLogFolder, OpenProjectLink,
};
use cherry_git_domain::{Language, LicenseText, ThirdPartyComponent};
use slint::ComponentHandle;

use crate::bindings::{
    LicensesView, apply_about, apply_changelog, apply_license_selection, apply_licenses,
};
use crate::presenters::{
    license_document, license_row, matching_components, present_about, present_changelog,
    report_language,
};
use crate::repository_controller::LocalSpawner;
use crate::repository_worker::RepositoryWorker;
use crate::toast_controller::ToastController;
use crate::ui::{AboutBridge, MainWindow};
use crate::view_models::{ToastIcon, ToastMessage, ToastViewModel};

/// The About use cases. They query the OS or start programs, so they only
/// run on the repository worker.
#[derive(Clone)]
pub struct AboutServices {
    /// The application's identity, links, and the system details.
    pub load_info: LoadAboutInfo,
    /// The bundled release notes.
    pub load_release_notes: LoadReleaseNotes,
    /// The bundled third-party licenses.
    pub load_licenses: LoadLicenses,
    /// Copies the system report to the clipboard.
    pub copy_report: CopySystemReport,
    /// Shows the log folder in the file manager.
    pub open_log_folder: OpenLogFolder,
    /// Opens web and `mailto:` links.
    pub open_link: OpenProjectLink,
}

/// The interface language, read when the system details are shown.
pub(crate) type CurrentLanguage = Rc<dyn Fn() -> Language>;

#[derive(Default)]
struct Licenses {
    overview: Option<LicenseOverview>,
    loading: bool,
    query: String,
    /// Indexes into the overview's components of the listed rows.
    shown: Vec<usize>,
    selected: Option<usize>,
    /// Texts of the selected component.
    text: String,
}

#[derive(Default)]
struct State {
    info: Option<AboutInfo>,
    changelog_loaded: bool,
    changelog_loading: bool,
    licenses: Licenses,
}

/// UI-thread owner of the About dialogs; see the module documentation.
pub(crate) struct AboutController {
    window: slint::Weak<MainWindow>,
    services: AboutServices,
    toasts: Rc<ToastController>,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    language: CurrentLanguage,
    state: RefCell<State>,
    this: Weak<Self>,
}

impl AboutController {
    pub(crate) fn new(
        window: slint::Weak<MainWindow>,
        services: AboutServices,
        toasts: Rc<ToastController>,
        worker: Rc<RepositoryWorker>,
        spawn: LocalSpawner,
        language: CurrentLanguage,
    ) -> Rc<Self> {
        let controller = Rc::new_cyclic(|this| Self {
            window,
            services,
            toasts,
            worker,
            spawn,
            language,
            state: RefCell::default(),
            this: this.clone(),
        });
        controller.show_identity();
        controller
    }

    /// Shows the version, build, and links, known without asking the OS.
    fn show_identity(&self) {
        if let Some(window) = self.window.upgrade() {
            let load = &self.services.load_info;
            let view = present_about(load.app(), &load.links(), None, false);
            apply_about(&window, &view);
        }
    }

    /// The About dialog was presented: reads the system details (again, so
    /// the language shown is the current one).
    pub(crate) fn opened(&self) {
        let load = self.services.load_info.clone();
        let result = self.worker.run(move || load.execute());
        let this = self.this.clone();
        (self.spawn)(Box::pin(async move {
            let (Some(this), Some(info)) = (this.upgrade(), result.await) else {
                return;
            };
            this.show_info(info);
        }));
    }

    fn show_info(&self, mut info: AboutInfo) {
        info.system.language = Some(report_language((self.language)()));
        if let Some(window) = self.window.upgrade() {
            let view = present_about(
                &info.app,
                &info.links,
                Some(&info.system),
                info.log_folder.is_some(),
            );
            apply_about(&window, &view);
        }
        self.state.borrow_mut().info = Some(info);
    }

    /// Copies the system report to the clipboard and confirms it with a
    /// toast. Nothing is sent anywhere.
    pub(crate) fn copy_system_info(&self) {
        let load = self.services.load_info.clone();
        let copy = self.services.copy_report.clone();
        let language = report_language((self.language)());
        let result = self.worker.run(move || {
            let mut info = load.execute();
            info.system.language = Some(language);
            copy.execute(&info.app, &info.system)
        });
        let this = self.this.clone();
        (self.spawn)(Box::pin(async move {
            let Some(this) = this.upgrade() else { return };
            let toast = match result.await {
                Some(Ok(_)) => {
                    ToastViewModel::new(ToastMessage::SystemInfoCopied, "", ToastIcon::Success)
                        .dismissable()
                }
                Some(Err(error)) => {
                    tracing::warn!(%error, "could not copy the system information");
                    ToastViewModel::new(ToastMessage::SystemInfoCopyFailed, "", ToastIcon::Error)
                        .dismissable()
                }
                None => return,
            };
            this.toasts.show(toast, None);
        }));
    }

    /// Shows the log folder in the file manager.
    pub(crate) fn open_log_folder(&self) {
        let open = self.services.open_log_folder.clone();
        let result = self.worker.run(move || open.execute());
        let folder = self
            .state
            .borrow()
            .info
            .as_ref()
            .and_then(|info| info.log_folder.clone())
            .map(|folder| folder.display().to_string())
            .unwrap_or_default();
        let this = self.this.clone();
        (self.spawn)(Box::pin(async move {
            let Some(this) = this.upgrade() else { return };
            match result.await {
                Some(Ok(())) | None => {}
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not open the log folder"
                    );
                    if matches!(error, LogFolderError::Open(_)) {
                        this.toasts.show(
                            ToastViewModel::new(
                                ToastMessage::FolderOpenFailed,
                                folder,
                                ToastIcon::Error,
                            )
                            .dismissable(),
                            None,
                        );
                    }
                }
            }
        }));
    }

    /// Opens a project link (web or `mailto:`); other links are ignored.
    pub(crate) fn link_clicked(&self, link: &str) {
        let open = self.services.open_link.clone();
        let job_link = link.to_owned();
        let result = self.worker.run(move || open.execute(&job_link));
        let link = link.to_owned();
        let this = self.this.clone();
        (self.spawn)(Box::pin(async move {
            let Some(this) = this.upgrade() else { return };
            match result.await {
                Some(Ok(true)) | None => {}
                Some(Ok(false)) => {
                    tracing::warn!("refused to open a link that is not a web or mail address")
                }
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not open a link"
                    );
                    this.toasts.show(
                        ToastViewModel::new(ToastMessage::LinkOpenFailed, link, ToastIcon::Error)
                            .dismissable(),
                        None,
                    );
                }
            }
        }));
    }

    /// Opens the Changelog dialog, reading the notes the first time.
    pub(crate) fn show_changelog(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        window.global::<AboutBridge>().set_changelog_open(true);
        let mut state = self.state.borrow_mut();
        if state.changelog_loaded || state.changelog_loading {
            return;
        }
        state.changelog_loading = true;
        drop(state);
        apply_changelog(&window, None);
        let load = self.services.load_release_notes.clone();
        let result = self.worker.run(move || load.execute());
        let this = self.this.clone();
        (self.spawn)(Box::pin(async move {
            let Some(this) = this.upgrade() else { return };
            let notes = result.await.unwrap_or_default();
            let mut state = this.state.borrow_mut();
            state.changelog_loading = false;
            state.changelog_loaded = true;
            drop(state);
            if let Some(window) = this.window.upgrade() {
                apply_changelog(&window, Some(&present_changelog(&notes)));
            }
        }));
    }

    /// Opens the Open Source Licenses dialog, reading the list the first
    /// time.
    pub(crate) fn show_licenses(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        window.global::<AboutBridge>().set_licenses_open(true);
        let mut state = self.state.borrow_mut();
        if state.licenses.overview.is_some() || state.licenses.loading {
            return;
        }
        state.licenses.loading = true;
        drop(state);
        self.apply_licenses();
        let load = self.services.load_licenses.clone();
        let result = self.worker.run(move || load.execute());
        let this = self.this.clone();
        (self.spawn)(Box::pin(async move {
            let Some(this) = this.upgrade() else { return };
            let Some(overview) = result.await else { return };
            let mut state = this.state.borrow_mut();
            let licenses = &mut state.licenses;
            licenses.loading = false;
            licenses.shown = matching_components(&overview.components, &licenses.query);
            licenses.overview = Some(overview);
            drop(state);
            this.apply_licenses();
        }));
    }

    /// Lists the components matching `query`; clears the selection.
    pub(crate) fn search_licenses(&self, query: &str) {
        let mut state = self.state.borrow_mut();
        let licenses = &mut state.licenses;
        if licenses.query == query {
            return;
        }
        licenses.query = query.to_owned();
        licenses.selected = None;
        licenses.text.clear();
        if let Some(overview) = &licenses.overview {
            licenses.shown = matching_components(&overview.components, query);
        }
        drop(state);
        self.apply_licenses();
    }

    /// Shows the license texts of the listed component at `row`.
    pub(crate) fn select_license(&self, row: usize) {
        let state = self.state.borrow();
        let licenses = &state.licenses;
        let Some(component) = licenses
            .shown
            .get(row)
            .and_then(|&index| licenses.overview.as_ref()?.components.get(index))
            .cloned()
        else {
            return;
        };
        drop(state);
        let load = self.services.load_licenses.clone();
        let result = self.worker.run(move || load.texts(&component));
        let this = self.this.clone();
        (self.spawn)(Box::pin(async move {
            let (Some(this), Some(texts)) = (this.upgrade(), result.await) else {
                return;
            };
            this.show_license_texts(row, &texts);
        }));
    }

    fn show_license_texts(&self, row: usize, texts: &[LicenseText]) {
        let mut state = self.state.borrow_mut();
        // The list changed while the texts were read.
        if row >= state.licenses.shown.len() {
            return;
        }
        state.licenses.selected = Some(row);
        state.licenses.text = license_document(texts);
        let text = state.licenses.text.clone();
        drop(state);
        if let Some(window) = self.window.upgrade() {
            apply_license_selection(&window, Some(row), &text);
        }
    }

    fn apply_licenses(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let state = self.state.borrow();
        let licenses = &state.licenses;
        let components: &[ThirdPartyComponent] = licenses
            .overview
            .as_ref()
            .map_or(&[], |overview| overview.components.as_slice());
        let rows = licenses
            .shown
            .iter()
            .filter_map(|&index| components.get(index))
            .map(license_row)
            .collect();
        apply_licenses(
            &window,
            &LicensesView {
                loaded: licenses.overview.is_some(),
                own: licenses
                    .overview
                    .as_ref()
                    .map_or("", |overview| overview.own.text.as_str()),
                rows,
                total: components.len(),
                selected: licenses.selected,
                text: &licenses.text,
            },
        );
    }
}

/// Connects the About dialogs' callbacks to `about`.
pub(crate) fn wire_about(window: &MainWindow, about: &Rc<AboutController>) {
    let bridge = window.global::<AboutBridge>();
    let controller = Rc::clone(about);
    bridge.on_opened(move || controller.opened());
    let controller = Rc::clone(about);
    bridge.on_copy_system_info(move || controller.copy_system_info());
    let controller = Rc::clone(about);
    bridge.on_open_log_folder(move || controller.open_log_folder());
    let controller = Rc::clone(about);
    bridge.on_link_clicked(move |link| controller.link_clicked(&link));
    let controller = Rc::clone(about);
    bridge.on_changelog_requested(move || controller.show_changelog());
    let controller = Rc::clone(about);
    bridge.on_licenses_requested(move || controller.show_licenses());
    let controller = Rc::clone(about);
    bridge.on_license_search_edited(move |query| controller.search_licenses(&query));
    let controller = Rc::clone(about);
    bridge.on_license_selected(move |row| {
        if let Ok(row) = usize::try_from(row) {
            controller.select_license(row);
        }
    });
}

#[cfg(test)]
mod tests;
