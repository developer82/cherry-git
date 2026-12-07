//! Branch profiles: the Profiles page of the repository settings dialog
//! (adding and deleting profiles), the banner showing the checked-out
//! branch's profile, and the profile lookup used before pushing.
//!
//! Runs on the UI thread like the rest of [`RepoSettingsController`];
//! saving runs on the repository worker.

use std::rc::Rc;

use cherry_git_application::{
    ApplicationError, BranchProfileChange, BranchProfilesSnapshot, NewBranchProfile,
};
use cherry_git_domain::{BranchProfile, BranchProfileError, BranchProfiles, ProfileIcon};
use slint::{ComponentHandle, Model};

use super::RepoSettingsController;
use crate::bindings::{
    apply_profile_banner, apply_profile_draft, apply_profile_rows, close_profile_editor,
    open_profile_editor,
};
use crate::presenters::{
    ProfileDraft, checked_out_branch, present_profile_draft, present_profile_rows, profile_banner,
    profile_branch_choices, profile_swatches,
};
use crate::ui::RepoSettingsBridge;
use crate::view_models::{ProfileDraftView, ToastIcon, ToastMessage, ToastViewModel};

impl RepoSettingsController {
    /// Shows loaded branch profiles on the settings page and in the banner.
    pub(super) fn show_branch_profiles(
        &self,
        result: Result<BranchProfilesSnapshot, ApplicationError>,
    ) {
        match result {
            Ok(snapshot) => self.set_branch_profiles(snapshot.profiles),
            Err(error) => tracing::warn!(
                error = &error as &dyn std::error::Error,
                "could not read the branch profiles"
            ),
        }
    }

    /// Clears the profiles (no repository is open, or another one opened).
    pub(super) fn clear_branch_profiles(&self) {
        self.set_branch_profiles(BranchProfiles::default());
    }

    fn set_branch_profiles(&self, profiles: BranchProfiles) {
        self.state.borrow_mut().profiles = profiles;
        self.show_profiles();
    }

    /// Shows the profiles page rows and the banner for the checked-out
    /// branch (after a load, a change, or a reload of the repository).
    pub(super) fn show_profiles(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let (rows, choices, banner) = self.repository.with_snapshot(|snapshot| {
            let state = self.state.borrow();
            let branches = snapshot
                .map(|s| s.local_branches.as_slice())
                .unwrap_or_default();
            let branch = snapshot.and_then(checked_out_branch);
            (
                present_profile_rows(&state.profiles, branches),
                profile_branch_choices(&state.profiles, branches),
                profile_banner(&state.profiles, branch.as_deref()),
            )
        });
        apply_profile_rows(&window, &rows, &choices);
        apply_profile_banner(&window, banner.as_ref());
    }

    /// The profile of `branch`, if it has one.
    pub(crate) fn profile_for(&self, branch: &str) -> Option<BranchProfile> {
        self.state.borrow().profiles.for_branch(branch).cloned()
    }

    /// "Add profile": opens the editor with its fields reset.
    pub(crate) fn profile_editor_requested(&self) {
        self.show_profiles();
        if let Some(window) = self.window.upgrade() {
            open_profile_editor(&window, &profile_swatches());
        }
        self.profile_edited();
    }

    /// A field of the profile editor changed: checks the profile and shows
    /// how it will look.
    pub(crate) fn profile_edited(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let view = self.draft_view(&self.profile_draft(&window));
        apply_profile_draft(&window, &view);
    }

    /// Adds the edited profile.
    pub(crate) fn profile_added(self: &Rc<Self>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let draft = self.profile_draft(&window);
        self.change_profiles(BranchProfileChange::Add(draft), true);
    }

    /// Deletes the profile of `branch`.
    pub(crate) fn profile_removed(self: &Rc<Self>, branch: &str) {
        self.change_profiles(BranchProfileChange::Remove(branch.to_owned()), false);
    }

    /// Whether `draft` can be added, and how it will look.
    fn draft_view(&self, draft: &NewBranchProfile) -> ProfileDraftView {
        present_profile_draft(
            &self.state.borrow().profiles,
            &ProfileDraft {
                branch: &draft.branch,
                name: &draft.name,
                subject: &draft.subject,
                color: &draft.color,
                icon: draft.icon.index(),
                confirm_push: draft.confirm_push,
            },
        )
    }

    /// The editor's fields.
    fn profile_draft(&self, window: &crate::ui::MainWindow) -> NewBranchProfile {
        let bridge = window.global::<RepoSettingsBridge>();
        let branch = usize::try_from(bridge.get_profile_branch())
            .ok()
            .and_then(|index| bridge.get_profile_branches().row_data(index))
            .map(|item| item.label.to_string())
            .unwrap_or_default();
        NewBranchProfile {
            branch,
            name: bridge.get_profile_name().to_string(),
            color: bridge.get_profile_color().to_string(),
            icon: usize::try_from(bridge.get_profile_icon())
                .ok()
                .and_then(ProfileIcon::from_index)
                .unwrap_or_default(),
            subject: bridge.get_profile_subject().to_string(),
            confirm_push: bridge.get_profile_confirm_push(),
        }
    }

    /// Applies `change` in the background, then shows the new profiles
    /// (closing the editor when `close_editor`) and reloads the repository
    /// (the staged file). A rejected profile shows its problem in the
    /// editor.
    fn change_profiles(self: &Rc<Self>, change: BranchProfileChange, close_editor: bool) {
        let Some(root) = self.state.borrow().root.clone() else {
            return;
        };
        self.state.borrow_mut().status.busy = true;
        self.show_dialog();
        let command = self.services.change_branch_profiles.clone();
        let result = self.worker.run(move || command.execute(&root, &change));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await;
            this.state.borrow_mut().status.busy = false;
            match result {
                Some(Ok(profiles)) => {
                    this.set_branch_profiles(profiles);
                    if close_editor && let Some(window) = this.window.upgrade() {
                        close_profile_editor(&window);
                    }
                    this.repository.reload();
                }
                Some(Err(ApplicationError::BranchProfile(BranchProfileError::Invalid(
                    problem,
                )))) => {
                    if let Some(window) = this.window.upgrade() {
                        let mut view = this.draft_view(&this.profile_draft(&window));
                        view.problem = Some(problem);
                        apply_profile_draft(&window, &view);
                    }
                }
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not change the branch profiles"
                    );
                    this.toasts.show(
                        ToastViewModel::new(ToastMessage::RepoSettingsFailed, "", ToastIcon::Error)
                            .dismissable(),
                        None,
                    );
                }
                None => tracing::warn!("branch profile change did not run"),
            }
            this.show_dialog();
        }));
    }
}
