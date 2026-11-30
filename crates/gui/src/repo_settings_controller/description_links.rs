//! The description links page of the repository settings dialog: the
//! saved rules, the editor's live checks and preview, and saving,
//! moving, and removing rules.
//!
//! Runs on the UI thread like the rest of [`RepoSettingsController`];
//! saving runs on the repository worker.

use std::rc::Rc;

use cherry_git_application::{ApplicationError, DescriptionLinkChange, DescriptionLinksSnapshot};
use cherry_git_domain::{DescriptionLinkError, DescriptionLinks};
use slint::ComponentHandle;

use super::RepoSettingsController;
use crate::bindings::{apply_description_links, apply_link_draft, close_link_editor};
use crate::presenters::{LinkDraft, present_description_link_rows, present_link_draft};
use crate::ui::RepoSettingsBridge;
use crate::view_models::{LinkDraftView, ToastIcon, ToastMessage, ToastViewModel};

impl RepoSettingsController {
    /// Shows loaded description links in the commit details and the
    /// dialog.
    pub(super) fn show_description_links(
        &self,
        result: Result<DescriptionLinksSnapshot, ApplicationError>,
    ) {
        match result {
            Ok(snapshot) => self.set_description_links(snapshot.links),
            Err(error) => tracing::warn!(
                error = &error as &dyn std::error::Error,
                "could not read the description links"
            ),
        }
    }

    /// Clears the links (no repository is open).
    pub(super) fn clear_description_links(&self) {
        self.set_description_links(DescriptionLinks::default());
    }

    fn set_description_links(&self, links: DescriptionLinks) {
        if let Some(window) = self.window.upgrade() {
            apply_description_links(&window, &present_description_link_rows(&links));
        }
        self.repository.set_description_links(links);
    }

    /// A field of the description link editor changed: checks the rule and
    /// shows what it links in the sample text.
    pub(crate) fn link_edited(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let bridge = window.global::<RepoSettingsBridge>();
        let (name, pattern, url, sample) = (
            bridge.get_link_name(),
            bridge.get_link_pattern(),
            bridge.get_link_url(),
            bridge.get_link_sample(),
        );
        let draft = LinkDraft {
            name: &name,
            pattern: &pattern,
            url: &url,
            sample: &sample,
        };
        let editing = usize::try_from(bridge.get_link_editor()).ok();
        let view = present_link_draft(&self.repository.description_links(), editing, &draft);
        apply_link_draft(&window, &view);
    }

    /// Saves the edited rule (new when the editor is for a new rule).
    pub(crate) fn link_saved(self: &Rc<Self>) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let bridge = window.global::<RepoSettingsBridge>();
        let name = bridge.get_link_name().to_string();
        let pattern = bridge.get_link_pattern().to_string();
        let url = bridge.get_link_url().to_string();
        let change = match usize::try_from(bridge.get_link_editor()) {
            Ok(index) => DescriptionLinkChange::Update {
                index,
                name,
                pattern,
                url,
            },
            Err(_) if bridge.get_link_editor() == -1 => {
                DescriptionLinkChange::Add { name, pattern, url }
            }
            Err(_) => return,
        };
        self.change_links(change, true);
    }

    /// Removes rule `index`.
    pub(crate) fn link_removed(self: &Rc<Self>, index: usize) {
        self.change_links(DescriptionLinkChange::Remove(index), false);
    }

    /// Moves rule `from` to position `to`.
    pub(crate) fn link_moved(self: &Rc<Self>, from: usize, to: usize) {
        self.change_links(DescriptionLinkChange::Move { from, to }, false);
    }

    /// Applies `change` in the background, then shows the new rules
    /// (closing the editor when `close_editor`) and reloads the repository
    /// (the staged file). A rejected rule shows its problem in the editor.
    fn change_links(self: &Rc<Self>, change: DescriptionLinkChange, close_editor: bool) {
        let Some(root) = self.state.borrow().root.clone() else {
            return;
        };
        self.state.borrow_mut().status.busy = true;
        self.show_dialog();
        let command = self.services.change_description_links.clone();
        let result = self.worker.run(move || command.execute(&root, &change));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await;
            this.state.borrow_mut().status.busy = false;
            match result {
                Some(Ok(links)) => {
                    this.set_description_links(links);
                    if close_editor && let Some(window) = this.window.upgrade() {
                        close_link_editor(&window);
                    }
                    this.repository.reload();
                }
                Some(Err(ApplicationError::DescriptionLink(DescriptionLinkError::Invalid(
                    problem,
                )))) => {
                    if let Some(window) = this.window.upgrade() {
                        apply_link_draft(
                            &window,
                            &LinkDraftView {
                                problem: Some(problem),
                                preview: Vec::new(),
                            },
                        );
                    }
                }
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not change the description links"
                    );
                    this.toasts.show(
                        ToastViewModel::new(ToastMessage::RepoSettingsFailed, "", ToastIcon::Error)
                            .dismissable(),
                        None,
                    );
                }
                None => tracing::warn!("description link change did not run"),
            }
            this.show_dialog();
        }));
    }
}
