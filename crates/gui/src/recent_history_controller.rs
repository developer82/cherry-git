//! The Settings dialog's History page: the recent repositories, with their
//! icons and last commit dates, which the user pins, reorders, and removes.
//!
//! Thread ownership: the [`RecentHistoryController`] lives on the UI thread
//! and is only used from Slint callbacks and futures run with the injected
//! local spawner. Reading the repositories and saving the list run on the
//! repository worker (the same thread that records opened repositories, so
//! saves never interleave); results come back as futures, so no lock is
//! held across work or UI updates. The list itself is owned by the
//! [`RepositoryController`], which also shows it in the repository menu and
//! on the Welcome screen.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use cherry_git_application::{
    ApplicationError, LoadRecentRepositoryDetails, ManageRecentRepositories, RecentChange,
};
use cherry_git_domain::RecentRepositories;
use slint::{ComponentHandle, Image};

use crate::avatar_loader::photo_image;
use crate::bindings::apply_recent_history;
use crate::operation_controller::Confirmations;
use crate::presenters::{HistoryDetails, RecentHistoryInput, present_recent_history};
use crate::repository_controller::{Clock, LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::toast_controller::ToastController;
use crate::ui::{MainWindow, RecentHistoryBridge};
use crate::view_models::{ConfirmKind, ToastIcon, ToastMessage, ToastViewModel};

/// Application use cases for the History page. They block on git and file
/// I/O, so they only run on the repository worker.
#[derive(Clone)]
pub struct RecentHistoryServices {
    /// Pins, reorders, and removes recent repositories.
    pub manage: ManageRecentRepositories,
    /// Reads each recent repository's icon and last commit time.
    pub load_details: LoadRecentRepositoryDetails,
}

#[derive(Default)]
struct State {
    /// Details read so far, by repository.
    details: HashMap<PathBuf, HistoryDetails>,
    icons: HashMap<PathBuf, Image>,
    loading: bool,
    busy: bool,
    /// Newest details read; older results are ignored.
    generation: u64,
}

/// UI-thread handle for the History page; see the module documentation.
pub(crate) struct RecentHistoryController {
    window: slint::Weak<MainWindow>,
    services: RecentHistoryServices,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    clock: Clock,
    repository: Rc<RepositoryController>,
    toasts: Rc<ToastController>,
    confirmations: Rc<Confirmations>,
    state: RefCell<State>,
}

/// Construction parameters for [`RecentHistoryController`].
pub(crate) struct RecentHistoryParts {
    pub window: slint::Weak<MainWindow>,
    pub services: RecentHistoryServices,
    pub worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
    pub clock: Clock,
    pub repository: Rc<RepositoryController>,
    pub toasts: Rc<ToastController>,
    pub confirmations: Rc<Confirmations>,
}

impl RecentHistoryController {
    pub(crate) fn new(parts: RecentHistoryParts) -> Rc<Self> {
        Rc::new(Self {
            window: parts.window,
            services: parts.services,
            worker: parts.worker,
            spawn: parts.spawn,
            clock: parts.clock,
            repository: parts.repository,
            toasts: parts.toasts,
            confirmations: parts.confirmations,
            state: RefCell::default(),
        })
    }

    /// The page was shown: shows the list at once, then reads every
    /// repository's icon and last commit time again.
    pub(crate) fn shown(self: &Rc<Self>) {
        let recent = self.repository.recent();
        let generation = {
            let mut state = self.state.borrow_mut();
            state.generation += 1;
            state.loading = !recent.is_empty();
            state.generation
        };
        self.render();
        if recent.is_empty() {
            return;
        }
        let query = self.services.load_details.clone();
        let result = self.worker.run(move || query.execute(&recent));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(details) = result.await else {
                return;
            };
            {
                let mut state = this.state.borrow_mut();
                if state.generation != generation {
                    return;
                }
                state.loading = false;
                state.details.clear();
                state.icons.clear();
                for item in details {
                    if let Some(icon) = &item.icon {
                        state.icons.insert(item.path.clone(), photo_image(icon));
                    }
                    state.details.insert(
                        item.path,
                        HistoryDetails {
                            available: item.available,
                            last_commit: item.last_commit,
                        },
                    );
                }
            }
            this.render();
        }));
    }

    /// Pins the repository shown as `path`, or unpins it.
    pub(crate) fn toggle_pin(self: &Rc<Self>, path: &str) {
        let recent = self.repository.recent();
        let Some(root) = find(&recent, path) else {
            self.render();
            return;
        };
        let change = if recent.is_pinned(&root) {
            RecentChange::Unpin(root)
        } else {
            RecentChange::Pin(root)
        };
        self.change(change);
    }

    /// Moves the pinned repository at `from` to `to`.
    pub(crate) fn move_pinned(self: &Rc<Self>, from: usize, to: usize) {
        self.change(RecentChange::MovePinned { from, to });
    }

    /// Removes the repository shown as `path` from the list.
    pub(crate) fn remove(self: &Rc<Self>, path: &str) {
        match find(&self.repository.recent(), path) {
            Some(root) => self.change(RecentChange::Remove(root)),
            None => self.render(),
        }
    }

    /// Asks to clear the unpinned repositories, then clears them.
    pub(crate) fn clear(self: &Rc<Self>) {
        let recent = self.repository.recent();
        let count = recent.len() - recent.pinned_count();
        if count == 0 {
            return;
        }
        let this = Rc::clone(self);
        self.confirmations.ask(
            ConfirmKind::ClearRecentHistory { count },
            Box::new(move || this.change(RecentChange::ClearUnpinned)),
        );
    }

    /// The recent repositories changed elsewhere (a repository was opened):
    /// shows them.
    pub(crate) fn recent_changed(&self) {
        self.render();
    }

    /// Saves `change` in the background, then shows the new list here, in
    /// the repository menu, and on the Welcome screen.
    fn change(self: &Rc<Self>, change: RecentChange) {
        if self.state.borrow().busy {
            // Shows the row that was collapsing for it again.
            self.render();
            return;
        }
        self.state.borrow_mut().busy = true;
        self.render();
        let manage = self.services.manage.clone();
        let result = self.worker.run(move || manage.execute(change));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else {
                return;
            };
            this.state.borrow_mut().busy = false;
            match result {
                Ok(recent) => this.repository.set_recent(recent),
                Err(error) => this.failed(&error),
            }
            this.render();
        }));
    }

    fn failed(&self, error: &ApplicationError) {
        tracing::warn!(
            error = error as &dyn std::error::Error,
            "could not change the recent repositories"
        );
        self.toasts.show(
            ToastViewModel::new(ToastMessage::HistoryChangeFailed, "", ToastIcon::Error)
                .dismissable(),
            None,
        );
    }

    fn render(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let recent = self.repository.recent();
        let current = self.repository.repository_root();
        let state = self.state.borrow();
        let view = present_recent_history(&RecentHistoryInput {
            recent: &recent,
            details: &state.details,
            current: current.as_deref(),
            loading: state.loading,
            busy: state.busy,
            now: (self.clock)(),
        });
        let icons: HashMap<String, Image> = recent
            .iter()
            .filter_map(|path| {
                state
                    .icons
                    .get(path)
                    .map(|icon| (path.display().to_string(), icon.clone()))
            })
            .collect();
        drop(state);
        apply_recent_history(&window, &view, &|path| icons.get(path).cloned());
    }
}

