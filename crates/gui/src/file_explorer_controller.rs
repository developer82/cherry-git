//! The sidebar's file tree: every file of the open repository's working
//! tree, files with uncommitted changes marked, and files opened in the
//! quick editor. Picking Files in the sidebar shows the tree in place of
//! the sidebar's sections; the main area keeps its screen.
//!
//! Thread ownership: the [`FileExplorerController`] lives on the UI thread
//! and is only used from Slint callbacks, timers, and futures run with the
//! injected local spawner. Listing runs on the repository worker; a result
//! for an older listing is ignored.
//!
//! The files are listed each time the tree is shown, and again while it
//! is shown when files change on disk or the repository reloads. Whether it
//! is shown is kept when another repository opens. Folder
//! expansion and the selection are kept across listings of the same
//! repository.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use cherry_git_application::LoadFileTree;
use cherry_git_domain::FileTreeEntry;

use crate::bindings::apply_file_explorer;
use crate::presenters::{FileTreeInput, parent_folder, present_file_tree};
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::ui::MainWindow;
use crate::view_models::{FileExplorerViewModel, FileTreeLoad, FileTreeRow};

/// How long a collapsing folder's rows stay (hidden) before they are
/// removed: the disclosure animation (`Theme.disclosure-duration`) and a
/// little slack.
pub(crate) const COLLAPSE_DELAY: Duration = Duration::from_millis(220);

/// Application use cases behind the sidebar's file tree and the quick editor.
#[derive(Clone)]
pub struct FilesServices {
    /// Lists the working tree's files (repository worker).
    pub tree: LoadFileTree,
    /// Opens, saves, and highlights files in the editor.
    pub editor: crate::file_editor_controller::FileEditorServices,
}

/// Opens a repository file in the quick editor.
pub(crate) type OpenInEditor = Rc<dyn Fn(&str)>;

#[derive(Default)]
struct State {
    root: Option<PathBuf>,
    shown: bool,
    load: FileTreeLoad,
    entries: Vec<FileTreeEntry>,
    expanded: BTreeSet<String>,
    collapsing: BTreeSet<String>,
    selected: Option<String>,
    /// The rows shown (for mapping row indexes back to paths).
    rows: Vec<FileTreeRow>,
    generation: u64,
}

/// Construction parameters for [`FileExplorerController`].
pub(crate) struct FileExplorerParts {
    pub window: slint::Weak<MainWindow>,
    pub load: LoadFileTree,
    pub worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
    pub repository: Rc<RepositoryController>,
    pub open_in_editor: OpenInEditor,
    /// Pause before a collapsed folder's rows are removed; zero removes
    /// them at once (tests).
    pub collapse_delay: Duration,
}

/// UI-thread handle of the sidebar's file tree; see the module documentation.
pub(crate) struct FileExplorerController {
    window: slint::Weak<MainWindow>,
    load: LoadFileTree,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    repository: Rc<RepositoryController>,
    open_in_editor: OpenInEditor,
    collapse_delay: Duration,
    collapse_timer: slint::Timer,
    state: RefCell<State>,
}

impl FileExplorerController {
    pub(crate) fn new(parts: FileExplorerParts) -> Rc<Self> {
        Rc::new(Self {
            window: parts.window,
            load: parts.load,
            worker: parts.worker,
            spawn: parts.spawn,
            repository: parts.repository,
            open_in_editor: parts.open_in_editor,
            collapse_delay: parts.collapse_delay,
            collapse_timer: slint::Timer::default(),
            state: RefCell::new(State::default()),
        })
    }

    /// Shows the tree in the sidebar (`show`) or the sections again.
    pub(crate) fn set_shown(self: &Rc<Self>, show: bool) {
        self.state.borrow_mut().shown = show;
        if show {
            self.list();
        } else {
            self.render();
        }
    }

    /// The open repository was (re)loaded.
    pub(crate) fn repository_opened(self: &Rc<Self>) {
        let root = self.repository.repository_root();
        {
            let mut state = self.state.borrow_mut();
            if state.root != root {
                *state = State {
                    root,
                    shown: state.shown,
                    generation: state.generation + 1,
                    ..State::default()
                };
            }
        }
        self.render();
        if self.state.borrow().shown {
            self.list();
        }
    }

    /// Files changed on disk.
    pub(crate) fn files_changed(self: &Rc<Self>) {
        if self.state.borrow().shown {
            self.list();
        }
    }

    /// Lists the files again (the refresh button, "Try again").
    pub(crate) fn refresh(self: &Rc<Self>) {
        self.list();
    }

    /// Row `index` was clicked: selects it; a folder also opens or closes.
    pub(crate) fn row_clicked(self: &Rc<Self>, index: usize) {
        let Some(row) = self.row(index) else { return };
        self.state.borrow_mut().selected = Some(row.path.clone());
        if row.folder {
            self.toggle(&row.path);
        } else {
            self.render();
        }
    }

    /// Row `index` was double-clicked (or Enter pressed on it): opens a
    /// file in the editor, or opens or closes a folder.
    pub(crate) fn row_activated(self: &Rc<Self>, index: usize) {
        let Some(row) = self.row(index) else { return };
        if row.folder {
            self.state.borrow_mut().selected = Some(row.path.clone());
            self.toggle(&row.path);
        } else {
            self.state.borrow_mut().selected = Some(row.path.clone());
            self.render();
            (self.open_in_editor)(&row.path);
        }
    }

