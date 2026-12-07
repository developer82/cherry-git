//! The Readme screen: finding the open repository's README (which offers
//! the sidebar entry), reading and showing it, and opening its links.
//!
//! Thread ownership: the [`ReadmeController`] lives on the UI thread and
//! is only used from Slint callbacks and futures run with the injected
//! local spawner. Listing the working tree, reading the file, and starting
//! the browser run on the repository worker thread; results come back as
//! futures, so no lock is held across work or UI updates. Every lookup and
//! read carries a generation number; a late result for an older one is
//! ignored.
//!
//! The README is looked for every time the repository (re)loads, and read
//! every time the screen is shown and on each reload while it is shown,
//! so edits, a new README, or a deleted one show up. When the entry goes
//! away (no README any more, or the user's setting hides it) while the
//! screen is shown, the Dashboard is shown instead.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use cherry_git_application::{FindReadme, LoadReadme, OpenLink};
use slint::ComponentHandle;

use crate::bindings::apply_readme;
use crate::presenters::present_readme;
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::toast_controller::ToastController;
use crate::ui::{ActiveView, ChangesBridge, MainWindow};
use crate::view_models::{
    ReadmeLoad, ReadmeViewModel, ToastIcon, ToastMessage, ToastViewModel, WorkspaceKind,
};

/// Application use cases behind the Readme screen. They block on the file
/// system or start a process, so they only run on the worker thread.
#[derive(Clone)]
pub struct ReadmeServices {
    /// Finds the README of a working tree.
    pub find: FindReadme,
    /// Reads and parses it.
    pub load: LoadReadme,
    /// Opens a web link in the browser.
    pub open_link: OpenLink,
}

/// What is shown. UI thread only.
#[derive(Default)]
struct State {
    /// The open repository.
    root: Option<PathBuf>,
    /// The README's file name, when the repository has one.
    file_name: Option<String>,
    /// Whether the README is being looked for.
    searching: bool,
    /// The user's setting: whether the entry is offered at all.
    enabled: bool,
    /// Whether the Readme screen is shown.
    shown: bool,
    view: ReadmeViewModel,
    find_generation: u64,
    load_generation: u64,
}

impl State {
    fn offered(&self) -> bool {
        self.enabled && self.root.is_some() && self.file_name.is_some()
    }
}

/// Construction parameters for [`ReadmeController`].
pub(crate) struct ReadmeParts {
    pub window: slint::Weak<MainWindow>,
    pub services: ReadmeServices,
    pub worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
    pub repository: Rc<RepositoryController>,
    pub toasts: Rc<ToastController>,
    /// The user's setting at startup.
    pub enabled: bool,
}

/// UI-thread handle of the Readme screen; see the module documentation.
pub(crate) struct ReadmeController {
    window: slint::Weak<MainWindow>,
    services: ReadmeServices,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    repository: Rc<RepositoryController>,
    toasts: Rc<ToastController>,
    state: RefCell<State>,
}

impl ReadmeController {
    pub(crate) fn new(parts: ReadmeParts) -> Rc<Self> {
        Rc::new(Self {
            window: parts.window,
            services: parts.services,
            worker: parts.worker,
            spawn: parts.spawn,
            repository: parts.repository,
            toasts: parts.toasts,
            state: RefCell::new(State {
                enabled: parts.enabled,
                ..State::default()
            }),
        })
    }

