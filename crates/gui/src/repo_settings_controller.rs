//! Repository settings: the dialog, the shared-settings banner, and tag
//! folders in the sidebar (menus, drag and drop, and the folder dialog).
//!
//! Thread ownership: the [`RepoSettingsController`] lives on the UI thread
//! and is only used from Slint callbacks and futures run with the injected
//! local spawner. Git and file work runs on the repository worker thread;
//! results come back as futures, so no lock is held across work or UI
//! updates. After every change the repository is reloaded, which reloads
//! the folders, the banner, and the open dialog.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

use cherry_git_application::{
    ApplicationError, ChangeBranchProfiles, ChangeDescriptionLinks, ChangeTagFolders,
    EnableSharedSettings, LoadBranchProfiles, LoadDescriptionLinks, LoadRepositorySettings,
    LoadTagFolders, RepositorySettingsSnapshot, SetEditorProperty, SetSharedGitSetting,
    SetSharedSettingsApplied, TagFolderChange, TagFoldersSnapshot,
};
use cherry_git_domain::{BranchProfiles, FolderPath, repository_display_name};

use crate::bindings::{
    DialogStatus, FolderDialogView, apply_folder_dialog, apply_folder_name_problem,
    apply_repo_banner, apply_repository_settings, apply_repository_settings_open,
};
use crate::presenters::{
    TagRow, choice_value, folder_name_problem, folder_target_paths, present_repository_settings,
    repo_banner,
};
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::toast_controller::ToastController;
use crate::ui::{MainWindow, TagMenuAction};
use crate::view_models::{
    FolderDialogKind, FolderNameProblemView, RepoSettingKey, RepositorySettingsView, ToastIcon,
    ToastMessage, ToastViewModel,
};

/// Application use cases for repository settings. They block on git and
/// the file system, so they only run on the worker thread.
#[derive(Clone)]
pub struct RepoSettingsServices {
    /// Reads the settings page.
    pub load_settings: LoadRepositorySettings,
    /// Reads the tag folders.
    pub load_tag_folders: LoadTagFolders,
    /// Turns repository settings on.
    pub enable: EnableSharedSettings,
    /// Applies or stops applying the shared `.gitconfig`.
    pub set_applied: SetSharedSettingsApplied,
    /// Changes a shared git setting.
    pub set_git_setting: SetSharedGitSetting,
    /// Changes an EditorConfig property.
    pub set_editor_property: SetEditorProperty,
    /// Changes the tag folders.
    pub change_tag_folders: ChangeTagFolders,
    /// Reads the description links.
    pub load_description_links: LoadDescriptionLinks,
    /// Changes the description links.
    pub change_description_links: ChangeDescriptionLinks,
    /// Reads the branch profiles.
    pub load_branch_profiles: LoadBranchProfiles,
    /// Changes the branch profiles.
    pub change_branch_profiles: ChangeBranchProfiles,
}

/// What the open tag folder dialog will do on confirm.
#[derive(Debug, Clone, PartialEq, Eq)]
enum FolderDialog {
    /// Turn settings on, then ask for a new top-level folder.
    Enable,
    Create(Option<FolderPath>),
    Rename(FolderPath),
    Pattern(FolderPath),
}

#[derive(Default)]
struct State {
    /// The repository the folders and settings belong to.
    root: Option<PathBuf>,
    /// Repository settings are on (folders can be changed).
    enabled: bool,
    /// Repositories whose banner the user dismissed this session.
    dismissed: BTreeSet<PathBuf>,
    /// Last loaded settings (for the banner after a dismissal).
    snapshot: Option<RepositorySettingsSnapshot>,
    view: RepositorySettingsView,
    status: DialogStatus,
    dialog_open: bool,
    folder_dialog: Option<FolderDialog>,
    /// The open repository's branch profiles.
    profiles: BranchProfiles,
}

/// UI-thread handle for repository settings; see the module documentation.
pub(crate) struct RepoSettingsController {
    window: slint::Weak<MainWindow>,
    services: RepoSettingsServices,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    repository: Rc<RepositoryController>,
    toasts: Rc<ToastController>,
    state: RefCell<State>,
}

/// Construction parameters for [`RepoSettingsController`].
pub(crate) struct RepoSettingsParts {
    pub window: slint::Weak<MainWindow>,
    pub services: RepoSettingsServices,
    pub worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
    pub repository: Rc<RepositoryController>,
    pub toasts: Rc<ToastController>,
}

impl RepoSettingsController {
    pub(crate) fn new(parts: RepoSettingsParts) -> Rc<Self> {
        Rc::new(Self {
            window: parts.window,
            services: parts.services,
            worker: parts.worker,
            spawn: parts.spawn,
            repository: parts.repository,
            toasts: parts.toasts,
            state: RefCell::default(),
        })
    }

    /// The open repository was (re)loaded: reads its folders and settings.
    pub(crate) fn repository_opened(self: &Rc<Self>) {
        let root = self.repository.repository_root();
        let changed = self.state.borrow().root != root;
        self.state.borrow_mut().root.clone_from(&root);
        if changed {
            self.close_folder_dialog();
            if self.state.borrow().dialog_open {
                self.close();
            }
            self.clear_branch_profiles();
        } else {
            // The checked-out branch may have changed: show its profile now,
            // before the profiles are read again.
            self.show_profiles();
        }
        let Some(root) = root else {
            {
                let mut state = self.state.borrow_mut();
                state.enabled = false;
                state.snapshot = None;
                state.view = RepositorySettingsView::default();
            }
            self.clear_description_links();
            self.clear_branch_profiles();
            self.show_dialog();
            self.show_banner();
            return;
        };
        let folders = self.services.load_tag_folders.clone();
        let settings = self.services.load_settings.clone();
        let links = self.services.load_description_links.clone();
        let profiles = self.services.load_branch_profiles.clone();
        let result = self.worker.run(move || {
            (
                folders.execute(&root),
                settings.execute(&root),
                links.execute(&root),
                profiles.execute(&root),
            )
        });
        let this = Rc::clone(self);
        let expected = self.state.borrow().root.clone();
        (self.spawn)(Box::pin(async move {
            let Some((folders, settings, links, profiles)) = result.await else {
                return;
            };
            if this.state.borrow().root != expected {
                return;
            }
            this.show_folders(folders);
            this.show_description_links(links);
            this.show_branch_profiles(profiles);
            this.show_settings(settings);
        }));
    }

    fn show_folders(&self, result: Result<TagFoldersSnapshot, ApplicationError>) {
        match result {
            Ok(snapshot) => {
                self.state.borrow_mut().enabled = snapshot.enabled;
                self.repository.set_tag_folders(snapshot.tree);
            }
            Err(error) => tracing::warn!(
                error = &error as &dyn std::error::Error,
                "could not read the tag folders"
            ),
        }
    }

