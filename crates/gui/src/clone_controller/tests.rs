use std::path::Path;
use std::sync::{Arc, Mutex};

use cherry_git_application::RepositoryCloner;
use cherry_git_domain::RecentRepositories;

use super::*;
use crate::presenters::fixtures::fixture_snapshot;
use crate::repository_controller::tests::{FakePicker, controller, immediate_spawner};
use crate::toast_controller::tests::window;

/// Cloner recording its calls and answering with queued results
/// (success when none is queued).
#[derive(Default)]
struct FakeCloner {
    calls: Mutex<Vec<(String, PathBuf)>>,
    results: Mutex<Vec<Result<(), GitError>>>,
}

impl RepositoryCloner for FakeCloner {
    fn clone_repository(
        &self,
        url: &RemoteUrl,
        destination: &Path,
        _: &CancellationToken,
    ) -> Result<(), GitError> {
        self.calls
            .lock()
            .unwrap()
            .push((url.as_str().to_owned(), destination.to_owned()));
        self.results.lock().unwrap().pop().unwrap_or(Ok(()))
    }
}

struct Harness {
    window: MainWindow,
    cloner: Arc<FakeCloner>,
    picker: Rc<FakePicker>,
    repository: Rc<RepositoryController>,
    toasts: Rc<ToastController>,
    clones: Rc<CloneController>,
}

fn harness(recent: RecentRepositories) -> Harness {
    let window = window();
    let cloner = Arc::new(FakeCloner::default());
    let picker = Rc::new(FakePicker::default());
    let repository = controller(&window, Rc::clone(&picker), recent);
    let toasts = ToastController::new(&window);
    let clones = CloneController::new(CloneParts {
        window: window.as_weak(),
        clone: CloneRepository::new(Arc::clone(&cloner) as _),
        folder_picker: Rc::clone(&picker) as _,
        worker: Rc::new(RepositoryWorker::inline()),
        spawn: immediate_spawner(),
        repository: Rc::clone(&repository),
        toasts: Rc::clone(&toasts),
    });
    Harness {
        window,
        cloner,
        picker,
        repository,
        toasts,
        clones,
    }
}

/// The fixture repository's folder and name: cloning there opens it.
fn fixture_target() -> (PathBuf, String) {
    let root = fixture_snapshot().root;
    let name = root.file_name().unwrap().to_string_lossy().into_owned();
    (root.parent().unwrap().to_owned(), name)
}

fn bridge(harness: &Harness) -> CloneBridge<'_> {
    harness.window.global::<CloneBridge>()
}

/// Toasts still shown (not leaving after being closed).
fn shown_toasts(harness: &Harness) -> Vec<(ToastMessage, String)> {
    harness
        .toasts
        .toasts()
        .into_iter()
        .filter(|toast| !toast.leaving)
        .map(|toast| (toast.message, toast.arg))
        .collect()
}

#[test]
fn the_name_follows_the_url_until_typed() {
    let mut form = CloneForm::new(Some(PathBuf::from("/code")));
    form.set_url("https://example.com/team/app.git");
    assert_eq!(form.name, "app");
    form.set_name("mine");
    form.set_url("https://example.com/team/other.git");
    assert_eq!(form.name, "mine");
    form.set_name("");
    form.set_url("git@host:team/tool.git");
    assert_eq!(form.name, "tool");
    form.set_url("https://");
    assert_eq!(form.name, "");
}

#[test]
fn problems_report_mistakes_before_empty_fields() {
    let mut form = CloneForm::default();
    assert_eq!(form.problem(), CloneProblem::EmptyUrl);
    form.set_name("a/b");
    assert_eq!(form.problem(), CloneProblem::InvalidName);
    form.set_url("-x");
    assert_eq!(form.problem(), CloneProblem::InvalidUrl);
    form.set_url("https://example.com/app.git");
    form.set_name("");
    assert_eq!(form.problem(), CloneProblem::NoLocation);
    assert_eq!(form.destination(), None);
    form.location = Some(PathBuf::from("/code"));
    // Clearing the name keeps it empty until the URL changes.
    assert_eq!(form.problem(), CloneProblem::EmptyName);
    assert!(form.request().is_none());
    form.set_url("https://example.com/app.git");
    assert_eq!(form.problem(), CloneProblem::None);
    assert_eq!(form.destination(), Some(Path::new("/code").join("app")));
    assert!(form.request().is_some());
}

#[test]
fn opening_without_repositories_has_no_folder() {
    let harness = harness(RecentRepositories::default());
    harness.clones.open();
    assert!(bridge(&harness).get_open());
    assert_eq!(bridge(&harness).get_location(), "");
    assert_eq!(bridge(&harness).get_problem(), CloneProblem::EmptyUrl);
}

#[test]
fn opening_starts_empty_next_to_the_open_or_recent_repository() {
    let recent = RecentRepositories::from_paths([PathBuf::from("/work/old")]);
    let harness = harness(recent);
    bridge(&harness).set_url("stale".into());
    harness.clones.open();
    assert_eq!(bridge(&harness).get_url(), "");
    assert_eq!(bridge(&harness).get_name(), "");
    assert_eq!(
        bridge(&harness).get_location(),
        Path::new("/work").display().to_string()
    );

    harness.repository.open(fixture_snapshot().root);
    harness.clones.open();
    let (parent, _) = fixture_target();
    assert_eq!(
        bridge(&harness).get_location(),
        parent.display().to_string()
    );
}