    /// The open repository was (re)loaded: looks for its README.
    pub(crate) fn repository_opened(self: &Rc<Self>) {
        let root = self.repository.repository_root();
        let generation = {
            let mut state = self.state.borrow_mut();
            if state.root != root {
                state.root.clone_from(&root);
                state.file_name = None;
                state.view = ReadmeViewModel::default();
                state.load_generation += 1;
            }
            state.find_generation += 1;
            state.searching = root.is_some();
            state.find_generation
        };
        self.offer();
        self.render();
        let Some(root) = root else {
            return;
        };
        let find = self.services.find.clone();
        let job_root = root.clone();
        let result = self.worker.run(move || find.execute(&job_root));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else {
                return;
            };
            {
                let mut state = this.state.borrow_mut();
                if state.find_generation != generation || state.root.as_ref() != Some(&root) {
                    return;
                }
                state.searching = false;
                state.file_name = match result {
                    Ok(name) => name,
                    Err(error) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "could not look for the README"
                        );
                        None
                    }
                };
            }
            this.offer();
            if this.state.borrow().shown {
                this.load();
            }
        }));
    }

    /// The user's setting changed: offers or withdraws the entry.
    pub(crate) fn set_enabled(self: &Rc<Self>, enabled: bool) {
        self.state.borrow_mut().enabled = enabled;
        self.offer();
    }

    /// The workspace screen changed to `view`.
    pub(crate) fn view_shown(self: &Rc<Self>, view: WorkspaceKind) {
        let shown = view == WorkspaceKind::Readme;
        self.state.borrow_mut().shown = shown;
        if shown {
            self.load();
        }
    }

    /// Reads the README again (the "Try again" button).
    pub(crate) fn refresh(self: &Rc<Self>) {
        self.load();
    }

    /// Opens `link` (a link in the README, the About dialog, or a commit
    /// message's description links) in the
    /// browser; links other than web addresses do nothing.
    pub(crate) fn link_clicked(self: &Rc<Self>, link: &str) {
        let open = self.services.open_link.clone();
        let job_link = link.to_owned();
        let result = self.worker.run(move || open.execute(&job_link));
        let this = Rc::clone(self);
        let link = link.to_owned();
        (self.spawn)(Box::pin(async move {
            match result.await {
                Some(Ok(_)) | None => {}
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

    /// Shows or hides the sidebar entry; leaves the screen when the entry
    /// goes away while it is shown.
    fn offer(&self) {
        let (offered, shown, searching) = {
            let state = self.state.borrow();
            (state.offered(), state.shown, state.searching)
        };
        self.repository.set_readme_offered(offered);
        // While the README is looked for, the screen stays; a known absence
        // or the setting leaves it.
        if shown && !offered && !(searching && self.state.borrow().enabled) {
            self.leave();
        }
    }

    /// Shows the Dashboard (or History, when the Dashboard is hidden)
    /// instead of the Readme screen (through the same path as a click in
    /// the sidebar, so every screen follows).
    fn leave(&self) {
        let view = if self.repository.dashboard_offered() {
            ActiveView::Dashboard
        } else {
            ActiveView::History
        };
        if let Some(window) = self.window.upgrade() {
            window.global::<ChangesBridge>().invoke_view_selected(view);
        }
    }

    /// Reads the README of the open repository.
    fn load(self: &Rc<Self>) {
        let (root, generation) = {
            let mut state = self.state.borrow_mut();
            let Some(root) = state.root.clone() else {
                return;
            };
            state.load_generation += 1;
            // Shown text stays while it is read again.
            if state.view.load != ReadmeLoad::Ready {
                state.view.load = ReadmeLoad::Loading;
            }
            (root, state.load_generation)
        };
        self.render();
        let load = self.services.load.clone();
        let job_root = root.clone();
        let result = self.worker.run(move || load.execute(&job_root));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else {
                return;
            };
            {
                let mut state = this.state.borrow_mut();
                if state.load_generation != generation || state.root.as_ref() != Some(&root) {
                    return;
                }
                state.view = match result {
                    Ok(Some(document)) => ReadmeViewModel {
                        load: ReadmeLoad::Ready,
                        file_name: state.file_name.clone().unwrap_or_default(),
                        truncated: document.truncated,
                        blocks: present_readme(&document),
                    },
                    Ok(None) => ReadmeViewModel {
                        load: ReadmeLoad::Missing,
                        ..ReadmeViewModel::default()
                    },
                    Err(error) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "could not read the README"
                        );
                        ReadmeViewModel {
                            load: ReadmeLoad::Failed,
                            ..ReadmeViewModel::default()
                        }
                    }
                };
            }
            this.render();
        }));
    }

    fn render(&self) {
        if let Some(window) = self.window.upgrade() {
            apply_readme(&window, &self.state.borrow().view);
        }
    }
}

/// Connects the Readme screen's intents (and the About dialog's links) to
/// `readme`, and keeps it following the repository `repository` opens.
pub(crate) fn wire_readme(
    window: &MainWindow,
    readme: &Rc<ReadmeController>,
    repository: &Rc<RepositoryController>,
) {
    use crate::ui::ReadmeBridge;
    let opened = Rc::downgrade(readme);
    repository.add_opened_listener(Box::new(move || {
        if let Some(readme) = opened.upgrade() {
            readme.repository_opened();
        }
    }));
    let bridge = window.global::<ReadmeBridge>();
    let controller = Rc::clone(readme);
    bridge.on_link_clicked(move |link| controller.link_clicked(&link));
    // Description links in the commit details open the same way.
    let controller = Rc::clone(readme);
    window
        .global::<crate::ui::HistoryBridge>()
        .on_description_link_clicked(move |link| controller.link_clicked(&link));
    let controller = Rc::clone(readme);
    bridge.on_refresh(move || controller.refresh());
}

#[cfg(test)]
mod tests;
