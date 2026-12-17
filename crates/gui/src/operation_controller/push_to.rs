//! Push to…: choosing the remote branch a push goes to, and confirming
//! before a remote branch is created.
//!
//! The dialog's state is a [`PushToForm`] in [`OpenDialog::PushTo`]; each
//! change is shown again through `PushToBridge`. While the user is asked
//! about creating a remote branch the form stays open behind the question,
//! so going back loses nothing.

use std::path::PathBuf;
use std::rc::Rc;

use cherry_git_application::{PushDestination, PushTargets};

use super::{OpenDialog, OperationController, PushRequest};
use crate::bindings::{apply_push_to, apply_push_to_create};
use crate::presenters::{PushToForm, action_states, checked_out_branch};

/// A destination the user chose, instead of the branch's default one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ChosenDestination {
    pub destination: PushDestination,
    /// It is the branch's upstream, so pulling brings in its commits.
    pub is_upstream: bool,
}

impl ChosenDestination {
    /// The remote branch, e.g. `origin/main`.
    pub(super) fn display_name(&self) -> String {
        format!("{}/{}", self.destination.remote, self.destination.branch)
    }
}

impl OperationController {
    /// Opens the Push to… dialog for the checked-out `branch`, once git
    /// told where it is pushed by default and what it tracks.
    pub(super) fn open_push_to(self: &Rc<Self>, root: PathBuf, branch: String) {
        let prepare = self.parts.services.prepare_push.clone();
        let (job_root, job_branch) = (root.clone(), branch.clone());
        let result = self
            .parts
            .worker
            .run(move || prepare.execute(&job_root, &job_branch));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let targets = match result.await {
                Some(Ok(targets)) => targets,
                Some(Err(error)) => {
                    // Still let the user choose, without a proposal.
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not read where a branch is pushed"
                    );
                    PushTargets::default()
                }
                None => return,
            };
            this.show_push_to(root, &branch, targets);
        }));
    }

    /// Shows the dialog, unless the repository, the branch, or what the
    /// user is doing changed while git was asked.
    fn show_push_to(&self, root: PathBuf, branch: &str, targets: PushTargets) {
        if self.dialog.borrow().is_some() || self.parts.toolbar.borrow().running.is_some() {
            return;
        }
        let form = self.parts.repository.with_snapshot(|snapshot| {
            let snapshot = snapshot?;
            (snapshot.root == root
                && checked_out_branch(snapshot).as_deref() == Some(branch)
                && action_states(Some(snapshot)).push)
                .then(|| PushToForm::new(snapshot, branch, targets))
                .flatten()
        });
        let Some(form) = form else { return };
        if let Some(window) = self.parts.window.upgrade() {
            apply_push_to(&window, Some(&form.view()));
        }
        *self.dialog.borrow_mut() = Some(OpenDialog::PushTo { root, form });
    }

    /// Changes the open form with `change` and shows the result.
    fn change_push_to(&self, change: impl FnOnce(&mut PushToForm)) {
        let view = match &mut *self.dialog.borrow_mut() {
            Some(OpenDialog::PushTo { form, .. }) => {
                change(form);
                form.view()
            }
            _ => return,
        };
        if let Some(window) = self.parts.window.upgrade() {
            apply_push_to(&window, Some(&view));
        }
    }

    /// Another remote was picked.
    pub(crate) fn push_to_remote_picked(&self, index: usize) {
        self.change_push_to(|form| form.select_remote(index));
    }

    /// The remote branch's name was typed.
    pub(crate) fn push_to_name_edited(&self, name: &str) {
        self.change_push_to(|form| form.edit_name(name));
    }

    /// An existing remote branch was picked in the list.
    pub(crate) fn push_to_branch_picked(&self, row: usize) {
        self.change_push_to(|form| form.pick(row));
    }

    /// The tracking checkbox was clicked.
    pub(crate) fn push_to_track_toggled(&self, track: bool) {
        self.change_push_to(|form| form.set_track(track));
    }

    /// Push was clicked: pushes to an existing remote branch, or first asks
    /// whether to create a missing one.
    pub(crate) fn push_to_confirmed(self: &Rc<Self>) {
        // A fetch may have brought (or pruned) the branch meanwhile.
        self.parts.repository.with_snapshot(|snapshot| {
            if let Some(snapshot) = snapshot
                && let Some(OpenDialog::PushTo { root, form }) = &mut *self.dialog.borrow_mut()
                && *root == snapshot.root
            {
                form.refresh(snapshot);
            }
        });
        self.change_push_to(|_| {});
        let creates = match &*self.dialog.borrow() {
            Some(OpenDialog::PushTo { form, .. }) if form.destination().is_some() => form.creates(),
            _ => return,
        };
        if creates {
            self.ask_create_remote_branch(true);
        } else {
            self.push_to_chosen();
        }
    }

    /// Creating the remote branch was confirmed.
    pub(crate) fn push_to_create_confirmed(self: &Rc<Self>) {
        self.push_to_chosen();
    }

    /// Creating the remote branch was cancelled: back to the form.
    pub(crate) fn push_to_create_cancelled(&self) {
        self.ask_create_remote_branch(false);
    }

    fn ask_create_remote_branch(&self, ask: bool) {
        if let Some(window) = self.parts.window.upgrade() {
            apply_push_to_create(&window, ask);
        }
    }

    /// Closes the dialog and pushes to the chosen destination.
    fn push_to_chosen(self: &Rc<Self>) {
        // Taken in its own statement, so the borrow ends before the match.
        let open = self.dialog.borrow_mut().take();
        let (root, form) = match open {
            Some(OpenDialog::PushTo { root, form }) => (root, form),
            other => {
                *self.dialog.borrow_mut() = other;
                return;
            }
        };
        self.close_dialogs();
        let Some(destination) = form.destination() else {
            return;
        };
        self.push(PushRequest {
            root,
            branch: form.branch().to_owned(),
            chosen: Some(ChosenDestination {
                is_upstream: form.is_upstream(),
                destination,
            }),
            force: false,
        });
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_application::GitError;
    use cherry_git_domain::{BranchProfile, Head, ProfileIcon};
    use slint::{ComponentHandle, Model};

    use super::*;
    use crate::operation_controller::tests::{Harness, harness, last_toast, pick};
    use crate::ui::{ProfileBridge, PushToBridge};
    use crate::view_models::{ToastActionKind, ToastMessage, ToolbarAction};

    /// The harness with the dialog open; `main` tracks `origin/main` when
    /// `tracking`.
    fn opened(tracking: bool) -> Harness {
        let harness = harness();
        harness
            .fake
            .tracking
            .store(tracking, std::sync::atomic::Ordering::SeqCst);
        harness.operations.action(ToolbarAction::PushTo);
        assert!(bridge(&harness).get_open());
        harness
    }

    fn bridge(harness: &Harness) -> PushToBridge<'_> {
        harness.window.global::<PushToBridge>()
    }

    fn pushes(harness: &Harness) -> Vec<(String, String, bool, bool)> {
        harness
            .fake
            .pushes
            .lock()
            .unwrap()
            .iter()
            .map(|(source, destination, force)| {
                (
                    source.clone(),
                    format!("{}/{}", destination.remote, destination.branch),
                    destination.set_upstream,
                    *force,
                )
            })
            .collect()
    }

    fn pushed(target: &str, set_upstream: bool, force: bool) -> (String, String, bool, bool) {
        ("main".into(), target.into(), set_upstream, force)
    }

    fn reject(harness: &Harness) {
        harness.fake.fail(
            "push",
            GitError::Rejected {
                message: "fetch first".into(),
            },
        );
    }

    #[test]
    fn opens_with_the_default_destination_and_pushes_nothing() {
        let harness = opened(true);
        let bridge = bridge(&harness);
        assert_eq!(bridge.get_branch(), "main");
        assert_eq!(bridge.get_name(), "main");
        assert_eq!(bridge.get_target(), "origin/main");
        assert_eq!(bridge.get_rows().row_count(), 3);
        assert!(!bridge.get_can_track());
        harness.operations.dialog_cancelled();
        assert!(!bridge.get_open());
        harness.operations.push_to_confirmed();
        harness.operations.push_to_create_confirmed();
        harness.operations.push_to_name_edited("late");
        assert!(!bridge.get_open());
        assert!(pushes(&harness).is_empty());
    }

    #[test]
    fn an_existing_branch_is_pushed_to_without_a_question() {
        let harness = opened(true);
        harness.operations.push_to_name_edited("dev");
        assert_eq!(bridge(&harness).get_rows().row_count(), 1);
        harness.operations.push_to_branch_picked(0);
        assert_eq!(bridge(&harness).get_name(), "develop");
        harness.operations.push_to_confirmed();
        assert!(!bridge(&harness).get_open());
        assert!(!bridge(&harness).get_create_open());
        assert_eq!(pushes(&harness), [pushed("origin/develop", false, false)]);
        let (message, arg, _) = last_toast(&harness);
        assert_eq!(
            (message, arg.as_str()),
            (ToastMessage::Pushed, "main → origin/develop")
        );
    }

    #[test]
    fn a_missing_branch_is_created_only_after_asking() {
        let harness = opened(true);
        harness.operations.push_to_name_edited("release/1.2");
        harness.operations.push_to_track_toggled(true);
        assert!(bridge(&harness).get_creates());
        harness.operations.push_to_confirmed();
        assert!(bridge(&harness).get_create_open());
        assert_eq!(bridge(&harness).get_target(), "origin/release/1.2");
        assert!(pushes(&harness).is_empty());

        // Cancelling goes back with everything kept.
        harness.operations.push_to_create_cancelled();
        assert!(!bridge(&harness).get_create_open());
        assert!(bridge(&harness).get_open());
        assert_eq!(bridge(&harness).get_name(), "release/1.2");
        assert!(bridge(&harness).get_track());
        assert!(pushes(&harness).is_empty());

        harness.operations.push_to_confirmed();
        harness.operations.push_to_create_confirmed();
        assert!(!bridge(&harness).get_open());
        assert!(!bridge(&harness).get_create_open());
        assert_eq!(
            pushes(&harness),
            [pushed("origin/release/1.2", true, false)]
        );
    }

    #[test]
    fn unusable_names_are_not_pushed() {
        let harness = opened(true);
        harness.operations.push_to_name_edited("develop/x");
        harness.operations.push_to_confirmed();
        assert!(bridge(&harness).get_open());
        assert!(!bridge(&harness).get_create_open());
        assert_eq!(bridge(&harness).get_clash(), "develop");
        assert!(pushes(&harness).is_empty());
    }

    #[test]
    fn a_rejected_push_elsewhere_offers_only_force_push_to_the_same_place() {
        let harness = opened(true);
        harness.operations.push_to_name_edited("develop");
        reject(&harness);
        harness.operations.push_to_confirmed();
        let (message, arg, actions) = last_toast(&harness);
        assert_eq!(
            (message, arg.as_str()),
            (ToastMessage::PushToRejected, "origin/develop")
        );
        assert_eq!(
            actions,
            [ToastActionKind::ForcePush, ToastActionKind::Dismiss]
        );
        pick(&harness, ToastActionKind::ForcePush);
        assert_eq!(harness.window.get_confirm().arg, "origin/develop");
        harness.confirmations.accept(false);
        assert_eq!(
            pushes(&harness).last(),
            Some(&pushed("origin/develop", false, true))
        );
    }

    #[test]
    fn a_rejected_push_to_the_upstream_offers_pull() {
        let harness = opened(true);
        reject(&harness);
        harness.operations.push_to_confirmed();
        let (message, _, actions) = last_toast(&harness);
        assert_eq!(message, ToastMessage::PushRejected);
        assert_eq!(actions[0], ToastActionKind::Pull);
    }

    #[test]
    fn retry_pushes_to_the_same_destination() {
        let harness = opened(false);
        harness.operations.push_to_name_edited("develop");
        harness.fake.fail("push", GitError::GitNotFound);
        harness.operations.push_to_confirmed();
        assert_eq!(last_toast(&harness).0, ToastMessage::PushFailed);
        pick(&harness, ToastActionKind::Retry);
        let expected = pushed("origin/develop", true, false);
        assert_eq!(pushes(&harness), [expected.clone(), expected]);
    }

    #[test]
    fn the_profile_of_the_destination_asks_too() {
        let harness = opened(true);
        harness.operations.set_profile_lookup(Rc::new(|branch| {
            (branch == "develop").then(|| {
                BranchProfile::new(
                    "develop",
                    "Shared",
                    "#d32f2f",
                    ProfileIcon::Warning,
                    "",
                    true,
                )
                .expect("valid profile")
            })
        }));
        harness.operations.push_to_name_edited("develop");
        harness.operations.push_to_confirmed();
        let profile = harness.window.global::<ProfileBridge>();
        assert!(profile.get_push_confirm_open());
        assert_eq!(profile.get_push_branch(), "main → origin/develop");
        assert!(pushes(&harness).is_empty());
        harness.operations.push_confirmed();
        assert_eq!(pushes(&harness), [pushed("origin/develop", false, false)]);
    }

    #[test]
    fn unreadable_configuration_still_opens_the_dialog() {
        let harness = harness();
        harness.fake.fail("push-config", GitError::GitNotFound);
        harness.operations.action(ToolbarAction::PushTo);
        assert_eq!(bridge(&harness).get_target(), "origin/main");
        harness.operations.push_to_remote_picked(0);
        assert!(bridge(&harness).get_open());
    }

    /// Push to… opens nothing for the fixture repository after `change`.
    fn assert_stays_closed(change: impl FnOnce(&mut cherry_git_domain::RepositorySnapshot)) {
        let mut snapshot = crate::presenters::fixtures::fixture_snapshot();
        change(&mut snapshot);
        let harness = crate::operation_controller::tests::harness_with(Some(snapshot));
        harness.operations.action(ToolbarAction::PushTo);
        assert!(!bridge(&harness).get_open());
    }

    #[test]
    fn a_detached_head_opens_nothing() {
        assert_stays_closed(|snapshot| snapshot.head = Head::Detached("5d02e7a".into()));
    }

    #[test]
    fn a_repository_without_remotes_opens_nothing() {
        assert_stays_closed(|snapshot| snapshot.remotes.clear());
    }
}