/// The repository of `recent` shown as `path`.
fn find(recent: &RecentRepositories, path: &str) -> Option<PathBuf> {
    recent
        .iter()
        .find(|root| root.display().to_string() == path)
        .map(std::path::Path::to_owned)
}

/// Connects the History page and the repository menu's Manage History…:
/// `open_history` opens the Settings dialog on the page.
pub(crate) fn wire_recent_history(
    window: &MainWindow,
    history: &Rc<RecentHistoryController>,
    controller: &RepositoryController,
    open_history: impl Fn() + 'static,
) {
    let bridge = window.global::<RecentHistoryBridge>();
    bridge.on_manage_requested(open_history);
    let shown = Rc::clone(history);
    bridge.on_shown(move || shown.shown());
    let pin = Rc::clone(history);
    bridge.on_pin_toggled(move |path| pin.toggle_pin(&path));
    let moved = Rc::clone(history);
    bridge.on_pinned_moved(move |from, to| {
        if let (Ok(from), Ok(to)) = (usize::try_from(from), usize::try_from(to)) {
            moved.move_pinned(from, to);
        }
    });
    let remove = Rc::clone(history);
    bridge.on_removed(move |path| remove.remove(&path));
    let clear = Rc::clone(history);
    bridge.on_clear_requested(move || clear.clear());
    let opened = Rc::downgrade(history);
    controller.add_opened_listener(Box::new(move || {
        if let Some(history) = opened.upgrade() {
            history.recent_changed();
        }
    }));
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;
    use std::sync::Arc;
    use std::time::{Duration, UNIX_EPOCH};

    use cherry_git_application::{
        IconImageError, IconImages, LoadRepositoryIcon, RecentRepositoriesStore,
        RecentRepositoriesStoreError, RepositoryFileError, RepositoryFiles, SourceImage,
    };
    use cherry_git_domain::{AvatarPhoto, CropRect};
    use slint::Model;

    use super::*;
    use crate::presenters::fixtures::fixture_snapshot;
    use crate::repository_controller::tests::{
        FakePicker, FixtureGit, MemoryRecent, NoFiles, controller, immediate_spawner,
    };
    use crate::ui::{ConfirmKind as SlintConfirmKind, RecentHistoryRowData};

    /// Every repository has an icon file.
    pub(crate) struct IconFiles;

    impl RepositoryFiles for IconFiles {
        fn read_text(
            &self,
            root: &Path,
            relative: &str,
        ) -> Result<Option<String>, RepositoryFileError> {
            NoFiles.read_text(root, relative)
        }
        fn write_text(
            &self,
            root: &Path,
            relative: &str,
            text: &str,
        ) -> Result<(), RepositoryFileError> {
            NoFiles.write_text(root, relative, text)
        }
        fn read_bytes(&self, _: &Path, _: &str) -> Result<Option<Vec<u8>>, RepositoryFileError> {
            Ok(Some(b"png".to_vec()))
        }
        fn write_bytes(
            &self,
            root: &Path,
            relative: &str,
            bytes: &[u8],
        ) -> Result<(), RepositoryFileError> {
            NoFiles.write_bytes(root, relative, bytes)
        }
        fn find_root_file(
            &self,
            root: &Path,
            names: &[&str],
        ) -> Result<Option<String>, RepositoryFileError> {
            NoFiles.find_root_file(root, names)
        }
        fn remove(&self, root: &Path, relative: &str) -> Result<(), RepositoryFileError> {
            NoFiles.remove(root, relative)
        }
    }

    /// Decodes any icon file to a one-pixel photo.
    pub(crate) struct Pixels;

    impl IconImages for Pixels {
        fn load_source(&self, _: &Path) -> Result<SourceImage, IconImageError> {
            Err(IconImageError::Unreadable)
        }
        fn render_icon(&self, _: &Path, _: CropRect) -> Result<Vec<u8>, IconImageError> {
            Err(IconImageError::Unreadable)
        }
        fn decode_icon(&self, _: &[u8]) -> Result<AvatarPhoto, IconImageError> {
            Ok(AvatarPhoto::new(1, 1, vec![1, 2, 3, 4]).unwrap())
        }
    }

    /// A store whose saves fail.
    struct BrokenStore(RecentRepositories);

    impl RecentRepositoriesStore for BrokenStore {
        fn load(&self) -> Result<RecentRepositories, RecentRepositoriesStoreError> {
            Ok(self.0.clone())
        }
        fn save(&self, _: &RecentRepositories) -> Result<(), RecentRepositoriesStoreError> {
            Err("disk full".into())
        }
    }

    struct Setup {
        window: MainWindow,
        repository: Rc<RepositoryController>,
        history: Rc<RecentHistoryController>,
        confirmations: Rc<Confirmations>,
        managed: Rc<std::cell::Cell<u32>>,
    }

    impl Setup {
        fn bridge(&self) -> RecentHistoryBridge<'_> {
            self.window.global::<RecentHistoryBridge>()
        }

        fn pinned(&self) -> Vec<RecentHistoryRowData> {
            self.bridge().get_pinned().iter().collect()
        }

        fn recent(&self) -> Vec<RecentHistoryRowData> {
            self.bridge().get_recent().iter().collect()
        }

        fn paths(rows: &[RecentHistoryRowData]) -> Vec<String> {
            rows.iter().map(|row| row.path.to_string()).collect()
        }

        fn menu(&self) -> Vec<(String, bool)> {
            self.window
                .get_sidebar()
                .recent
                .iter()
                .map(|item| (item.path.to_string(), item.pinned))
                .collect()
        }

        fn toasts(&self) -> Vec<crate::ui::ToastData> {
            self.window.get_toasts().iter().collect()
        }
    }

    fn root() -> String {
        fixture_snapshot().root.display().to_string()
    }

    fn other() -> String {
        Path::new("/other").display().to_string()
    }

    fn third() -> String {
        Path::new("/third").display().to_string()
    }

    fn list() -> RecentRepositories {
        RecentRepositories::from_paths([
            fixture_snapshot().root,
            PathBuf::from("/other"),
            PathBuf::from("/third"),
        ])
    }

    fn setup_with(store: Arc<dyn RecentRepositoriesStore>, recent: RecentRepositories) -> Setup {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let repository = controller(&window, Rc::new(FakePicker::default()), recent);
        let confirmations = Confirmations::new(window.as_weak());
        let history = RecentHistoryController::new(RecentHistoryParts {
            window: window.as_weak(),
            services: RecentHistoryServices {
                manage: ManageRecentRepositories::new(store),
                load_details: LoadRecentRepositoryDetails::new(
                    Arc::new(FixtureGit::default()),
                    LoadRepositoryIcon::new(Arc::new(IconFiles), Arc::new(Pixels)),
                ),
            },
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
            clock: Rc::new(|| UNIX_EPOCH + Duration::from_secs(1_000 + 2 * 86_400)),
            repository: Rc::clone(&repository),
            toasts: ToastController::new(&window),
            confirmations: Rc::clone(&confirmations),
        });
        let managed = Rc::new(std::cell::Cell::new(0));
        let count = Rc::clone(&managed);
        wire_recent_history(&window, &history, &repository, move || {
            count.set(count.get() + 1);
        });
        repository.start(false);
        Setup {
            window,
            repository,
            history,
            confirmations,
            managed,
        }
    }

    fn setup() -> Setup {
        setup_with(Arc::new(MemoryRecent::with(list())), list())
    }

    #[test]
    fn shown_page_lists_the_repositories_with_their_details() {
        let setup = setup();
        setup.bridge().invoke_shown();
        assert!(setup.pinned().is_empty());
        let recent = setup.recent();
        assert_eq!(Setup::paths(&recent), [root(), other(), third()]);
        let fixture = &recent[0];
        assert_eq!(fixture.name, "orbit-api");
        assert!(fixture.checked && fixture.available);
        assert!(fixture.has_icon);
        assert!(fixture.has_age);
        assert_eq!(fixture.age_count, 2);
        let gone = &recent[1];
        assert!(gone.checked && !gone.available);
        assert!(!gone.has_icon && !gone.has_age);
        assert!(!setup.bridge().get_loading());
        assert!(!setup.bridge().get_busy());
    }

    #[test]
    fn manage_history_asks_to_open_the_page() {
        let setup = setup();
        setup.bridge().invoke_manage_requested();
        assert_eq!(setup.managed.get(), 1);
    }

    #[test]
    fn pinning_moves_the_repository_to_the_top_everywhere() {
        let setup = setup();
        setup.bridge().invoke_shown();
        setup.bridge().set_leaving(other().into());
        setup.bridge().invoke_pin_toggled(other().into());
        assert_eq!(Setup::paths(&setup.pinned()), [other()]);
        assert_eq!(Setup::paths(&setup.recent()), [root(), third()]);
        assert_eq!(
            setup.menu(),
            [(other(), true), (root(), false), (third(), false)]
        );
        assert_eq!(setup.bridge().get_leaving(), "");
        // Its details are kept.
        assert!(setup.pinned()[0].checked);

        setup.bridge().invoke_pin_toggled(other().into());
        assert!(setup.pinned().is_empty());
        assert_eq!(Setup::paths(&setup.recent()), [other(), root(), third()]);
    }

    #[test]
    fn pinned_repositories_are_reordered_by_position() {
        let setup = setup();
        setup.bridge().invoke_pin_toggled(third().into());
        setup.bridge().invoke_pin_toggled(other().into());
        assert_eq!(Setup::paths(&setup.pinned()), [third(), other()]);
        setup.bridge().invoke_pinned_moved(1, 0);
        assert_eq!(Setup::paths(&setup.pinned()), [other(), third()]);
        assert_eq!(setup.repository.recent().get(0), Some(Path::new("/other")));
        // A negative position is ignored.
        setup.bridge().invoke_pinned_moved(-1, 0);
        assert_eq!(Setup::paths(&setup.pinned()), [other(), third()]);
    }

    #[test]
    fn removing_drops_the_repository_from_the_menu_too() {
        let setup = setup();
        setup.bridge().invoke_removed(other().into());
        assert_eq!(Setup::paths(&setup.recent()), [root(), third()]);
        assert_eq!(setup.menu(), [(root(), false), (third(), false)]);
    }

    #[test]
    fn an_unknown_repository_changes_nothing_and_restores_the_row() {
        let setup = setup();
        setup.bridge().set_leaving("/nowhere".into());
        setup.bridge().invoke_removed("/nowhere".into());
        setup.bridge().set_leaving("/nowhere".into());
        setup.bridge().invoke_pin_toggled("/nowhere".into());
        assert_eq!(setup.bridge().get_leaving(), "");
        assert_eq!(setup.repository.recent(), list());
        assert!(setup.toasts().is_empty());
    }

    #[test]
    fn clearing_asks_first_and_keeps_the_pinned_repositories() {
        let setup = setup();
        setup.bridge().invoke_pin_toggled(third().into());
        setup.bridge().invoke_clear_requested();
        assert!(setup.window.get_confirm_open());
        let confirm = setup.window.get_confirm();
        assert_eq!(confirm.kind, SlintConfirmKind::ClearRecentHistory);
        assert_eq!(confirm.arg, "2");
        assert_eq!(setup.repository.recent().len(), 3, "nothing cleared yet");

        setup.confirmations.accept(false);
        assert!(!setup.window.get_confirm_open());
        assert_eq!(Setup::paths(&setup.pinned()), [third()]);
        assert!(setup.recent().is_empty());
        assert_eq!(setup.menu(), [(third(), true)]);
    }

    #[test]
    fn cancelling_the_confirmation_clears_nothing() {
        let setup = setup();
        setup.bridge().invoke_clear_requested();
        setup.confirmations.cancel();
        assert_eq!(setup.repository.recent(), list());
    }

    #[test]
    fn clearing_without_unpinned_repositories_asks_nothing() {
        let setup = setup_with(
            Arc::new(MemoryRecent::default()),
            RecentRepositories::default(),
        );
        setup.bridge().invoke_shown();
        assert!(!setup.bridge().get_loading());
        setup.history.clear();
        assert!(!setup.window.get_confirm_open());
    }

    #[test]
    fn a_failed_save_keeps_the_list_and_says_so() {
        let setup = setup_with(Arc::new(BrokenStore(list())), list());
        setup.bridge().set_leaving(other().into());
        setup.bridge().invoke_removed(other().into());
        assert_eq!(setup.repository.recent(), list());
        assert_eq!(Setup::paths(&setup.recent()), [root(), other(), third()]);
        assert_eq!(setup.bridge().get_leaving(), "");
        assert!(!setup.bridge().get_busy());
        let toasts = setup.toasts();
        assert_eq!(toasts.len(), 1);
        assert_eq!(
            toasts[0].message,
            crate::ui::ToastMessage::HistoryChangeFailed
        );
    }

    #[test]
    fn opening_a_repository_updates_the_page() {
        let setup = setup_with(
            Arc::new(MemoryRecent::default()),
            RecentRepositories::default(),
        );
        setup.bridge().invoke_shown();
        assert!(setup.recent().is_empty());
        setup.repository.open(fixture_snapshot().root);
        let recent = setup.recent();
        assert_eq!(Setup::paths(&recent), [root()]);
        assert!(recent[0].current);
        // Not read yet: shown when the page is shown again.
        assert!(!recent[0].checked);
    }
}
