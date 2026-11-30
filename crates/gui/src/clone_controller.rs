//! The clone dialog and running clones.
//!
//! Thread ownership: the [`CloneController`] and its form live on the UI
//! thread and are only touched by Slint callbacks and by futures run with
//! the injected local spawner. Clones run on the injected worker (one at a
//! time; later ones wait); their results come back as futures.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use cherry_git_application::{
    ApplicationError, CancellationToken, CloneRepository, FolderPicker, GitError,
};
use cherry_git_domain::{CloneDirectoryName, RemoteUrl, RemoteUrlError};
use slint::ComponentHandle;

use crate::changes_controller::failure_detail;
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::toast_controller::ToastController;
use crate::ui::{CloneBridge, CloneProblem, MainWindow};
use crate::view_models::{ToastActionKind, ToastIcon, ToastMessage, ToastViewModel};

/// What the clone dialog's fields hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct CloneForm {
    url: String,
    name: String,
    /// The user typed the name; it no longer follows the URL.
    name_edited: bool,
    /// Folder the repository is cloned into.
    location: Option<PathBuf>,
}

/// A clone the form asks for.
struct CloneRequest {
    url: RemoteUrl,
    parent: PathBuf,
    name: CloneDirectoryName,
}

impl CloneForm {
    /// A form for a new clone into `location`.
    fn new(location: Option<PathBuf>) -> Self {
        Self {
            location,
            ..Self::default()
        }
    }

    /// The URL changed; an untouched name follows it.
    fn set_url(&mut self, url: &str) {
        url.clone_into(&mut self.url);
        if !self.name_edited {
            self.name = CloneDirectoryName::from_url(url)
                .map(|name| name.as_str().to_owned())
                .unwrap_or_default();
        }
    }

    /// The user typed `name`; clearing it lets it follow the URL again.
    fn set_name(&mut self, name: &str) {
        name.clone_into(&mut self.name);
        self.name_edited = !name.is_empty();
    }

    /// What keeps the form from being used. Mistakes are reported before
    /// fields that are only still empty.
    fn problem(&self) -> CloneProblem {
        let url = RemoteUrl::parse(&self.url);
        if url == Err(RemoteUrlError::Invalid) {
            return CloneProblem::InvalidUrl;
        }
        if !self.name.is_empty() && CloneDirectoryName::parse(&self.name).is_err() {
            return CloneProblem::InvalidName;
        }
        if url.is_err() {
            return CloneProblem::EmptyUrl;
        }
        if self.location.is_none() {
            return CloneProblem::NoLocation;
        }
        if self.name.is_empty() {
            return CloneProblem::EmptyName;
        }
        CloneProblem::None
    }

    /// The clone to run, when every field is usable.
    fn request(&self) -> Option<CloneRequest> {
        Some(CloneRequest {
            url: RemoteUrl::parse(&self.url).ok()?,
            parent: self.location.clone()?,
            name: CloneDirectoryName::parse(&self.name).ok()?,
        })
    }

    /// The new folder's full path, when the location and name are usable.
    fn destination(&self) -> Option<PathBuf> {
        let name = CloneDirectoryName::parse(&self.name).ok()?;
        Some(self.location.as_ref()?.join(name.as_str()))
    }
}

/// Construction parameters for [`CloneController`].
pub(crate) struct CloneParts {
    pub window: slint::Weak<MainWindow>,
    pub clone: CloneRepository,
    pub folder_picker: Rc<dyn FolderPicker>,
    pub worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
    pub repository: Rc<RepositoryController>,
    pub toasts: Rc<ToastController>,
}

/// UI-thread handle for cloning; see the module documentation.
pub(crate) struct CloneController {
    parts: CloneParts,
    form: RefCell<CloneForm>,
    /// Folder of the last clone, offered first for the next one.
    last_location: RefCell<Option<PathBuf>>,
}

impl CloneController {
    pub(crate) fn new(parts: CloneParts) -> Rc<Self> {
        Rc::new(Self {
            parts,
            form: RefCell::default(),
            last_location: RefCell::default(),
        })
    }

    /// Opens the dialog with empty fields, cloning into the last clone's
    /// folder or next to the open (or most recent) repository.
    pub(crate) fn open(&self) {
        let location = self
            .last_location
            .borrow()
            .clone()
            .or_else(|| self.parts.repository.clone_parent_hint());
        self.show(CloneForm::new(location));
    }

    /// Opens the dialog holding `form`.
    fn show(&self, form: CloneForm) {
        *self.form.borrow_mut() = form;
        self.apply(true);
        if let Some(window) = self.parts.window.upgrade() {
            window.global::<CloneBridge>().set_open(true);
        }
    }

