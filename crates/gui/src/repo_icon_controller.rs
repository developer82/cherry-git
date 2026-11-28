//! The repository icon: shown in the sidebar and on the settings page,
//! chosen with the OS file chooser, and framed in the icon editor.
//!
//! Thread ownership: the [`RepoIconController`] lives on the UI thread and
//! is only used from Slint callbacks and futures run with the injected
//! local spawner. Decoding, the file system, and git run on the repository
//! worker thread; results come back as futures, so no lock is held across
//! work or UI updates. The icon is read again every time the repository
//! (re)loads, so a deleted or replaced file shows up after a refresh.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use cherry_git_application::{
    ApplicationError, ImageFilePicker, LoadRepositoryIcon, PrepareIconSource, RemoveRepositoryIcon,
    SetRepositoryIcon, SourceImage,
};
use cherry_git_domain::{IconFraming, repository_display_name};
use slint::{ComponentHandle, Image};

use crate::avatar_loader::photo_image;
use crate::bindings::{
    apply_icon_editor_source, apply_icon_editor_view, apply_repo_icon, close_icon_editor,
};
use crate::presenters::sidebar::repo_initials;
use crate::presenters::{present_icon_editor, zoom_after_wheel};
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::toast_controller::ToastController;
use crate::ui::{MainWindow, RepoIconBridge};
use crate::view_models::{ToastIcon, ToastMessage, ToastViewModel};

/// Application use cases for the repository icon. They block on decoding,
/// the file system, and git, so they only run on the worker thread.
#[derive(Clone)]
pub struct RepoIconServices {
    /// Reads the saved icon.
    pub load: LoadRepositoryIcon,
    /// Decodes a picked image.
    pub prepare: PrepareIconSource,
    /// Saves and stages a framed icon.
    pub set: SetRepositoryIcon,
    /// Deletes the icon and stages the deletion.
    pub remove: RemoveRepositoryIcon,
}

/// The picked image being framed.
struct Editor {
    source: PathBuf,
    framing: IconFraming,
}

#[derive(Default)]
struct State {
    /// The repository the icon belongs to.
    root: Option<PathBuf>,
    icon: Option<Image>,
    busy: bool,
    editor: Option<Editor>,
}

/// UI-thread handle for the repository icon; see the module documentation.
pub(crate) struct RepoIconController {
    window: slint::Weak<MainWindow>,
    services: RepoIconServices,
    picker: Rc<dyn ImageFilePicker>,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    repository: Rc<RepositoryController>,
    toasts: Rc<ToastController>,
    state: RefCell<State>,
}

/// Construction parameters for [`RepoIconController`].
pub(crate) struct RepoIconParts {
    pub window: slint::Weak<MainWindow>,
    pub services: RepoIconServices,
    pub picker: Rc<dyn ImageFilePicker>,
    pub worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
    pub repository: Rc<RepositoryController>,
    pub toasts: Rc<ToastController>,
}

impl RepoIconController {
    pub(crate) fn new(parts: RepoIconParts) -> Rc<Self> {
        Rc::new(Self {
            window: parts.window,
            services: parts.services,
            picker: parts.picker,
            worker: parts.worker,
            spawn: parts.spawn,
            repository: parts.repository,
            toasts: parts.toasts,
            state: RefCell::default(),
        })
    }

