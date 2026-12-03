//! "Reveal in Finder" / "Reveal in Explorer" in the context menu of the
//! checked-out branch in the sidebar: shows the repository's working
//! directory in the system file manager.
//!
//! Thread ownership: the [`FolderRevealController`] lives on the UI thread;
//! starting the file manager runs on the repository worker.

use std::rc::Rc;

use cherry_git_application::OpenFolder;

use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::toast_controller::ToastController;
use crate::view_models::{ToastIcon, ToastMessage, ToastViewModel};

/// Construction parameters for [`FolderRevealController`].
pub(crate) struct FolderRevealParts {
    pub open_folder: OpenFolder,
    pub repository: Rc<RepositoryController>,
    pub toasts: Rc<ToastController>,
    pub worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
}

/// UI-thread handle; see the module documentation.
pub(crate) struct FolderRevealController {
    parts: FolderRevealParts,
}

impl FolderRevealController {
    pub(crate) fn new(parts: FolderRevealParts) -> Rc<Self> {
        Rc::new(Self { parts })
    }

    /// "Reveal in Finder/Explorer" was chosen on row `row` of the sidebar's
    /// Branches section: opens the repository's working directory when the
    /// row is the checked-out branch (other rows do nothing).
    pub(crate) fn reveal_branch(self: &Rc<Self>, row: usize) {
        let Some(index) = self.parts.repository.branch_at_row(row) else {
            return;
        };
        let Some(root) = self.parts.repository.with_snapshot(|snapshot| {
            let snapshot = snapshot?;
            let branch = snapshot.local_branches.get(index)?;
            (snapshot.head.branch_name() == Some(branch.name.as_str()))
                .then(|| snapshot.root.clone())
        }) else {
            return;
        };
        let open = self.parts.open_folder.clone();
        let job_root = root.clone();
        let result = self.parts.worker.run(move || open.execute(&job_root));
        let toasts = Rc::clone(&self.parts.toasts);
        (self.parts.spawn)(Box::pin(async move {
            match result.await {
                Some(Ok(_)) | None => {}
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not open the repository folder"
                    );
                    toasts.show(
                        ToastViewModel::new(
                            ToastMessage::FolderOpenFailed,
                            root.display().to_string(),
                            ToastIcon::Error,
                        )
                        .dismissable(),
                        None,
                    );
                }
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    use cherry_git_application::{FolderOpenError, FolderOpener};
    use cherry_git_domain::RecentRepositories;
    use slint::Model;

    use super::*;
    use crate::presenters::fixtures::fixture_snapshot;
    use crate::repository_controller::tests::{FakePicker, controller, immediate_spawner};
    use crate::ui::{MainWindow, ToastMessage as SlintToastMessage};

    /// Records opened folders; fails when `fail` is set.
    #[derive(Default)]
    struct Opener {
        opened: Mutex<Vec<PathBuf>>,
        fail: bool,
    }

    impl FolderOpener for Opener {
        fn open(&self, folder: &Path) -> Result<(), FolderOpenError> {
            if self.fail {
                return Err(FolderOpenError(std::io::Error::other("no file manager")));
            }
            self.opened.lock().unwrap().push(folder.to_owned());
            Ok(())
        }
    }

    struct Setup {
        window: MainWindow,
        opener: Arc<Opener>,
        repository: Rc<RepositoryController>,
        reveal: Rc<FolderRevealController>,
    }

    fn setup(fail: bool) -> Setup {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let opener = Arc::new(Opener {
            fail,
            ..Opener::default()
        });
        let repository = controller(
            &window,
            Rc::new(FakePicker::default()),
            RecentRepositories::default(),
        );
        let reveal = FolderRevealController::new(FolderRevealParts {
            open_folder: OpenFolder::new(Arc::clone(&opener) as _),
            repository: Rc::clone(&repository),
            toasts: ToastController::new(&window),
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
        });
        Setup {
            window,
            opener,
            repository,
            reveal,
        }
    }

    /// The sidebar row of the checked-out branch.
    fn head_row(setup: &Setup) -> usize {
        let snapshot = fixture_snapshot();
        (0..20)
            .find(|&row| {
                setup.repository.branch_at_row(row).is_some_and(|index| {
                    snapshot.head.branch_name()
                        == Some(snapshot.local_branches[index].name.as_str())
                })
            })
            .expect("the checked-out branch has a row")
    }

    fn toast_messages(window: &MainWindow) -> Vec<SlintToastMessage> {
        let toasts = window.get_toasts();
        (0..toasts.row_count())
            .filter_map(|row| toasts.row_data(row))
            .map(|toast| toast.message)
            .collect()
    }

    #[test]
    fn reveals_the_repository_folder_from_the_checked_out_branch() {
        let setup = setup(false);
        setup.repository.open(fixture_snapshot().root);
        setup.reveal.reveal_branch(head_row(&setup));
        assert_eq!(
            *setup.opener.opened.lock().unwrap(),
            [fixture_snapshot().root]
        );
        assert!(toast_messages(&setup.window).is_empty());
    }

    #[test]
    fn other_branches_and_unknown_rows_do_nothing() {
        let setup = setup(false);
        setup.repository.open(fixture_snapshot().root);
        let head = head_row(&setup);
        for row in (0..20).filter(|&row| row != head) {
            setup.reveal.reveal_branch(row);
        }
        assert!(setup.opener.opened.lock().unwrap().is_empty());
    }

    #[test]
    fn does_nothing_without_a_repository() {
        let setup = setup(false);
        setup.reveal.reveal_branch(0);
        assert!(setup.opener.opened.lock().unwrap().is_empty());
    }

    #[test]
    fn a_file_manager_failure_shows_a_toast() {
        let setup = setup(true);
        setup.repository.open(fixture_snapshot().root);
        setup.reveal.reveal_branch(head_row(&setup));
        assert_eq!(
            toast_messages(&setup.window),
            [SlintToastMessage::FolderOpenFailed]
        );
    }
}