    pub(crate) fn url_edited(&self, url: &str) {
        self.form.borrow_mut().set_url(url);
        self.apply(true);
    }

    pub(crate) fn name_edited(&self, name: &str) {
        self.form.borrow_mut().set_name(name);
        // The name field already holds what was typed.
        self.apply(false);
    }

    /// Shows the folder chooser, starting at the chosen folder; picking
    /// one makes it the folder to clone into.
    pub(crate) fn choose_location(self: &Rc<Self>) {
        let start = self.form.borrow().location.clone();
        let picked = self.parts.folder_picker.pick_folder(start.as_deref());
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            if let Some(path) = picked.await {
                this.form.borrow_mut().location = Some(path);
                this.apply(false);
            }
        }));
    }

    pub(crate) fn cancelled(&self) {
        self.close();
    }

    /// Clone pressed: closes the dialog and clones in the background,
    /// showing progress (with Cancel). Unusable fields do nothing.
    pub(crate) fn confirmed(self: &Rc<Self>) {
        let form = self.form.borrow().clone();
        let Some(request) = form.request() else {
            return;
        };
        self.close();
        self.last_location.replace(Some(request.parent.clone()));
        let token = CancellationToken::new();
        let canceller = token.clone();
        let progress = self.parts.toasts.show(
            ToastViewModel::new(
                ToastMessage::Cloning,
                request.name.as_str(),
                ToastIcon::Info,
            )
            .with_actions(vec![ToastActionKind::Cancel]),
            Some(Box::new(move |action| {
                if action == ToastActionKind::Cancel {
                    canceller.cancel();
                }
            })),
        );
        let name = request.name.as_str().to_owned();
        let command = self.parts.clone.clone();
        let result = self
            .parts
            .worker
            .run(move || command.execute(&request.url, &request.parent, &request.name, &token));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let outcome = result.await;
            this.parts.toasts.close(progress);
            match outcome {
                Some(Ok(path)) => {
                    this.parts.toasts.show(
                        ToastViewModel::new(ToastMessage::Cloned, name, ToastIcon::Success)
                            .dismissable(),
                        None,
                    );
                    this.parts.repository.open_chosen(path);
                }
                Some(Err(error)) => this.report_failure(&error, form),
                None => tracing::warn!("cloning did not finish"),
            }
        }));
    }

    /// Reports a failed clone, offering Retry (the dialog again, as it
    /// was) unless it was cancelled.
    fn report_failure(self: &Rc<Self>, error: &ApplicationError, mut form: CloneForm) {
        if matches!(error.git_error(), Some(GitError::Cancelled)) {
            self.parts.toasts.show(
                ToastViewModel::new(ToastMessage::Cancelled, "", ToastIcon::Info).dismissable(),
                None,
            );
            return;
        }
        tracing::warn!(
            error = error as &dyn std::error::Error,
            "could not clone repository"
        );
        let (message, arg) = match error.git_error() {
            Some(GitError::AuthenticationFailed { .. }) => {
                (ToastMessage::AuthenticationFailed, String::new())
            }
            _ => (ToastMessage::CloneFailed, failure_detail(error)),
        };
        // The retried form keeps the name that was used.
        form.name_edited = true;
        let weak = Rc::downgrade(self);
        self.parts.toasts.show(
            ToastViewModel::new(message, arg, ToastIcon::Error)
                .with_actions(vec![ToastActionKind::Retry, ToastActionKind::Dismiss]),
            Some(Box::new(move |action| {
                if action == ToastActionKind::Retry
                    && let Some(this) = weak.upgrade()
                {
                    this.show(form.clone());
                }
            })),
        );
    }

    fn close(&self) {
        if let Some(window) = self.parts.window.upgrade() {
            window.global::<CloneBridge>().set_open(false);
        }
    }

    /// Shows the form in the dialog; `fields` also replaces the text fields
    /// (not while the user types in one, which would move the cursor).
    fn apply(&self, fields: bool) {
        let Some(window) = self.parts.window.upgrade() else {
            return;
        };
        let form = self.form.borrow();
        let bridge = window.global::<CloneBridge>();
        if fields {
            if bridge.get_url().as_str() != form.url {
                bridge.set_url(form.url.as_str().into());
            }
            bridge.set_name(form.name.as_str().into());
        }
        bridge.set_location(
            form.location
                .as_ref()
                .map(|path| path.display().to_string())
                .unwrap_or_default()
                .into(),
        );
        bridge.set_destination(
            form.destination()
                .map(|path| path.display().to_string())
                .unwrap_or_default()
                .into(),
        );
        bridge.set_problem(form.problem());
    }
}

#[cfg(test)]
mod tests;