#[test]
fn typing_updates_the_name_destination_and_problem() {
    let harness = harness(RecentRepositories::default());
    harness.clones.open();
    harness
        .clones
        .url_edited("https://example.com/team/app.git");
    assert_eq!(bridge(&harness).get_name(), "app");
    assert_eq!(bridge(&harness).get_problem(), CloneProblem::NoLocation);
    assert_eq!(bridge(&harness).get_destination(), "");

    *harness.picker.answer.borrow_mut() = Some(PathBuf::from("/code"));
    harness.clones.choose_location();
    assert_eq!(*harness.picker.started_in.borrow(), [None]);
    assert_eq!(
        bridge(&harness).get_location(),
        Path::new("/code").display().to_string()
    );
    assert_eq!(bridge(&harness).get_problem(), CloneProblem::None);
    assert_eq!(
        bridge(&harness).get_destination(),
        Path::new("/code").join("app").display().to_string()
    );

    // Cancelling the chooser keeps the folder.
    *harness.picker.answer.borrow_mut() = None;
    harness.clones.choose_location();
    assert_eq!(
        harness.picker.started_in.borrow().last(),
        Some(&Some(PathBuf::from("/code")))
    );
    assert_eq!(
        bridge(&harness).get_location(),
        Path::new("/code").display().to_string()
    );

    harness.clones.name_edited("bad/name");
    assert_eq!(bridge(&harness).get_problem(), CloneProblem::InvalidName);
    harness.clones.cancelled();
    assert!(!bridge(&harness).get_open());
    assert!(harness.cloner.calls.lock().unwrap().is_empty());
}

#[test]
fn unusable_fields_do_not_clone() {
    let harness = harness(RecentRepositories::default());
    harness.clones.open();
    harness.clones.url_edited("https://example.com/app.git");
    harness.clones.confirmed();
    assert!(bridge(&harness).get_open());
    assert!(harness.cloner.calls.lock().unwrap().is_empty());
}

#[test]
fn a_finished_clone_opens_the_new_repository() {
    let harness = harness(RecentRepositories::default());
    let (parent, name) = fixture_target();
    *harness.picker.answer.borrow_mut() = Some(parent.clone());
    harness.clones.open();
    harness
        .clones
        .url_edited("https://example.com/team/repo.git");
    harness.clones.choose_location();
    harness.clones.name_edited(&name);
    harness.clones.confirmed();

    assert!(!bridge(&harness).get_open());
    assert_eq!(
        *harness.cloner.calls.lock().unwrap(),
        [(
            "https://example.com/team/repo.git".to_owned(),
            parent.join(&name)
        )]
    );
    assert_eq!(shown_toasts(&harness), [(ToastMessage::Cloned, name)]);
    assert_eq!(
        harness
            .repository
            .with_snapshot(|snapshot| snapshot.map(|snapshot| snapshot.root.clone())),
        Some(fixture_snapshot().root)
    );

    // The next clone starts in the same folder.
    harness.clones.open();
    assert_eq!(
        bridge(&harness).get_location(),
        parent.display().to_string()
    );
}

#[test]
fn a_failed_clone_offers_retry_with_the_same_fields() {
    let harness = harness(RecentRepositories::default());
    harness
        .cloner
        .results
        .lock()
        .unwrap()
        .push(Err(GitError::CommandFailed {
            command: "clone".into(),
            message: "fatal: destination path 'app' already exists".into(),
        }));
    *harness.picker.answer.borrow_mut() = Some(PathBuf::from("/code"));
    harness.clones.open();
    harness.clones.url_edited("https://example.com/app.git");
    harness.clones.choose_location();
    harness.clones.confirmed();

    let toasts: Vec<_> = harness
        .toasts
        .toasts()
        .into_iter()
        .filter(|toast| !toast.leaving)
        .collect();
    assert_eq!(toasts.len(), 1);
    assert_eq!(toasts[0].message, ToastMessage::CloneFailed);
    assert!(toasts[0].arg.contains("already exists"));
    assert_eq!(
        toasts[0].actions,
        [ToastActionKind::Retry, ToastActionKind::Dismiss]
    );
    assert!(!bridge(&harness).get_open());

    harness.toasts.invoke(toasts[0].id, ToastActionKind::Retry);
    assert!(bridge(&harness).get_open());
    assert_eq!(bridge(&harness).get_url(), "https://example.com/app.git");
    assert_eq!(bridge(&harness).get_name(), "app");
    assert_eq!(bridge(&harness).get_problem(), CloneProblem::None);
    // The kept name no longer follows the URL.
    harness.clones.url_edited("https://example.com/other.git");
    assert_eq!(bridge(&harness).get_name(), "app");
}

#[test]
fn refused_credentials_and_cancelling_are_reported() {
    let harness = harness(RecentRepositories::default());
    harness.cloner.results.lock().unwrap().extend([
        Err(GitError::Cancelled),
        Err(GitError::AuthenticationFailed {
            message: "denied".into(),
        }),
    ]);
    *harness.picker.answer.borrow_mut() = Some(PathBuf::from("/code"));
    for _ in 0..2 {
        harness.clones.open();
        harness.clones.url_edited("https://example.com/app.git");
        harness.clones.choose_location();
        harness.clones.confirmed();
    }
    assert_eq!(
        shown_toasts(&harness),
        [
            (ToastMessage::AuthenticationFailed, String::new()),
            (ToastMessage::Cancelled, String::new()),
        ]
    );
}