    /// The open repository was (re)loaded: reads its icon.
    pub(crate) fn repository_opened(self: &Rc<Self>) {
        let root = self.repository.repository_root();
        let changed = self.state.borrow().root != root;
        if changed {
            {
                let mut state = self.state.borrow_mut();
                state.root.clone_from(&root);
                state.icon = None;
                state.busy = false;
            }
            self.close_editor();
        }
        self.show();
        let Some(root) = root else {
            return;
        };
        let load = self.services.load.clone();
        let job_root = root.clone();
        let result = self.worker.run(move || load.execute(&job_root));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else {
                return;
            };
            if this.state.borrow().root.as_ref() != Some(&root) {
                return;
            }
            let icon = match result {
                Ok(icon) => icon.as_ref().map(photo_image),
                Err(error) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not read the repository icon"
                    );
                    None
                }
            };
            this.state.borrow_mut().icon = icon;
            this.show();
        }));
    }

    fn show(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let state = self.state.borrow();
        let initials = state
            .root
            .as_deref()
            .map(|root| repo_initials(&repository_display_name(root)))
            .unwrap_or_default();
        apply_repo_icon(&window, state.icon.as_ref(), &initials, state.busy);
    }

    fn set_busy(&self, busy: bool) {
        self.state.borrow_mut().busy = busy;
        self.show();
    }

    fn toast(&self, message: ToastMessage, icon: ToastIcon) {
        self.toasts
            .show(ToastViewModel::new(message, "", icon).dismissable(), None);
    }

    /// Whether a job started for `root` still applies.
    fn is_current(&self, root: &Path) -> bool {
        self.state.borrow().root.as_deref() == Some(root)
    }

    // ── Choosing ────────────────────────────────────────────────────────

    /// Asks for an image and opens it in the editor.
    pub(crate) fn choose(self: &Rc<Self>) {
        let Some(root) = self.state.borrow().root.clone() else {
            return;
        };
        if self.state.borrow().busy {
            return;
        }
        let picked = self.picker.pick_image(Some(&root));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            if let Some(path) = picked.await {
                this.prepare(root, path);
            }
        }));
    }

    fn prepare(self: &Rc<Self>, root: PathBuf, path: PathBuf) {
        self.set_busy(true);
        let prepare = self.services.prepare.clone();
        let job_path = path.clone();
        let result = self.worker.run(move || prepare.execute(&job_path));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await;
            if !this.is_current(&root) {
                return;
            }
            this.set_busy(false);
            match result {
                Some(Ok(source)) => this.open_editor(path, &source),
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "picked image could not be read"
                    );
                    this.toast(ToastMessage::RepoIconUnreadable, ToastIcon::Error);
                }
                None => tracing::warn!("picked image was not read"),
            }
        }));
    }

    fn open_editor(&self, path: PathBuf, source: &SourceImage) {
        let Some(framing) = IconFraming::new(source.width, source.height) else {
            self.toast(ToastMessage::RepoIconUnreadable, ToastIcon::Error);
            return;
        };
        let view = present_icon_editor(&framing);
        self.state.borrow_mut().editor = Some(Editor {
            source: path,
            framing,
        });
        if let Some(window) = self.window.upgrade() {
            apply_icon_editor_source(&window, &photo_image(&source.preview), view);
        }
    }

    // ── Framing ─────────────────────────────────────────────────────────

    /// Changes the framing with `change`; `animate` glides the image.
    fn reframe(&self, animate: bool, change: impl FnOnce(&mut IconFraming)) {
        let view = {
            let mut state = self.state.borrow_mut();
            let Some(editor) = state.editor.as_mut() else {
                return;
            };
            change(&mut editor.framing);
            present_icon_editor(&editor.framing)
        };
        if let Some(window) = self.window.upgrade() {
            apply_icon_editor_view(&window, view, animate);
        }
    }

    /// The image was dragged (or moved by a key) by `dx`, `dy` circle
    /// widths.
    pub(crate) fn pan(&self, dx: f32, dy: f32) {
        self.reframe(false, |framing| framing.pan(f64::from(dx), f64::from(dy)));
    }

    /// The slider set the zoom.
    pub(crate) fn zoom_set(&self, zoom: f32, anchor_x: f32, anchor_y: f32) {
        self.reframe(false, |framing| {
            framing.zoom_to(f64::from(zoom), f64::from(anchor_x), f64::from(anchor_y));
        });
    }

    /// The wheel, a key, or a zoom button zoomed by `steps` wheel pixels.
    pub(crate) fn zoom_by(&self, steps: f32, anchor_x: f32, anchor_y: f32) {
        self.reframe(true, |framing| {
            let zoom = zoom_after_wheel(framing.zoom(), f64::from(steps));
            framing.zoom_to(zoom, f64::from(anchor_x), f64::from(anchor_y));
        });
    }

    /// Back to the centered, unzoomed framing.
    pub(crate) fn reset(&self) {
        self.reframe(true, IconFraming::reset);
    }

    /// Closes the editor without saving.
    pub(crate) fn cancel(&self) {
        self.close_editor();
    }

    fn close_editor(&self) {
        self.state.borrow_mut().editor = None;
        if let Some(window) = self.window.upgrade() {
            close_icon_editor(&window);
        }
    }

    // ── Saving ──────────────────────────────────────────────────────────

    /// Saves the framed image as the icon and stages it.
    pub(crate) fn save(self: &Rc<Self>) {
        let (root, source, crop) = {
            let state = self.state.borrow();
            let (Some(root), Some(editor)) = (state.root.clone(), state.editor.as_ref()) else {
                return;
            };
            if state.busy {
                return;
            }
            (root, editor.source.clone(), editor.framing.crop())
        };
        let set = self.services.set.clone();
        self.change(root, move |root| set.execute(root, &source, crop), true);
    }

    /// Deletes the icon and stages the deletion.
    pub(crate) fn remove(self: &Rc<Self>) {
        let Some(root) = self.state.borrow().root.clone() else {
            return;
        };
        if self.state.borrow().busy {
            return;
        }
        let remove = self.services.remove.clone();
        self.change(root, move |root| remove.execute(root), false);
    }

    /// Runs `job` on `root`, then reloads the repository (which reads the
    /// icon again). `saving` closes the editor and announces success.
    fn change<F>(self: &Rc<Self>, root: PathBuf, job: F, saving: bool)
    where
        F: FnOnce(&Path) -> Result<(), ApplicationError> + Send + 'static,
    {
        self.set_busy(true);
        let job_root = root.clone();
        let result = self.worker.run(move || job(&job_root));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await;
            if !this.is_current(&root) {
                return;
            }
            this.set_busy(false);
            match result {
                Some(Ok(())) => {
                    if saving {
                        this.close_editor();
                        this.toast(ToastMessage::RepoIconSaved, ToastIcon::Success);
                    }
                }
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not change the repository icon"
                    );
                    this.toast(ToastMessage::RepoIconFailed, ToastIcon::Error);
                }
                None => tracing::warn!("repository icon change did not run"),
            }
            this.repository.reload();
        }));
    }
}