    fn show_settings(&self, result: Result<RepositorySettingsSnapshot, ApplicationError>) {
        {
            let mut state = self.state.borrow_mut();
            state.status.loading = false;
            match result {
                Ok(snapshot) => {
                    state.view = present_repository_settings(&snapshot);
                    state.snapshot = Some(snapshot);
                    state.status.failed = false;
                }
                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not read the repository settings"
                    );
                    state.snapshot = None;
                    state.status.failed = true;
                }
            }
        }
        self.show_dialog();
        self.show_banner();
    }

    fn show_dialog(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let state = self.state.borrow();
        let name = state
            .root
            .as_deref()
            .map(repository_display_name)
            .unwrap_or_default();
        apply_repository_settings(&window, &state.view, state.status, &name);
    }

    fn show_banner(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let state = self.state.borrow();
        let dismissed = state
            .root
            .as_ref()
            .is_some_and(|root| state.dismissed.contains(root));
        let banner = state
            .snapshot
            .as_ref()
            .filter(|_| state.root.is_some())
            .map(|snapshot| repo_banner(snapshot, dismissed))
            .unwrap_or_default();
        apply_repo_banner(&window, banner);
    }

    // ── Dialog ──────────────────────────────────────────────────────────

    /// Opens the repository settings dialog at `page` (when a repository is
    /// open) and reads the settings again.
    pub(crate) fn open(self: &Rc<Self>, page: Option<i32>) {
        if self.state.borrow().root.is_none() {
            return;
        }
        {
            let mut state = self.state.borrow_mut();
            state.dialog_open = true;
            state.status.loading = state.snapshot.is_none();
        }
        self.show_dialog();
        if let Some(window) = self.window.upgrade() {
            apply_repository_settings_open(&window, true, page);
        }
        self.repository_opened();
    }

    /// Closes the repository settings dialog.
    pub(crate) fn close(&self) {
        self.state.borrow_mut().dialog_open = false;
        if let Some(window) = self.window.upgrade() {
            apply_repository_settings_open(&window, false, None);
        }
    }

    /// The banner's Review button: opens the dialog's overview.
    pub(crate) fn review(self: &Rc<Self>) {
        self.open(Some(0));
    }

    /// Hides the banner for this repository until the app restarts.
    pub(crate) fn dismiss_banner(&self) {
        {
            let mut state = self.state.borrow_mut();
            if let Some(root) = state.root.clone() {
                state.dismissed.insert(root);
            }
        }
        self.show_banner();
    }

    /// Turns repository settings on.
    pub(crate) fn enable(self: &Rc<Self>) {
        let enable = self.services.enable.clone();
        self.change(
            ToastMessage::RepoSettingsFailed,
            move |root| enable.execute(root),
            true,
        );
    }

    /// Applies (or stops applying) the shared `.gitconfig` in this clone.
    pub(crate) fn set_applied(self: &Rc<Self>, applied: bool) {
        let command = self.services.set_applied.clone();
        self.change(
            ToastMessage::RepoSettingsFailed,
            move |root| command.execute(root, applied),
            false,
        );
    }

    /// Choice `choice` of dialog row `index` was picked.
    pub(crate) fn choose(self: &Rc<Self>, index: usize, choice: usize) {
        let row = self.state.borrow().view.rows.get(index).cloned();
        if let Some(row) = row {
            self.set_value(row.key, choice_value(&row, choice));
        }
    }

    /// Free text `text` was entered in dialog row `index`.
    pub(crate) fn enter_text(self: &Rc<Self>, index: usize, text: &str) {
        let key = self.state.borrow().view.rows.get(index).map(|row| row.key);
        let text = text.trim();
        if let Some(key) = key {
            self.set_value(key, (!text.is_empty()).then(|| text.to_owned()));
        }
    }

    fn set_value(self: &Rc<Self>, key: RepoSettingKey, value: Option<String>) {
        match key {
            RepoSettingKey::Git(setting) => {
                let command = self.services.set_git_setting.clone();
                self.change(
                    ToastMessage::RepoSettingsFailed,
                    move |root| command.execute(root, setting, value.as_deref()),
                    false,
                );
            }
            RepoSettingKey::Editor(property) => {
                let command = self.services.set_editor_property.clone();
                self.change(
                    ToastMessage::RepoSettingsFailed,
                    move |root| command.execute(root, property, value.as_deref()),
                    false,
                );
            }
        }
    }

    /// Runs `job` on the open repository; then reloads it, or reports
    /// `failure`. `announce` shows the "turned on" toast on success.
    fn change<F>(self: &Rc<Self>, failure: ToastMessage, job: F, announce: bool)
    where
        F: FnOnce(&std::path::Path) -> Result<(), ApplicationError> + Send + 'static,
    {
        let Some(root) = self.state.borrow().root.clone() else {
            return;
        };
        self.state.borrow_mut().status.busy = true;
        self.show_dialog();
        let result = self.worker.run(move || job(&root));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await;
            this.state.borrow_mut().status.busy = false;
            match result {
                Some(Ok(())) => {
                    if announce {
                        this.toasts.show(
                            ToastViewModel::new(
                                ToastMessage::RepoSettingsEnabled,
                                "",
                                ToastIcon::Success,
                            )
                            .dismissable(),
                            None,
                        );
                    }
                }
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not change repository settings"
                    );
                    this.toasts.show(
                        ToastViewModel::new(failure, "", ToastIcon::Error).dismissable(),
                        None,
                    );
                }
                None => tracing::warn!("repository settings change did not run"),
            }
            this.show_dialog();
            this.repository.reload();
        }));
    }

    // ── Tag folders ─────────────────────────────────────────────────────

    /// A Tags context-menu command on row `index` (`None`: the header).
    pub(crate) fn tag_menu(
        self: &Rc<Self>,
        action: TagMenuAction,
        index: Option<usize>,
        target: Option<usize>,
    ) {
        let row = index.and_then(|index| self.repository.tag_row(index));
        let folder = match &row {
            Some(TagRow::Folder(path)) => Some(path.clone()),
            _ => None,
        };
        match action {
            TagMenuAction::CreateFolder => self.ask_create(None),
            TagMenuAction::NewSubfolder => {
                if let Some(folder) = folder {
                    self.ask_create(Some(folder));
                }
            }
            TagMenuAction::RenameFolder => {
                if let Some(folder) = folder {
                    self.open_folder_dialog(FolderDialog::Rename(folder));
                }
            }
            TagMenuAction::SetPattern => {
                if let Some(folder) = folder {
                    self.open_folder_dialog(FolderDialog::Pattern(folder));
                }
            }
            TagMenuAction::DeleteFolder => {
                if let Some(folder) = folder {
                    self.change_folders(TagFolderChange::Delete(folder), None);
                }
            }
            TagMenuAction::CleanUp => {
                if let Some(folder) = folder {
                    let existing = self.repository.tag_names();
                    self.change_folders(
                        TagFolderChange::PruneMissing {
                            existing,
                            scope: Some(folder),
                        },
                        None,
                    );
                }
            }
            TagMenuAction::MoveToRoot => {
                if let Some(row) = row {
                    self.move_row(row, None);
                }
            }
            TagMenuAction::MoveToFolder => {
                let destination = target.and_then(|target| {
                    folder_target_paths(&self.repository.tag_folders())
                        .get(target)
                        .cloned()
                });
                if let (Some(row), Some(destination)) = (row, destination) {
                    self.move_row(row, Some(destination));
                }
            }
        }
    }

    /// Tags row `from` was dropped on row `to` (`None`: the Tags header).
    pub(crate) fn tag_dropped(self: &Rc<Self>, from: usize, to: Option<usize>) {
        let Some(row) = self.repository.tag_row(from) else {
            return;
        };
        let destination = match to {
            None => None,
            Some(to) => match self.repository.tag_row(to) {
                Some(TagRow::Folder(path)) => Some(path),
                _ => return,
            },
        };
        self.move_row(row, destination);
    }

    fn move_row(self: &Rc<Self>, row: TagRow, destination: Option<FolderPath>) {
        let change = match row {
            TagRow::Folder(path) => {
                if destination.as_ref() == path.parent().as_ref() {
                    return;
                }
                TagFolderChange::MoveFolder {
                    path,
                    parent: destination.clone(),
                }
            }
            TagRow::Tag(index) => {
                let Some(tag) = self.repository.tag_names().get(index).cloned() else {
                    return;
                };
                TagFolderChange::FileTag {
                    tag,
                    folder: destination.clone(),
                }
            }
        };
        self.change_folders(change, destination);
    }

    fn ask_create(self: &Rc<Self>, parent: Option<FolderPath>) {
        if self.state.borrow().enabled {
            self.open_folder_dialog(FolderDialog::Create(parent));
        } else {
            self.open_folder_dialog(FolderDialog::Enable);
        }
    }

    fn open_folder_dialog(&self, dialog: FolderDialog) {
        let tree = self.repository.tag_folders();
        let view = match &dialog {
            FolderDialog::Enable => FolderDialogView {
                kind: FolderDialogKind::Enable,
                folder: String::new(),
                name: String::new(),
                pattern: String::new(),
                problem: FolderNameProblemView::None,
            },
            FolderDialog::Create(parent) => FolderDialogView {
                kind: FolderDialogKind::Create,
                folder: parent.as_ref().map(display).unwrap_or_default(),
                name: String::new(),
                pattern: String::new(),
                problem: FolderNameProblemView::Empty,
            },
            FolderDialog::Rename(path) => FolderDialogView {
                kind: FolderDialogKind::Rename,
                folder: display(path),
                name: path.name().to_owned(),
                pattern: String::new(),
                problem: FolderNameProblemView::None,
            },
            FolderDialog::Pattern(path) => FolderDialogView {
                kind: FolderDialogKind::Pattern,
                folder: display(path),
                name: String::new(),
                pattern: tree
                    .folder(path)
                    .and_then(|folder| folder.pattern.clone())
                    .unwrap_or_default(),
                problem: FolderNameProblemView::None,
            },
        };
        self.state.borrow_mut().folder_dialog = Some(dialog);
        if let Some(window) = self.window.upgrade() {
            apply_folder_dialog(&window, Some(&view));
        }
    }

    fn close_folder_dialog(&self) {
        self.state.borrow_mut().folder_dialog = None;
        if let Some(window) = self.window.upgrade() {
            apply_folder_dialog(&window, None);
        }
    }

    /// The folder name was edited: shows whether it can be used.
    pub(crate) fn folder_name_edited(&self, name: &str) {
        let dialog = self.state.borrow().folder_dialog.clone();
        let tree = self.repository.tag_folders();
        let problem = match &dialog {
            Some(FolderDialog::Create(parent)) => {
                folder_name_problem(&tree, parent.as_ref(), name, None)
            }
            Some(FolderDialog::Rename(path)) => {
                folder_name_problem(&tree, path.parent().as_ref(), name, Some(path))
            }
            _ => FolderNameProblemView::None,
        };
        if let Some(window) = self.window.upgrade() {
            apply_folder_name_problem(&window, problem);
        }
    }

    /// The tag folder dialog was confirmed.
    pub(crate) fn folder_dialog_confirmed(self: &Rc<Self>, name: &str, pattern: &str) {
        let Some(dialog) = self.state.borrow().folder_dialog.clone() else {
            return;
        };
        self.close_folder_dialog();
        let pattern = Some(pattern.trim().to_owned()).filter(|pattern| !pattern.is_empty());
        match dialog {
            FolderDialog::Enable => self.enable_then_create(),
            FolderDialog::Create(parent) => {
                let expand = parent.clone();
                let path = match &parent {
                    Some(parent) => parent.child(name),
                    None => match FolderPath::parse(name) {
                        Ok(path) => path,
                        Err(_) => return,
                    },
                };
                self.change_folders(
                    TagFolderChange::Create {
                        parent,
                        name: name.to_owned(),
                    },
                    expand,
                );
                if let Some(pattern) = pattern {
                    self.change_folders(
                        TagFolderChange::SetPattern {
                            path,
                            pattern: Some(pattern),
                        },
                        None,
                    );
                }
            }
            FolderDialog::Rename(path) => self.change_folders(
                TagFolderChange::Rename {
                    path,
                    name: name.to_owned(),
                },
                None,
            ),
            FolderDialog::Pattern(path) => {
                self.change_folders(TagFolderChange::SetPattern { path, pattern }, None);
            }
        }
    }

    /// The tag folder dialog was cancelled.
    pub(crate) fn folder_dialog_cancelled(&self) {
        self.close_folder_dialog();
    }

    fn enable_then_create(self: &Rc<Self>) {
        let Some(root) = self.state.borrow().root.clone() else {
            return;
        };
        let enable = self.services.enable.clone();
        let result = self.worker.run(move || enable.execute(&root));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            match result.await {
                Some(Ok(())) => {
                    this.state.borrow_mut().enabled = true;
                    this.toasts.show(
                        ToastViewModel::new(
                            ToastMessage::RepoSettingsEnabled,
                            "",
                            ToastIcon::Success,
                        )
                        .dismissable(),
                        None,
                    );
                    this.repository.reload();
                    this.open_folder_dialog(FolderDialog::Create(None));
                }
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not turn on repository settings"
                    );
                    this.toasts.show(
                        ToastViewModel::new(ToastMessage::RepoSettingsFailed, "", ToastIcon::Error)
                            .dismissable(),
                        None,
                    );
                }
                None => tracing::warn!("turning on repository settings did not run"),
            }
        }));
    }

    /// Applies `change` in the background, then shows the new folders
    /// (opening `expand`) and reloads the repository (the staged file).
    fn change_folders(self: &Rc<Self>, change: TagFolderChange, expand: Option<FolderPath>) {
        let Some(root) = self.state.borrow().root.clone() else {
            return;
        };
        let command = self.services.change_tag_folders.clone();
        let result = self.worker.run(move || command.execute(&root, &change));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            match result.await {
                Some(Ok(tree)) => {
                    this.repository.set_tag_folders(tree);
                    if let Some(path) = &expand {
                        this.repository.expand_folder(path);
                    }
                    this.repository.reload();
                }
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not change the tag folders"
                    );
                    this.toasts.show(
                        ToastViewModel::new(ToastMessage::TagFoldersFailed, "", ToastIcon::Error)
                            .dismissable(),
                        None,
                    );
                }
                None => tracing::warn!("tag folder change did not run"),
            }
        }));
    }
}