    /// Moves the selection by `delta` rows.
    pub(crate) fn move_selection(&self, delta: isize) {
        let next = {
            let state = self.state.borrow();
            let visible: Vec<&FileTreeRow> = state.rows.iter().filter(|row| !row.hidden).collect();
            if visible.is_empty() {
                return;
            }
            let current = state
                .selected
                .as_ref()
                .and_then(|path| visible.iter().position(|row| &row.path == path));
            let next = match current {
                Some(current) => current.saturating_add_signed(delta).min(visible.len() - 1),
                None if delta < 0 => visible.len() - 1,
                None => 0,
            };
            visible[next].path.clone()
        };
        self.state.borrow_mut().selected = Some(next);
        self.render();
    }

    /// Right (`expand`) or Left on the selected row: opens or closes a
    /// folder; Left on a file or a closed folder selects its folder.
    pub(crate) fn expand_selected(self: &Rc<Self>, expand: bool) {
        let Some(selected) = self.state.borrow().selected.clone() else {
            return;
        };
        let Some(row) = self
            .state
            .borrow()
            .rows
            .iter()
            .find(|row| row.path == selected)
            .cloned()
        else {
            return;
        };
        if row.folder && row.expanded != expand {
            self.toggle(&row.path);
        } else if !expand && let Some(parent) = parent_folder(&row.path) {
            self.state.borrow_mut().selected = Some(parent.to_owned());
            self.render();
        }
    }

    fn row(&self, index: usize) -> Option<FileTreeRow> {
        self.state
            .borrow()
            .rows
            .get(index)
            .filter(|row| !row.hidden)
            .cloned()
    }

    fn toggle(self: &Rc<Self>, folder: &str) {
        let collapsed = {
            let mut state = self.state.borrow_mut();
            if state.expanded.remove(folder) {
                state.collapsing.insert(folder.to_owned());
                true
            } else {
                state.collapsing.remove(folder);
                state.expanded.insert(folder.to_owned());
                false
            }
        };
        self.render();
        if collapsed {
            self.finish_collapse_later();
        }
    }

    /// Removes the rows of collapsed folders once they have closed up.
    fn finish_collapse_later(self: &Rc<Self>) {
        if self.collapse_delay.is_zero() {
            self.finish_collapse();
            return;
        }
        let weak = Rc::downgrade(self);
        self.collapse_timer.start(
            slint::TimerMode::SingleShot,
            self.collapse_delay,
            move || {
                if let Some(this) = weak.upgrade() {
                    this.finish_collapse();
                }
            },
        );
    }

    fn finish_collapse(&self) {
        self.state.borrow_mut().collapsing.clear();
        self.render();
    }

    fn list(self: &Rc<Self>) {
        let (root, generation) = {
            let mut state = self.state.borrow_mut();
            let Some(root) = state.root.clone() else {
                return;
            };
            state.generation += 1;
            if state.load != FileTreeLoad::Ready {
                state.load = FileTreeLoad::Loading;
            }
            (root, state.generation)
        };
        self.render();
        let load = self.load.clone();
        let job_root = root.clone();
        let result = self.worker.run(move || load.execute(&job_root));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let Some(result) = result.await else {
                return;
            };
            {
                let mut state = this.state.borrow_mut();
                if state.generation != generation || state.root.as_ref() != Some(&root) {
                    return;
                }
                match result {
                    Ok(entries) => {
                        state.load = if entries.is_empty() {
                            FileTreeLoad::Empty
                        } else {
                            FileTreeLoad::Ready
                        };
                        state.entries = entries;
                    }
                    Err(error) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "could not list the repository's files"
                        );
                        state.load = FileTreeLoad::Failed;
                        state.entries.clear();
                    }
                }
            }
            this.render();
        }));
    }

    fn render(&self) {
        let view = {
            let mut state = self.state.borrow_mut();
            let rows = present_file_tree(&FileTreeInput {
                entries: &state.entries,
                expanded: &state.expanded,
                collapsing: &state.collapsing,
                selected: state.selected.as_deref(),
            });
            let selected_index = rows.iter().position(|row| row.selected);
            let view = FileExplorerViewModel {
                shown: state.shown,
                load: state.load,
                file_count: state.entries.len(),
                changed_count: state
                    .entries
                    .iter()
                    .filter(|entry| entry.change.is_some())
                    .count(),
                selected_index,
                rows,
            };
            state.rows.clone_from(&view.rows);
            view
        };
        if let Some(window) = self.window.upgrade() {
            apply_file_explorer(&window, &view);
        }
    }
}

/// Connects the sidebar's file tree's intents to `explorer`, and keeps it
/// following the repository `repository` opens.
pub(crate) fn wire_file_explorer(
    window: &MainWindow,
    explorer: &Rc<FileExplorerController>,
    repository: &Rc<RepositoryController>,
) {
    use slint::ComponentHandle;

    use crate::ui::FileExplorerBridge;
    let opened = Rc::downgrade(explorer);
    repository.add_opened_listener(Box::new(move || {
        if let Some(explorer) = opened.upgrade() {
            explorer.repository_opened();
        }
    }));
    let bridge = window.global::<FileExplorerBridge>();
    let controller = Rc::clone(explorer);
    bridge.on_row_clicked(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.row_clicked(index);
        }
    });
    let controller = Rc::clone(explorer);
    bridge.on_row_activated(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.row_activated(index);
        }
    });
    let controller = Rc::clone(explorer);
    bridge.on_move_selection(move |delta| {
        controller.move_selection(isize::try_from(delta).unwrap_or_default());
    });
    let controller = Rc::clone(explorer);
    bridge.on_expand_selected(move |expand| controller.expand_selected(expand));
    let controller = Rc::clone(explorer);
    bridge.on_refresh(move || controller.refresh());
    let controller = Rc::clone(explorer);
    bridge.on_show_requested(move |show| controller.set_shown(show));
}

#[cfg(test)]
mod tests;