/// Connects the repository icon: the sidebar and settings page show it,
/// read each time a repository finishes loading; the settings page chooses
/// or removes it; the editor frames a picked image.
pub(crate) fn wire_repo_icon(
    window: &MainWindow,
    icons: &Rc<RepoIconController>,
    controller: &Rc<RepositoryController>,
) {
    let bridge = window.global::<RepoIconBridge>();
    let opened = Rc::downgrade(icons);
    controller.add_opened_listener(Box::new(move || {
        if let Some(icons) = opened.upgrade() {
            icons.repository_opened();
        }
    }));
    let choose = Rc::clone(icons);
    bridge.on_choose_requested(move || choose.choose());
    let remove = Rc::clone(icons);
    bridge.on_remove_requested(move || remove.remove());
    let pan = Rc::clone(icons);
    bridge.on_pan(move |dx, dy| pan.pan(dx, dy));
    let zoom = Rc::clone(icons);
    bridge.on_zoom_set(move |value, x, y| zoom.zoom_set(value, x, y));
    let wheel = Rc::clone(icons);
    bridge.on_zoom_by(move |steps, x, y| wheel.zoom_by(steps, x, y));
    let reset = Rc::clone(icons);
    bridge.on_reset(move || reset.reset());
    let save = Rc::clone(icons);
    bridge.on_save(move || save.save());
    let cancel = Rc::clone(icons);
    bridge.on_cancel(move || cancel.cancel());
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::{Arc, Mutex};

    use cherry_git_application::{
        ConfigEntry, GitError, IconImageError, IconImages, PickFileFuture, RepositoryConfig,
        RepositoryFileError, RepositoryFiles, ScopedEntry,
    };
    use cherry_git_domain::{CropRect, REPOSITORY_ICON_FILE_NAME, RecentRepositories};
    use slint::ComponentHandle;

    use cherry_git_domain::AvatarPhoto;

    use super::*;
    use crate::presenters::fixtures::fixture_snapshot;
    use crate::repository_controller::tests::{FakePicker, controller, immediate_spawner};
    use crate::ui::ToastData;

    #[derive(Default)]
    struct Files {
        bytes: Mutex<HashMap<String, Vec<u8>>>,
        fail: Mutex<bool>,
    }

    impl RepositoryFiles for Files {
        fn read_text(&self, _: &Path, _: &str) -> Result<Option<String>, RepositoryFileError> {
            Ok(None)
        }

        fn write_text(&self, _: &Path, relative: &str, _: &str) -> Result<(), RepositoryFileError> {
            Err(RepositoryFileError::OutsideRepository(relative.to_owned()))
        }

        fn read_bytes(
            &self,
            _: &Path,
            relative: &str,
        ) -> Result<Option<Vec<u8>>, RepositoryFileError> {
            Ok(self.bytes.lock().unwrap().get(relative).cloned())
        }

        fn write_bytes(
            &self,
            _: &Path,
            relative: &str,
            bytes: &[u8],
        ) -> Result<(), RepositoryFileError> {
            if *self.fail.lock().unwrap() {
                return Err(RepositoryFileError::OutsideRepository(relative.to_owned()));
            }
            self.bytes
                .lock()
                .unwrap()
                .insert(relative.to_owned(), bytes.to_vec());
            Ok(())
        }

        fn find_root_file(
            &self,
            _: &Path,
            _: &[&str],
        ) -> Result<Option<String>, RepositoryFileError> {
            Ok(None)
        }

        fn remove(&self, _: &Path, relative: &str) -> Result<(), RepositoryFileError> {
            if *self.fail.lock().unwrap() {
                return Err(RepositoryFileError::OutsideRepository(relative.to_owned()));
            }
            self.bytes.lock().unwrap().remove(relative);
            Ok(())
        }
    }

    /// Records staged paths.
    #[derive(Default)]
    struct Config {
        staged: Mutex<Vec<String>>,
        removed: Mutex<Vec<String>>,
    }

    impl RepositoryConfig for Config {
        fn shared_entries(&self, _: &Path) -> Result<Vec<ConfigEntry>, GitError> {
            Ok(Vec::new())
        }

        fn set_shared_value(&self, _: &Path, _: &str, _: Option<&str>) -> Result<(), GitError> {
            Ok(())
        }

        fn effective_entries(&self, _: &Path) -> Result<Vec<ScopedEntry>, GitError> {
            Ok(Vec::new())
        }

        fn is_shared_included(&self, _: &Path) -> Result<bool, GitError> {
            Ok(false)
        }

        fn include_shared(&self, _: &Path) -> Result<(), GitError> {
            Ok(())
        }

        fn remove_shared_include(&self, _: &Path) -> Result<(), GitError> {
            Ok(())
        }

        fn stage(&self, _: &Path, paths: &[&str]) -> Result<(), GitError> {
            self.staged
                .lock()
                .unwrap()
                .extend(paths.iter().map(|path| (*path).to_owned()));
            Ok(())
        }

        fn stage_removal(&self, _: &Path, paths: &[&str]) -> Result<(), GitError> {
            self.removed
                .lock()
                .unwrap()
                .extend(paths.iter().map(|path| (*path).to_owned()));
            Ok(())
        }
    }

    /// Picked files named `bad` are unreadable; others are 400 × 200.
    /// Rendered icons are the crop's debug text; any bytes but `bad`
    /// decode to a 2 × 2 icon.
    #[derive(Default)]
    struct Images {
        rendered: Mutex<Vec<CropRect>>,
    }

    fn photo(side: u32) -> AvatarPhoto {
        AvatarPhoto::new(side, side, vec![9; (side * side * 4) as usize]).unwrap()
    }

    impl IconImages for Images {
        fn load_source(&self, path: &Path) -> Result<SourceImage, IconImageError> {
            if path.ends_with("bad") {
                return Err(IconImageError::Unreadable);
            }
            Ok(SourceImage {
                width: 400,
                height: 200,
                preview: photo(4),
            })
        }

        fn render_icon(&self, _: &Path, crop: CropRect) -> Result<Vec<u8>, IconImageError> {
            self.rendered.lock().unwrap().push(crop);
            Ok(format!("{crop:?}").into_bytes())
        }

        fn decode_icon(&self, bytes: &[u8]) -> Result<AvatarPhoto, IconImageError> {
            if bytes == b"bad" {
                Err(IconImageError::Unreadable)
            } else {
                Ok(photo(2))
            }
        }
    }

    /// Answers every request with `answer`.
    #[derive(Default)]
    struct ImagePicker {
        answer: RefCell<Option<PathBuf>>,
        started_in: RefCell<Vec<Option<PathBuf>>>,
    }

    impl ImageFilePicker for ImagePicker {
        fn pick_image(&self, start_dir: Option<&Path>) -> PickFileFuture {
            self.started_in
                .borrow_mut()
                .push(start_dir.map(Path::to_owned));
            let answer = self.answer.borrow().clone();
            Box::pin(async move { answer })
        }
    }

    struct Setup {
        window: MainWindow,
        files: Arc<Files>,
        config: Arc<Config>,
        images: Arc<Images>,
        picker: Rc<ImagePicker>,
        repository: Rc<RepositoryController>,
        icons: Rc<RepoIconController>,
    }

    impl Setup {
        fn bridge(&self) -> RepoIconBridge<'_> {
            self.window.global::<RepoIconBridge>()
        }

        fn toasts(&self) -> Vec<ToastData> {
            use slint::Model;
            let toasts = self.window.get_toasts();
            (0..toasts.row_count())
                .filter_map(|row| toasts.row_data(row))
                .collect()
        }

        fn pick(&self, name: &str) {
            *self.picker.answer.borrow_mut() = Some(PathBuf::from("/pictures").join(name));
            self.icons.choose();
        }
    }

    fn setup(icon: Option<&[u8]>) -> Setup {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let files = Arc::new(Files::default());
        if let Some(icon) = icon {
            files
                .bytes
                .lock()
                .unwrap()
                .insert(REPOSITORY_ICON_FILE_NAME.to_owned(), icon.to_vec());
        }
        let config = Arc::new(Config::default());
        let images = Arc::new(Images::default());
        let picker = Rc::new(ImagePicker::default());
        let repository = controller(
            &window,
            Rc::new(FakePicker::default()),
            RecentRepositories::default(),
        );
        let services = RepoIconServices {
            load: LoadRepositoryIcon::new(Arc::clone(&files) as _, Arc::clone(&images) as _),
            prepare: PrepareIconSource::new(Arc::clone(&images) as _),
            set: SetRepositoryIcon::new(
                Arc::clone(&files) as _,
                Arc::clone(&images) as _,
                Arc::clone(&config) as _,
            ),
            remove: RemoveRepositoryIcon::new(Arc::clone(&files) as _, Arc::clone(&config) as _),
        };
        let icons = RepoIconController::new(RepoIconParts {
            window: window.as_weak(),
            services,
            picker: Rc::clone(&picker) as _,
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
            repository: Rc::clone(&repository),
            toasts: ToastController::new(&window),
        });
        wire_repo_icon(&window, &icons, &repository);
        Setup {
            window,
            files,
            config,
            images,
            picker,
            repository,
            icons,
        }
    }

    fn open(setup: &Setup) {
        setup.repository.open(fixture_snapshot().root);
    }

    #[test]
    fn a_saved_icon_replaces_the_initials() {
        let setup = setup(Some(b"png"));
        assert!(!setup.bridge().get_has_icon());
        open(&setup);
        assert!(setup.bridge().get_has_icon());
        assert_eq!(setup.bridge().get_icon().size().width, 2);
        assert!(!setup.bridge().get_initials().is_empty());
    }

    #[test]
    fn missing_icons_show_the_initials() {
        let missing = setup(None);
        open(&missing);
        assert!(!missing.bridge().get_has_icon());
    }

    #[test]
    fn unreadable_icons_show_the_initials() {
        let broken = setup(Some(b"bad"));
        open(&broken);
        assert!(!broken.bridge().get_has_icon());
    }

    #[test]
    fn an_icon_deleted_outside_the_app_disappears_on_reload() {
        let setup = setup(Some(b"png"));
        open(&setup);
        setup.files.bytes.lock().unwrap().clear();
        setup.repository.reload();
        assert!(!setup.bridge().get_has_icon());
    }

    #[test]
    fn nothing_is_chosen_without_a_repository_or_when_cancelled() {
        let setup = setup(None);
        setup.pick("cat.png");
        assert!(setup.picker.started_in.borrow().is_empty());
        open(&setup);
        *setup.picker.answer.borrow_mut() = None;
        setup.icons.choose();
        assert_eq!(
            *setup.picker.started_in.borrow(),
            vec![Some(fixture_snapshot().root)]
        );
        assert!(!setup.bridge().get_editor_open());
    }

    #[test]
    fn a_picked_image_opens_centered_in_the_editor() {
        let setup = setup(None);
        open(&setup);
        setup.pick("cat.png");
        let bridge = setup.bridge();
        assert!(bridge.get_editor_open());
        assert!(!bridge.get_busy());
        assert_eq!(bridge.get_source().size().width, 4);
        assert_eq!(
            (
                bridge.get_view_x(),
                bridge.get_view_width(),
                bridge.get_zoom()
            ),
            (-0.5, 2.0, 1.0)
        );
        assert_eq!(bridge.get_max_zoom(), 8.0);
    }

    #[test]
    fn unreadable_picks_show_a_toast() {
        let setup = setup(None);
        open(&setup);
        setup.pick("bad");
        assert!(!setup.bridge().get_editor_open());
        assert!(!setup.bridge().get_busy());
        let toasts = setup.toasts();
        assert_eq!(toasts.len(), 1);
        assert_eq!(
            toasts[0].message,
            crate::ui::ToastMessage::RepoIconUnreadable
        );
    }

    #[test]
    fn dragging_zooming_and_resetting_move_the_image() {
        let setup = setup(None);
        open(&setup);
        setup.pick("cat.png");
        let bridge = setup.bridge();

        // Drag right a quarter circle: follows the pointer.
        setup.icons.pan(0.25, 0.0);
        assert_eq!(bridge.get_view_x(), -0.25);
        assert!(!bridge.get_animate_view());

        setup.icons.zoom_set(2.0, 0.5, 0.5);
        assert_eq!(bridge.get_zoom(), 2.0);
        assert!(!bridge.get_animate_view());

        setup.icons.zoom_by(60.0, 0.5, 0.5);
        assert!(bridge.get_zoom() > 2.0);
        assert!(bridge.get_animate_view());

        setup.icons.reset();
        assert_eq!((bridge.get_view_x(), bridge.get_zoom()), (-0.5, 1.0));
        assert!(bridge.get_animate_view());
    }

    #[test]
    fn framing_without_an_editor_does_nothing() {
        let setup = setup(None);
        open(&setup);
        setup.icons.pan(0.5, 0.5);
        setup.icons.zoom_by(60.0, 0.5, 0.5);
        setup.icons.save();
        assert_eq!(setup.bridge().get_zoom(), 1.0);
        assert!(setup.images.rendered.lock().unwrap().is_empty());
    }

    #[test]
    fn saving_writes_stages_and_shows_the_framed_icon() {
        let setup = setup(None);
        open(&setup);
        setup.pick("cat.png");
        setup.icons.pan(1.0, 0.0);
        setup.icons.save();
        assert_eq!(
            *setup.images.rendered.lock().unwrap(),
            vec![CropRect {
                x: 0,
                y: 0,
                side: 200
            }]
        );
        assert_eq!(
            *setup.config.staged.lock().unwrap(),
            vec![REPOSITORY_ICON_FILE_NAME.to_owned()]
        );
        let bridge = setup.bridge();
        assert!(!bridge.get_editor_open());
        assert!(!bridge.get_busy());
        // The repository reloaded and read the new icon.
        assert!(bridge.get_has_icon());
        assert_eq!(
            setup.toasts()[0].message,
            crate::ui::ToastMessage::RepoIconSaved
        );
    }

    #[test]
    fn failed_saves_keep_the_editor_open() {
        let setup = setup(None);
        open(&setup);
        setup.pick("cat.png");
        *setup.files.fail.lock().unwrap() = true;
        setup.icons.save();
        assert!(setup.bridge().get_editor_open());
        assert!(!setup.bridge().get_has_icon());
        assert_eq!(
            setup.toasts()[0].message,
            crate::ui::ToastMessage::RepoIconFailed
        );
    }

    #[test]
    fn cancelling_closes_the_editor_without_saving() {
        let setup = setup(None);
        open(&setup);
        setup.pick("cat.png");
        setup.icons.cancel();
        assert!(!setup.bridge().get_editor_open());
        assert!(setup.images.rendered.lock().unwrap().is_empty());
    }

    #[test]
    fn removing_deletes_stages_and_shows_the_initials() {
        let setup = setup(Some(b"png"));
        open(&setup);
        setup.icons.remove();
        assert!(!setup.bridge().get_has_icon());
        assert_eq!(
            *setup.config.removed.lock().unwrap(),
            vec![REPOSITORY_ICON_FILE_NAME.to_owned()]
        );
        assert!(setup.toasts().is_empty());
    }

    #[test]
    fn failed_removals_show_a_toast() {
        let setup = setup(Some(b"png"));
        open(&setup);
        *setup.files.fail.lock().unwrap() = true;
        setup.icons.remove();
        assert!(setup.bridge().get_has_icon());
        assert_eq!(
            setup.toasts()[0].message,
            crate::ui::ToastMessage::RepoIconFailed
        );
    }

    #[test]
    fn removing_without_a_repository_does_nothing() {
        let setup = setup(Some(b"png"));
        setup.icons.remove();
        assert!(setup.config.removed.lock().unwrap().is_empty());
    }

    // ── Rendered UI ─────────────────────────────────────────────────────

    /// Advances Slint's mock clock and runs pending animations.
    fn advance(window: &MainWindow, millis: u64) {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(millis));
        slint::platform::update_timers_and_animations();
        window.window().request_redraw();
    }

    fn element(window: &MainWindow, id: &str) -> i_slint_backend_testing::ElementHandle {
        i_slint_backend_testing::ElementHandle::find_by_element_id(window, id)
            .next()
            .unwrap_or_else(|| panic!("no element {id:?}"))
    }

    fn shown_setup(icon: Option<&[u8]>) -> Setup {
        let setup = setup(icon);
        setup.window.show().unwrap();
        setup
            .window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        setup
    }

    #[test]
    fn the_sidebar_icon_fades_in_over_the_initials() {
        let setup = shown_setup(None);
        let circle = || element(&setup.window, "RepoCard::icon-circle");
        open(&setup);
        advance(&setup.window, 1000);
        let hidden = i_slint_backend_testing::ElementHandle::find_by_element_id(
            &setup.window,
            "RepoCard::icon-circle",
        )
        .next()
        .is_none();
        assert!(hidden, "no icon: the circle is hidden");
        // An icon appears (saved here or pulled from the remote).
        setup
            .files
            .bytes
            .lock()
            .unwrap()
            .insert(REPOSITORY_ICON_FILE_NAME.to_owned(), b"png".to_vec());
        setup.repository.reload();
        advance(&setup.window, 50);
        let fading = circle().computed_opacity();
        assert!(fading > 0.0 && fading < 1.0, "{fading}");
        advance(&setup.window, 1000);
        assert_eq!(circle().computed_opacity(), 1.0);
        assert_eq!(circle().size().width, 28.0);
    }

    #[test]
    fn the_editor_image_follows_drags_and_glides_on_zoom() {
        let setup = shown_setup(None);
        open(&setup);
        setup.pick("cat.png");
        advance(&setup.window, 1000);
        let image = || element(&setup.window, "RepositoryIconDialog::framed");
        // 400 × 200 covers the 240 px circle: 480 × 240, centered.
        assert_eq!(image().size().width, 480.0);
        let stage = i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            &setup.window,
            "Icon framing",
        )
        .next()
        .expect("stage");
        let start = image().absolute_position().x;

        // Dragging 30 px right moves the image 30 px at once.
        let center = stage.absolute_position();
        let size = stage.size();
        let from =
            slint::LogicalPosition::new(center.x + size.width / 2.0, center.y + size.height / 2.0);
        stage.mock_drag(
            slint::LogicalPosition::new(from.x + 30.0, from.y),
            slint::platform::PointerEventButton::Left,
        );
        advance(&setup.window, 0);
        assert!((image().absolute_position().x - (start + 30.0)).abs() < 1.0);

        // Scrolling zooms in, gliding to the new size.
        stage.scroll(0.0, 120.0);
        advance(&setup.window, 60);
        let gliding = image().size().width;
        assert!(gliding > 480.0, "{gliding}");
        advance(&setup.window, 1000);
        let zoomed = image().size().width;
        assert!(zoomed > gliding, "{zoomed} after {gliding}");
        assert!(setup.bridge().get_zoom() > 1.0);
    }

    #[test]
    fn the_editor_leaves_the_tree_after_closing() {
        let setup = shown_setup(None);
        open(&setup);
        setup.pick("cat.png");
        advance(&setup.window, 1000);
        let shown = |label: &str| {
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(&setup.window, label)
                .next()
                .is_some()
        };
        assert!(shown("Icon framing"));
        setup.icons.cancel();
        advance(&setup.window, 1000);
        assert!(!shown("Icon framing"));
    }

    #[test]
    fn bridge_callbacks_reach_the_controller() {
        let setup = setup(Some(b"png"));
        open(&setup);
        let bridge = setup.bridge();
        *setup.picker.answer.borrow_mut() = Some(PathBuf::from("/pictures/cat.png"));
        bridge.invoke_choose_requested();
        assert!(bridge.get_editor_open());
        bridge.invoke_zoom_set(2.0, 0.5, 0.5);
        assert_eq!(bridge.get_zoom(), 2.0);
        bridge.invoke_zoom_by(-1000.0, 0.5, 0.5);
        assert_eq!(bridge.get_zoom(), 1.0);
        bridge.invoke_pan(0.25, 0.0);
        assert_eq!(bridge.get_view_x(), -0.25);
        bridge.invoke_reset();
        assert_eq!(bridge.get_view_x(), -0.5);
        bridge.invoke_cancel();
        assert!(!bridge.get_editor_open());
        bridge.invoke_choose_requested();
        bridge.invoke_save();
        assert_eq!(setup.images.rendered.lock().unwrap().len(), 1);
        bridge.invoke_remove_requested();
        assert_eq!(setup.config.removed.lock().unwrap().len(), 1);
        assert!(!bridge.get_has_icon());
    }

    #[test]
    fn the_zoom_slider_follows_the_wheel_after_being_dragged() {
        let setup = shown_setup(None);
        open(&setup);
        setup.pick("cat.png");
        advance(&setup.window, 1000);
        let slider = || {
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(&setup.window, "Zoom")
                .find(|element| element.accessible_value_maximum().is_some())
                .expect("zoom slider")
        };
        let slider_zoom = || slider().accessible_value().unwrap().parse::<f32>().unwrap();
        let stage = i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            &setup.window,
            "Icon framing",
        )
        .next()
        .expect("stage");

        // The user moves the slider, which writes its own value.
        slider().set_accessible_value("3");
        advance(&setup.window, 0);
        assert_eq!(setup.bridge().get_zoom(), 3.0);

        // The wheel zooms further: the slider follows.
        stage.scroll(0.0, 120.0);
        advance(&setup.window, 1000);
        let zoom = setup.bridge().get_zoom();
        assert!(zoom > 3.0, "{zoom}");
        assert!(
            (slider_zoom() - zoom).abs() < 0.01,
            "{} vs {zoom}",
            slider_zoom()
        );

        // So do the keys' and buttons' zooms and reset.
        setup.icons.zoom_by(-60.0, 0.5, 0.5);
        advance(&setup.window, 0);
        assert!((slider_zoom() - setup.bridge().get_zoom()).abs() < 0.01);
        setup.icons.reset();
        advance(&setup.window, 0);
        assert!((slider_zoom() - 1.0).abs() < 0.01);

        // A new image starts the slider at its own zoom.
        slider().set_accessible_value("5");
        advance(&setup.window, 0);
        assert_eq!(setup.bridge().get_zoom(), 5.0);
        setup.icons.cancel();
        advance(&setup.window, 1000);
        setup.pick("cat.png");
        advance(&setup.window, 1000);
        assert_eq!(setup.bridge().get_zoom(), 1.0);
        assert!((slider_zoom() - 1.0).abs() < 0.01);
    }
}