mod branch_profiles;
mod description_links;

/// "Parent / Child".
fn display(path: &FolderPath) -> String {
    path.segments().join(" / ")
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use cherry_git_application::{
        ConfigEntry, GitError, RepositoryConfig, RepositoryFileError, RepositoryFiles, ScopedEntry,
        SharedSettingsPorts,
    };
    use cherry_git_domain::RecentRepositories;
    use slint::{ComponentHandle, Model};

    use super::*;
    use crate::presenters::PROFILE_SWATCHES;
    use crate::presenters::fixtures::fixture_snapshot;
    use crate::repository_controller::tests::{FakePicker, controller, immediate_spawner};
    use crate::ui::{
        DescriptionLinkProblemData, FolderDialogMode, FolderNameProblemData, ProfileBridge,
        ProfileProblemData, RepoBannerKind, RepoSettingsBridge,
    };

    /// Working tree files, shared by the fake config (which reads the
    /// tag-folder and git keys back from the `.gitconfig` text).
    #[derive(Default)]
    struct Files {
        files: Mutex<HashMap<String, String>>,
        fail_writes: Mutex<bool>,
    }

    impl Files {
        fn text(&self, path: &str) -> Option<String> {
            self.files.lock().unwrap().get(path).cloned()
        }
    }

    impl RepositoryFiles for Files {
        fn read_text(
            &self,
            _: &Path,
            relative: &str,
        ) -> Result<Option<String>, RepositoryFileError> {
            Ok(self.text(relative))
        }

        fn write_text(
            &self,
            _: &Path,
            relative: &str,
            text: &str,
        ) -> Result<(), RepositoryFileError> {
            if *self.fail_writes.lock().unwrap() {
                return Err(RepositoryFileError::OutsideRepository(relative.to_owned()));
            }
            self.files
                .lock()
                .unwrap()
                .insert(relative.to_owned(), text.to_owned());
            Ok(())
        }

        fn read_bytes(&self, _: &Path, _: &str) -> Result<Option<Vec<u8>>, RepositoryFileError> {
            Ok(None)
        }

        fn write_bytes(
            &self,
            _: &Path,
            relative: &str,
            _: &[u8],
        ) -> Result<(), RepositoryFileError> {
            Err(RepositoryFileError::OutsideRepository(relative.to_owned()))
        }

        fn find_root_file(
            &self,
            _: &Path,
            _: &[&str],
        ) -> Result<Option<String>, RepositoryFileError> {
            Ok(None)
        }

        fn remove(&self, _: &Path, _: &str) -> Result<(), RepositoryFileError> {
            Ok(())
        }
    }

    /// Parses the simple `.gitconfig` text the commands write.
    fn entries(text: &str) -> Vec<ConfigEntry> {
        let mut section = String::new();
        let mut entries = Vec::new();
        for line in text.lines().map(str::trim) {
            if let Some(header) = line
                .strip_prefix('[')
                .and_then(|rest| rest.strip_suffix(']'))
            {
                section = match header.split_once(' ') {
                    Some((name, sub)) => {
                        format!("{}.{}", name.to_ascii_lowercase(), sub.trim_matches('"'))
                    }
                    None => header.to_ascii_lowercase(),
                };
            } else if let Some((key, value)) = line.split_once('=') {
                let value = value.trim().trim_matches('"').replace("\\\"", "\"");
                entries.push(ConfigEntry::new(
                    &format!("{section}.{}", key.trim().to_ascii_lowercase()),
                    &value,
                ));
            }
        }
        entries
    }

    struct Config {
        files: Arc<Files>,
        included: Mutex<bool>,
    }

    impl RepositoryConfig for Config {
        fn shared_entries(&self, _: &Path) -> Result<Vec<ConfigEntry>, GitError> {
            Ok(self
                .files
                .text(".gitconfig")
                .map(|text| entries(&text))
                .unwrap_or_default())
        }

        fn set_shared_value(
            &self,
            _: &Path,
            key: &str,
            value: Option<&str>,
        ) -> Result<(), GitError> {
            let (section, name) = key.rsplit_once('.').unwrap_or((key, ""));
            let mut text = self.files.text(".gitconfig").unwrap_or_default();
            if let Some(value) = value {
                text.push_str(&format!("[{section}]\n\t{name} = {value}\n"));
            }
            self.files
                .files
                .lock()
                .unwrap()
                .insert(".gitconfig".to_owned(), text);
            Ok(())
        }

        fn effective_entries(&self, _: &Path) -> Result<Vec<ScopedEntry>, GitError> {
            Ok(Vec::new())
        }

        fn is_shared_included(&self, _: &Path) -> Result<bool, GitError> {
            Ok(*self.included.lock().unwrap())
        }

        fn include_shared(&self, _: &Path) -> Result<(), GitError> {
            *self.included.lock().unwrap() = true;
            Ok(())
        }

        fn remove_shared_include(&self, _: &Path) -> Result<(), GitError> {
            *self.included.lock().unwrap() = false;
            Ok(())
        }

        fn stage(&self, _: &Path, _: &[&str]) -> Result<(), GitError> {
            Ok(())
        }

        fn stage_removal(&self, _: &Path, _: &[&str]) -> Result<(), GitError> {
            Ok(())
        }
    }

    struct Setup {
        window: MainWindow,
        files: Arc<Files>,
        config: Arc<Config>,
        repository: Rc<RepositoryController>,
        settings: Rc<RepoSettingsController>,
    }

    fn setup(files: &[(&str, &str)]) -> Setup {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let store = Arc::new(Files::default());
        for (path, text) in files {
            store
                .files
                .lock()
                .unwrap()
                .insert((*path).to_owned(), (*text).to_owned());
        }
        let config = Arc::new(Config {
            files: Arc::clone(&store),
            included: Mutex::new(false),
        });
        let repository = controller(
            &window,
            Rc::new(FakePicker::default()),
            RecentRepositories::default(),
        );
        let ports = SharedSettingsPorts::new(Arc::clone(&config) as _, Arc::clone(&store) as _);
        let services = RepoSettingsServices {
            load_settings: LoadRepositorySettings::new(
                Arc::clone(&config) as _,
                Arc::clone(&store) as _,
            ),
            load_tag_folders: LoadTagFolders::new(
                Arc::clone(&config) as _,
                Arc::clone(&store) as _,
            ),
            enable: EnableSharedSettings::new(ports.clone()),
            set_applied: SetSharedSettingsApplied::new(ports.clone()),
            set_git_setting: SetSharedGitSetting::new(ports.clone()),
            set_editor_property: SetEditorProperty::new(ports.clone()),
            change_tag_folders: ChangeTagFolders::new(ports.clone()),
            load_description_links: LoadDescriptionLinks::new(
                Arc::clone(&config) as _,
                Arc::clone(&store) as _,
            ),
            change_description_links: ChangeDescriptionLinks::new(ports.clone()),
            load_branch_profiles: LoadBranchProfiles::new(
                Arc::clone(&config) as _,
                Arc::clone(&store) as _,
            ),
            change_branch_profiles: ChangeBranchProfiles::new(ports),
        };
        let settings = RepoSettingsController::new(RepoSettingsParts {
            window: window.as_weak(),
            services,
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
            repository: Rc::clone(&repository),
            toasts: ToastController::new(&window),
        });
        let opened = Rc::downgrade(&settings);
        repository.add_opened_listener(Box::new(move || {
            if let Some(settings) = opened.upgrade() {
                settings.repository_opened();
            }
        }));
        repository.open(fixture_snapshot().root);
        Setup {
            window,
            files: store,
            config,
            repository,
            settings,
        }
    }

    /// Labels of the Tags section rows.
    fn tag_labels(window: &MainWindow) -> Vec<String> {
        let sections = window.get_sidebar().sections;
        (0..sections.row_count())
            .filter_map(|index| sections.row_data(index))
            .find(|section| section.kind == crate::ui::SidebarSectionKind::Tags)
            .map(|section| {
                section
                    .items
                    .iter()
                    .map(|item| item.label.to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn bridge(window: &MainWindow) -> RepoSettingsBridge<'_> {
        window.global::<RepoSettingsBridge>()
    }

    #[test]
    fn creating_a_folder_first_turns_settings_on() {
        let s = setup(&[]);
        s.settings.tag_menu(TagMenuAction::CreateFolder, None, None);
        let bridge = bridge(&s.window);
        assert!(bridge.get_folder_dialog_open());
        assert_eq!(bridge.get_folder_dialog_mode(), FolderDialogMode::Enable);

        s.settings.folder_dialog_confirmed("", "");
        assert!(s.files.text(".gitconfig").is_some());
        assert!(s.files.text(".editorconfig").is_some());
        assert!(*s.config.included.lock().unwrap());
        assert_eq!(bridge.get_folder_dialog_mode(), FolderDialogMode::Create);
        assert_eq!(
            bridge.get_folder_name_problem(),
            FolderNameProblemData::Empty
        );

        s.settings.folder_name_edited("Releases");
        assert_eq!(
            bridge.get_folder_name_problem(),
            FolderNameProblemData::None
        );
        s.settings.folder_dialog_confirmed("Releases", "v2.4*");
        assert!(!bridge.get_folder_dialog_open());
        // The pattern files v2.4.0 into the (collapsed) folder.
        assert_eq!(tag_labels(&s.window), ["Releases", "v2.4.0", "v2.3.1"]);
        assert_eq!(
            s.repository
                .tag_folders()
                .folder(&FolderPath::parse("Releases").unwrap())
                .and_then(|folder| folder.pattern.clone())
                .as_deref(),
            Some("v2.4*")
        );
    }

    #[test]
    fn tags_and_folders_move_by_drag_and_menu() {
        let s = setup(&[(
            ".gitconfig",
            "[cherrygit-tags]\n\tfolder = \"A\"\n\tfolder = \"B\"\n",
        )]);
        assert_eq!(tag_labels(&s.window), ["A", "B", "v2.4.0", "v2.3.1"]);
        // Drop v2.4.0 (row 2) on folder A (row 0).
        s.settings.tag_dropped(2, Some(0));
        assert_eq!(tag_labels(&s.window), ["A", "v2.4.0", "B", "v2.3.1"]);
        let tree = s.repository.tag_folders();
        assert_eq!(
            tree.folder(&FolderPath::parse("A").unwrap()).unwrap().tags,
            ["v2.4.0"]
        );
        // A was opened to show the dropped tag; dropping on a tag does nothing.
        s.settings.tag_dropped(3, Some(1));
        // Folder B into A through the menu ("Move to" target 0 is A).
        s.settings
            .tag_menu(TagMenuAction::MoveToFolder, Some(2), Some(0));
        assert!(
            s.repository
                .tag_folders()
                .folder(&FolderPath::parse("A/B").unwrap())
                .is_some()
        );
        // The tag back to the top.
        s.settings
            .tag_menu(TagMenuAction::MoveToRoot, Some(2), None);
        assert!(
            s.repository
                .tag_folders()
                .folder(&FolderPath::parse("A").unwrap())
                .unwrap()
                .tags
                .is_empty()
        );
        // Dropping on the header moves to the top as well.
        s.settings.tag_dropped(1, None);
        assert!(
            s.repository
                .tag_folders()
                .folder(&FolderPath::parse("B").unwrap())
                .is_some()
        );
    }

    #[test]
    fn folder_menu_renames_sets_patterns_cleans_up_and_deletes() {
        let s = setup(&[(
            ".gitconfig",
            "[cherrygit-tags]\n\tfolder = \"A\"\n[cherrygit-tag-folder \"A\"]\n\ttag = \"gone\"\n",
        )]);
        let bridge = bridge(&s.window);
        s.settings
            .tag_menu(TagMenuAction::RenameFolder, Some(0), None);
        assert_eq!(bridge.get_folder_dialog_mode(), FolderDialogMode::Rename);
        assert_eq!(bridge.get_folder_dialog_name(), "A");
        s.settings.folder_name_edited("A");
        assert_eq!(
            bridge.get_folder_name_problem(),
            FolderNameProblemData::None
        );
        s.settings.folder_dialog_confirmed("Z", "");
        assert_eq!(tag_labels(&s.window)[0], "Z");

        s.settings
            .tag_menu(TagMenuAction::SetPattern, Some(0), None);
        assert_eq!(bridge.get_folder_dialog_mode(), FolderDialogMode::Pattern);
        s.settings.folder_dialog_confirmed("", "v*");
        let z = FolderPath::parse("Z").unwrap();
        assert_eq!(
            s.repository
                .tag_folders()
                .folder(&z)
                .unwrap()
                .pattern
                .as_deref(),
            Some("v*")
        );

        s.settings.tag_menu(TagMenuAction::CleanUp, Some(0), None);
        assert!(
            s.repository
                .tag_folders()
                .folder(&z)
                .unwrap()
                .tags
                .is_empty()
        );

        s.settings
            .tag_menu(TagMenuAction::NewSubfolder, Some(0), None);
        assert_eq!(bridge.get_folder_dialog_folder(), "Z");
        s.settings.folder_dialog_cancelled();
        assert!(!bridge.get_folder_dialog_open());

        s.settings
            .tag_menu(TagMenuAction::DeleteFolder, Some(0), None);
        assert!(s.repository.tag_folders().is_empty());
        assert_eq!(tag_labels(&s.window), ["v2.4.0", "v2.3.1"]);
    }

    #[test]
    fn failed_folder_changes_show_a_toast() {
        let s = setup(&[(".gitconfig", "[cherrygit-tags]\n\tfolder = \"A\"\n")]);
        *s.files.fail_writes.lock().unwrap() = true;
        s.settings
            .tag_menu(TagMenuAction::DeleteFolder, Some(0), None);
        let toasts = s.window.get_toasts();
        assert_eq!(toasts.row_count(), 1);
        assert_eq!(
            toasts.row_data(0).unwrap().message,
            crate::ui::ToastMessage::TagFoldersFailed
        );
    }

    #[test]
    fn banner_offers_review_until_applied_or_dismissed() {
        let s = setup(&[(".gitconfig", "[pull]\n\trebase = true\n")]);
        let bridge = bridge(&s.window);
        assert_eq!(bridge.get_banner(), RepoBannerKind::Review);
        s.settings.review();
        assert!(bridge.get_open());
        assert_eq!(bridge.get_page(), 0);
        assert_eq!(bridge.get_repo_name(), "orbit-api");
        s.settings.set_applied(true);
        assert!(bridge.get_applied());
        assert_eq!(bridge.get_banner(), RepoBannerKind::None);
        s.settings.set_applied(false);
        assert_eq!(bridge.get_banner(), RepoBannerKind::Review);
        s.settings.dismiss_banner();
        assert_eq!(bridge.get_banner(), RepoBannerKind::None);
        s.settings.close();
        assert!(!bridge.get_open());
    }

    #[test]
    fn dialog_rows_change_git_and_editor_settings() {
        let s = setup(&[]);
        let bridge = bridge(&s.window);
        s.settings.open(Some(1));
        assert!(!bridge.get_enabled());
        s.settings.enable();
        assert!(bridge.get_enabled());
        let rows = bridge.get_rows();
        let index_of = |key: &str| {
            (0..rows.row_count())
                .find(|&index| rows.row_data(index).unwrap().key == key)
                .unwrap()
        };
        // fetch.prune choices: Not set, true, false.
        s.settings.choose(index_of("fetch.prune"), 1);
        assert!(s.files.text(".gitconfig").unwrap().contains("prune = true"));
        s.settings
            .enter_text(index_of("commit.template"), " .gitmessage ");
        assert!(
            s.files
                .text(".gitconfig")
                .unwrap()
                .contains("template = .gitmessage")
        );
        s.settings.choose(index_of("indent_style"), 1);
        assert!(
            s.files
                .text(".editorconfig")
                .unwrap()
                .contains("indent_style = space")
        );
        // An invalid path is reported.
        s.settings
            .enter_text(index_of("commit.template"), "../outside");
        assert_eq!(s.window.get_toasts().row_count(), 2);
    }

    /// Advances Slint's mock clock and runs pending animations.
    fn advance(window: &MainWindow, millis: u64) {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(millis));
        slint::platform::update_timers_and_animations();
        window.window().request_redraw();
    }

    fn row_shown(window: &MainWindow, label: &str) -> bool {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
            .next()
            .is_some()
    }

    #[test]
    fn folder_contents_slide_in_and_leave_the_tree_after_closing() {
        let s = setup(&[(
            ".gitconfig",
            "[cherrygit-tags]\n\tfolder = \"A\"\n[cherrygit-tag-folder \"A\"]\n\ttag = \"v2.4.0\"\n",
        )]);
        s.window.show().unwrap();
        s.window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        s.repository
            .toggle_section(crate::view_models::SidebarSectionKind::Tags);
        advance(&s.window, 1000);
        let tag = "v2.4.0, 2026-11-14";
        assert!(
            !row_shown(&s.window, tag),
            "collapsed folders hide their tags"
        );

        let folder = FolderPath::parse("A").unwrap();
        s.repository.toggle_folder(&folder);
        advance(&s.window, 60);
        assert!(row_shown(&s.window, tag), "opening slides the tag in");
        advance(&s.window, 1000);
        assert!(row_shown(&s.window, tag));

        s.repository.toggle_folder(&folder);
        advance(&s.window, 60);
        assert!(row_shown(&s.window, tag), "kept while it slides closed");
        advance(&s.window, 1000);
        assert!(!row_shown(&s.window, tag), "removed once closed");
    }

    /// Top and bottom of the first element labelled `label`.
    fn vertical_bounds(window: &MainWindow, label: &str) -> (f32, f32) {
        let element =
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
                .next()
                .unwrap_or_else(|| panic!("no element labelled {label:?}"));
        let top = element.absolute_position().y;
        (top, top + element.size().height)
    }

    #[test]
    fn every_page_starts_its_rows_right_under_the_title() {
        let s = setup(&[(".editorconfig", "root = true\n")]);
        s.window.show().unwrap();
        s.window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        let pages = [
            (1, "PULL, PUSH & FETCH", "Rebase when pulling"),
            (2, "MERGE & REBASE", "Fast-forward merges"),
            (5, "EDITORCONFIG ([*] SECTION)", "Indent with"),
            (8, "BRANCH PROFILES", PROFILES_INTRO),
        ];
        for (page, title, first) in pages {
            s.settings.open(Some(page));
            advance(&s.window, 1000);
            let (_, title_bottom) = vertical_bounds(&s.window, title);
            let (row_top, _) = vertical_bounds(&s.window, first);
            let gap = row_top - title_bottom;
            assert!(
                (0.0..40.0).contains(&gap),
                "page {page}: {gap}px between the title and the first row"
            );
            s.settings.close();
            advance(&s.window, 1000);
        }
    }

    #[test]
    fn lists_and_text_fields_share_the_control_column() {
        let s = setup(&[(".editorconfig", "root = true\n")]);
        s.window.show().unwrap();
        s.window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        // Commit & other: a path text field and a list of choices.
        s.settings.open(Some(4));
        advance(&s.window, 1000);
        let control = |label: &str| {
            use i_slint_backend_testing::AccessibleRole;
            let element =
                i_slint_backend_testing::ElementHandle::find_by_accessible_label(&s.window, label)
                    .find(|element| {
                        matches!(
                            element.accessible_role(),
                            Some(AccessibleRole::Combobox | AccessibleRole::TextInput)
                        )
                    })
                    .unwrap_or_else(|| panic!("no control labelled {label:?}"));
            (element.absolute_position().x, element.size().width)
        };
        let (list_x, list_width) = control("Update submodules with commands");
        assert!((list_width - 220.0).abs() < 0.5, "list width {list_width}");
        let (text_x, text_width) = control("Commit message template");
        assert!(
            (text_x - list_x).abs() < 0.5,
            "text x {text_x}, list {list_x}"
        );
        assert!(
            (text_width - list_width).abs() < 0.5,
            "text width {text_width}"
        );
    }

    /// Fills the description link editor (`editor`: -1 new, else the row).
    fn edit_link(window: &MainWindow, editor: i32, fields: [&str; 4]) {
        let bridge = bridge(window);
        bridge.set_link_editor(editor);
        bridge.set_link_name(fields[0].into());
        bridge.set_link_pattern(fields[1].into());
        bridge.set_link_url(fields[2].into());
        bridge.set_link_sample(fields[3].into());
    }

    fn link_names(window: &MainWindow) -> Vec<String> {
        let links = bridge(window).get_links();
        (0..links.row_count())
            .filter_map(|index| links.row_data(index))
            .map(|row| row.name.to_string())
            .collect()
    }

    const LINK_URL: &str = "https://j.example.com/{value}";

    #[test]
    fn saved_links_load_with_the_repository() {
        let s = setup(&[(
            ".gitconfig",
            "[cherrygit-link \"JIRA\"]\n\tpattern = \"[A-Z]+-[0-9]+\"\n\turl = \"https://j.example.com/{value}\"\n[cherrygit-link \"Bad\"]\n\tpattern = \"(\"\n\turl = \"https://j.example.com/{value}\"\n",
        )]);
        assert_eq!(link_names(&s.window), ["JIRA", "Bad"]);
        let bad = bridge(&s.window).get_links().row_data(1).unwrap();
        assert_eq!(bad.problem, DescriptionLinkProblemData::InvalidPattern);
        assert_eq!(s.repository.description_links().links().len(), 2);
        assert_eq!(
            s.repository.description_links().find_links("see AB-1")[0].url,
            "https://j.example.com/AB-1"
        );
    }

    #[test]
    fn the_editor_checks_the_rule_and_previews_links() {
        let s = setup(&[(".editorconfig", "root = true\n")]);
        let bridge = bridge(&s.window);
        edit_link(&s.window, -1, ["", "", "", ""]);
        s.settings.link_edited();
        assert_eq!(
            bridge.get_link_problem(),
            DescriptionLinkProblemData::EmptyName
        );
        edit_link(
            &s.window,
            -1,
            ["JIRA", "[A-Z]+-[0-9]+", "https://j.example.com/", ""],
        );
        s.settings.link_edited();
        assert_eq!(
            bridge.get_link_problem(),
            DescriptionLinkProblemData::MissingPlaceholder
        );
        edit_link(
            &s.window,
            -1,
            ["JIRA", "[A-Z]+-[0-9]+", LINK_URL, "Fix AB-1, CD-22"],
        );
        s.settings.link_edited();
        assert_eq!(bridge.get_link_problem(), DescriptionLinkProblemData::None);
        let preview = bridge.get_link_preview();
        assert_eq!(preview.row_count(), 2);
        let first = preview.row_data(0).unwrap();
        assert_eq!(first.text, "AB-1");
        assert_eq!(first.url, "https://j.example.com/AB-1");
    }

    #[test]
    fn links_are_added_edited_moved_and_removed() {
        let s = setup(&[(".editorconfig", "root = true\n")]);
        let bridge = bridge(&s.window);
        edit_link(&s.window, -1, ["JIRA", "[A-Z]+-[0-9]+", LINK_URL, ""]);
        s.settings.link_saved();
        assert_eq!(bridge.get_link_editor(), -2);
        assert_eq!(link_names(&s.window), ["JIRA"]);
        let text = s.files.text(".gitconfig").unwrap();
        assert!(text.contains("[cherrygit-link \"JIRA\"]"), "{text}");
        assert_eq!(s.repository.description_links().links().len(), 1);

        edit_link(&s.window, -1, ["Issue", "#([0-9]+)", LINK_URL, ""]);
        s.settings.link_saved();
        assert_eq!(link_names(&s.window), ["JIRA", "Issue"]);

        edit_link(&s.window, 0, ["Jira", "[A-Z]+-[0-9]+", LINK_URL, ""]);
        s.settings.link_saved();
        assert_eq!(link_names(&s.window), ["Jira", "Issue"]);

        s.settings.link_moved(1, 0);
        assert_eq!(link_names(&s.window), ["Issue", "Jira"]);
        s.settings.link_removed(0);
        assert_eq!(link_names(&s.window), ["Jira"]);
        assert!(!s.files.text(".gitconfig").unwrap().contains("Issue"));
        assert!(!bridge.get_busy());
    }

    #[test]
    fn rejected_links_keep_the_editor_open_with_the_problem() {
        let s = setup(&[(".editorconfig", "root = true\n")]);
        let bridge = bridge(&s.window);
        edit_link(&s.window, -1, ["JIRA", "[A-Z]+", LINK_URL, ""]);
        s.settings.link_saved();
        edit_link(&s.window, -1, ["jira", "[0-9]+", LINK_URL, ""]);
        s.settings.link_saved();
        assert_eq!(bridge.get_link_editor(), -1);
        assert_eq!(
            bridge.get_link_problem(),
            DescriptionLinkProblemData::DuplicateName
        );
        assert_eq!(link_names(&s.window), ["JIRA"]);
        // A closed editor saves nothing.
        bridge.set_link_editor(-2);
        s.settings.link_saved();
        assert_eq!(link_names(&s.window), ["JIRA"]);
    }

    #[test]
    fn links_need_repository_settings() {
        let s = setup(&[]);
        edit_link(&s.window, -1, ["JIRA", "[A-Z]+", LINK_URL, ""]);
        s.settings.link_saved();
        assert!(s.files.text(".gitconfig").is_none());
        assert_eq!(bridge(&s.window).get_link_editor(), -1);
        assert!(link_names(&s.window).is_empty());
    }

    const PROFILES_INTRO: &str = "Mark important branches: the profile of the checked-out branch is shown above the main view, and it can ask for confirmation before the branch is pushed. Cherry Git saves the profiles in .gitconfig and stages it; commit it to share them with everyone.";

    fn profile_branches(window: &MainWindow) -> Vec<String> {
        bridge(window)
            .get_profile_branches()
            .iter()
            .map(|item| item.label.to_string())
            .collect()
    }

    fn profile_rows(window: &MainWindow) -> Vec<(String, String, bool, bool)> {
        bridge(window)
            .get_profiles()
            .iter()
            .map(|row| {
                (
                    row.branch.to_string(),
                    row.badge.name.to_string(),
                    row.confirm_push,
                    row.branch_missing,
                )
            })
            .collect()
    }

    /// Opens the editor and fills it in for the branch `branch`.
    fn edit_profile(
        window: &MainWindow,
        settings: &RepoSettingsController,
        branch: &str,
        color: &str,
    ) {
        settings.profile_editor_requested();
        let bridge = bridge(window);
        let index = profile_branches(window)
            .iter()
            .position(|name| name == branch)
            .and_then(|index| i32::try_from(index).ok())
            .unwrap_or(-1);
        bridge.set_profile_branch(index);
        bridge.set_profile_name("Production".into());
        bridge.set_profile_subject("Deploys on push".into());
        bridge.set_profile_color(color.into());
        bridge.set_profile_icon(2);
        bridge.set_profile_confirm_push(true);
        settings.profile_edited();
    }

    #[test]
    fn the_profile_editor_opens_reset_with_branches_without_a_profile() {
        let s = setup(&[(
            ".gitconfig",
            "[cherrygit-profile \"release/2.4\"]\n\tname = \"Release\"\n\tcolor = \"#1976d2\"\n",
        )]);
        s.settings.profile_editor_requested();
        let bridge = bridge(&s.window);
        assert!(bridge.get_profile_editor_open());
        assert_eq!(
            profile_branches(&s.window),
            ["feature/agent-panel", "fix/rebase-conflict", "main"]
        );
        assert_eq!(bridge.get_profile_branch(), 0);
        assert_eq!(bridge.get_profile_name(), "");
        assert_eq!(bridge.get_profile_color(), PROFILE_SWATCHES[0]);
        assert_eq!(
            bridge.get_profile_swatches().row_count(),
            PROFILE_SWATCHES.len()
        );
        assert!(!bridge.get_profile_confirm_push());
        assert_eq!(bridge.get_profile_problem(), ProfileProblemData::EmptyName);
        // The preview shows the branch name until a name is typed.
        assert_eq!(bridge.get_profile_preview().name, "feature/agent-panel");
    }

    #[test]
    fn profile_problems_show_in_the_editor() {
        let s = setup(&[(".editorconfig", "root = true\n")]);
        edit_profile(&s.window, &s.settings, "main", "red");
        let bridge = bridge(&s.window);
        assert_eq!(
            bridge.get_profile_problem(),
            ProfileProblemData::InvalidColor
        );
        bridge.set_profile_branch(-1);
        s.settings.profile_edited();
        assert_eq!(
            bridge.get_profile_problem(),
            ProfileProblemData::EmptyBranch
        );

        // Adding anyway is rejected and keeps the editor open.
        bridge.set_profile_branch(0);
        s.settings.profile_added();
        assert!(bridge.get_profile_editor_open());
        assert_eq!(
            bridge.get_profile_problem(),
            ProfileProblemData::InvalidColor
        );
        assert!(profile_rows(&s.window).is_empty());
        assert!(!bridge.get_busy());
    }

    #[test]
    fn profiles_are_added_shown_for_the_checked_out_branch_and_deleted() {
        let s = setup(&[(".editorconfig", "root = true\n")]);
        let profiles = s.window.global::<ProfileBridge>();
        assert!(!profiles.get_banner_shown());

        edit_profile(&s.window, &s.settings, "main", "#FBC02D");
        let bridge = bridge(&s.window);
        assert_eq!(bridge.get_profile_problem(), ProfileProblemData::None);
        let preview = bridge.get_profile_preview();
        assert_eq!(preview.name, "Production");
        assert_eq!(preview.icon, 2);
        assert_eq!(
            preview.background,
            slint::Color::from_rgb_u8(0xfb, 0xc0, 0x2d)
        );

        s.settings.profile_added();
        assert!(!bridge.get_profile_editor_open());
        assert_eq!(
            profile_rows(&s.window),
            [("main".to_owned(), "Production".to_owned(), true, false)]
        );
        let text = s.files.text(".gitconfig").unwrap();
        assert!(text.contains("[cherrygit-profile \"main\"]"), "{text}");
        assert!(text.contains("confirm-push = true"), "{text}");
        assert!(!profile_branches(&s.window).contains(&"main".to_owned()));

        // "main" is checked out: its profile is shown and looked up.
        assert!(profiles.get_banner_shown());
        assert_eq!(profiles.get_banner().name, "Production");
        assert_eq!(profiles.get_banner().subject, "Deploys on push");
        let profile = s.settings.profile_for("main").expect("profile");
        assert!(profile.confirm_push());
        assert!(s.settings.profile_for("release/2.4").is_none());

        s.settings.profile_removed("main");
        assert!(profile_rows(&s.window).is_empty());
        assert!(!profiles.get_banner_shown());
        assert!(s.settings.profile_for("main").is_none());
        assert!(
            !s.files
                .text(".gitconfig")
                .unwrap()
                .contains("cherrygit-profile")
        );
    }

    #[test]
    fn profiles_of_other_or_missing_branches_show_no_banner() {
        let s = setup(&[(
            ".gitconfig",
            "[cherrygit-profile \"gone\"]\n\tname = \"Old\"\n\tcolor = \"#000000\"\n\
             [cherrygit-profile \"release/2.4\"]\n\tname = \"Release\"\n\tcolor = \"#ffffff\"\n",
        )]);
        assert_eq!(
            profile_rows(&s.window),
            [
                ("gone".to_owned(), "Old".to_owned(), false, true),
                ("release/2.4".to_owned(), "Release".to_owned(), false, false),
            ]
        );
        assert!(!s.window.global::<ProfileBridge>().get_banner_shown());
    }

    #[test]
    fn the_banner_slides_in_above_the_history_and_leaves_once_closed() {
        let s = setup(&[(
            ".gitconfig",
            "[cherrygit-profile \"main\"]\n\tname = \"Production\"\n\tcolor = \"#d32f2f\"\n\
             \tsubject = \"Live\"\n",
        )]);
        s.window.show().unwrap();
        s.window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        let label = "Branch profile: Production. Live";
        advance(&s.window, 60);
        assert!(row_shown(&s.window, label), "opening slides the banner in");
        advance(&s.window, 1000);
        let (_, banner_bottom) = vertical_bounds(&s.window, label);
        let (header_top, _) = vertical_bounds(&s.window, "DESCRIPTION");
        assert!(
            banner_bottom <= header_top,
            "banner above the history header"
        );

        s.settings.profile_removed("main");
        advance(&s.window, 60);
        assert!(row_shown(&s.window, label), "kept while it slides closed");
        advance(&s.window, 1000);
        assert!(!row_shown(&s.window, label), "removed once closed");
    }
}
