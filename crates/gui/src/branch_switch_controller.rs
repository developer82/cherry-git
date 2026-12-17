//! The toolbar's branch menu and switching branches.
//!
//! Flow: opening the menu lists the open repository's branches (filtered as
//! the user searches). Picking one checks the uncommitted changes on the
//! worker; with none the switch starts at once, otherwise the switch-branch
//! dialog asks whether to cancel, carry them over (when git allows it), or
//! stash them first. The outcome is shown as a toast and the repository is
//! reloaded.
//!
//! Checkout in a history row's context menu takes the same path for a
//! commit (detached `HEAD`), and Checkout in a sidebar branch's context
//! menu for that local branch, or for that remote branch (switching to its
//! local branch, created to track it when missing).
//!
//! Thread ownership: the [`BranchSwitchController`] and its state live on
//! the UI thread (Slint callbacks and futures run by the injected local
//! spawner). Git work runs on the [`RepositoryWorker`]; no lock is held
//! across work or UI updates.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use cherry_git_application::{PrepareBranchSwitch, SwitchBranch, SwitchCheck};
use cherry_git_domain::{BranchTarget, Head, SwitchKind, SwitchMode};

use crate::bindings::{SwitchPrompt, apply_branch_menu, apply_switch_prompt, apply_toolbar};
use crate::presenters::{BranchRow, present_branch_menu};
use crate::repository_controller::{LocalSpawner, RepositoryController};
use crate::repository_worker::RepositoryWorker;
use crate::toast_controller::ToastController;
use crate::ui::MainWindow;
use crate::view_models::{
    ToastActionKind, ToastIcon, ToastMessage, ToastViewModel, ToolbarViewModel,
};

/// Construction parameters for [`BranchSwitchController`].
pub(crate) struct BranchSwitchParts {
    pub window: slint::Weak<MainWindow>,
    pub prepare: PrepareBranchSwitch,
    pub switch: SwitchBranch,
    pub repository: Rc<RepositoryController>,
    pub toasts: Rc<ToastController>,
    pub worker: Rc<RepositoryWorker>,
    pub spawn: LocalSpawner,
    /// Shared with the toolbar callbacks and the repository controller.
    pub toolbar: Rc<RefCell<ToolbarViewModel>>,
}

/// A switch waiting for the user's answer in the switch-branch dialog.
struct PendingSwitch {
    root: PathBuf,
    target: BranchTarget,
    kind: SwitchKind,
}

#[derive(Default)]
struct BranchSwitchState {
    /// Branch each menu row stands for.
    targets: Vec<Option<BranchTarget>>,
    pending: Option<PendingSwitch>,
    /// Whether a check or switch is running (further picks are ignored).
    busy: bool,
}

/// Whether `kind` would switch to what `head` already has checked out.
fn is_checked_out(kind: &SwitchKind, head: &Head) -> bool {
    match (kind, head) {
        (SwitchKind::Existing(name), head) => head.branch_name() == Some(name.as_str()),
        (SwitchKind::Detach { commit, .. }, Head::Detached(current)) => commit == current,
        _ => false,
    }
}

/// UI-thread handle for the branch menu and switching; see the module
/// documentation.
pub(crate) struct BranchSwitchController {
    parts: BranchSwitchParts,
    state: RefCell<BranchSwitchState>,
}

impl BranchSwitchController {
    pub(crate) fn new(parts: BranchSwitchParts) -> Rc<Self> {
        Rc::new(Self {
            parts,
            state: RefCell::default(),
        })
    }

    /// The menu is opening: list every branch (no search yet).
    pub(crate) fn menu_opened(&self) {
        self.show_menu("");
    }

    /// The search text changed: list the matching branches.
    pub(crate) fn search_changed(&self, query: &str) {
        self.show_menu(query);
    }

    fn show_menu(&self, query: &str) {
        let (menu, targets) = self
            .parts
            .repository
            .with_snapshot(|snapshot| present_branch_menu(snapshot, query));
        self.state.borrow_mut().targets = targets;
        if let Some(window) = self.parts.window.upgrade() {
            apply_branch_menu(&window, &menu);
        }
    }

    /// The user picked menu row `index`. The checked-out branch, titles,
    /// and picks while another switch runs do nothing.
    pub(crate) fn picked(self: &Rc<Self>, index: usize) {
        let target = self.state.borrow().targets.get(index).cloned().flatten();
        if let Some(target) = target {
            self.start(target);
        }
    }

    /// The user chose Checkout on history row `index`. The working-tree row
    /// and the commit already checked out (detached) do nothing.
    pub(crate) fn checkout_commit(self: &Rc<Self>, index: usize) {
        if let Some((id, short_id)) = self.parts.repository.commit_ids(index) {
            self.start(BranchTarget::Commit { id, short_id });
        }
    }

    /// The user chose Checkout on the local branch on row `row` of the
    /// sidebar's Branches section. The branch already checked out (and a
    /// folder row) does nothing.
    pub(crate) fn checkout_branch(self: &Rc<Self>, row: usize) {
        let Some(index) = self.parts.repository.branch_at_row(row) else {
            return;
        };
        let name = self.parts.repository.with_snapshot(|snapshot| {
            snapshot?
                .local_branches
                .get(index)
                .map(|branch| branch.name.clone())
        });
        if let Some(name) = name {
            self.start(BranchTarget::Local(name));
        }
    }

    /// The user chose Checkout on the remote branch on row `row` of the
    /// sidebar's Remotes section: switches to the local branch of the same
    /// name, creating one that tracks it if there is none. A folder row (and
    /// a branch whose local branch is already checked out) does nothing.
    pub(crate) fn checkout_remote_branch(self: &Rc<Self>, row: usize) {
        let Some(BranchRow::Branch(index)) = self.parts.repository.remote_row(row) else {
            return;
        };
        let name = self.parts.repository.with_snapshot(|snapshot| {
            snapshot?
                .remote_branches
                .get(index)
                .map(|branch| branch.name.clone())
        });
        if let Some(name) = name {
            self.start(BranchTarget::Remote(name));
        }
    }

    /// Checks the changes for switching to `target`, then switches or asks.
    fn start(self: &Rc<Self>, target: BranchTarget) {
        let Some((root, local_branches)) = self.parts.repository.with_snapshot(|snapshot| {
            let snapshot = snapshot?;
            let kind = target.resolve(&snapshot.local_branches);
            (!is_checked_out(&kind, &snapshot.head))
                .then(|| (snapshot.root.clone(), snapshot.local_branches.clone()))
        }) else {
            return;
        };
        if !self.begin() {
            return;
        }
        let prepare = self.parts.prepare.clone();
        let check_target = target.clone();
        let check_root = root.clone();
        let result = self
            .parts
            .worker
            .run(move || prepare.execute(&check_root, &check_target, &local_branches));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            match result.await {
                Some(Ok(check)) => this.checked(root, target, check),
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not check changes before switching branch"
                    );
                    this.end();
                    this.parts.toasts.show(
                        ToastViewModel::new(
                            ToastMessage::BranchCheckFailed,
                            target.local_name(),
                            ToastIcon::Error,
                        ),
                        None,
                    );
                }
                None => this.end(),
            }
        }));
    }

    fn checked(self: &Rc<Self>, root: PathBuf, target: BranchTarget, check: SwitchCheck) {
        if check.is_clean() {
            self.state.borrow_mut().busy = false;
            self.switch(root, target, check.kind, SwitchMode::Plain);
            return;
        }
        let prompt = SwitchPrompt {
            branch: check.kind.branch_name().to_owned(),
            changed_files: check.changed_files,
            blocked_files: check.blocked_files,
        };
        self.state.borrow_mut().pending = Some(PendingSwitch {
            root,
            target,
            kind: check.kind,
        });
        self.end();
        if let Some(window) = self.parts.window.upgrade() {
            apply_switch_prompt(&window, Some(&prompt));
        }
    }

    /// The user answered the switch-branch dialog with `mode`.
    pub(crate) fn confirmed(self: &Rc<Self>, mode: SwitchMode) {
        let pending = self.state.borrow_mut().pending.take();
        self.close_prompt();
        if let Some(PendingSwitch { root, target, kind }) = pending {
            self.switch(root, target, kind, mode);
        }
    }

    /// The user cancelled the switch-branch dialog.
    pub(crate) fn cancelled(&self) {
        self.state.borrow_mut().pending = None;
        self.close_prompt();
    }

    fn close_prompt(&self) {
        if let Some(window) = self.parts.window.upgrade() {
            apply_switch_prompt(&window, None);
        }
    }

    /// Switches in the background, then reloads the repository and reports
    /// the outcome. A failure offers to try again.
    fn switch(
        self: &Rc<Self>,
        root: PathBuf,
        target: BranchTarget,
        kind: SwitchKind,
        mode: SwitchMode,
    ) {
        if !self.begin() {
            return;
        }
        let command = self.parts.switch.clone();
        let (switch_root, switch_kind) = (root.clone(), kind.clone());
        let result = self
            .parts
            .worker
            .run(move || command.execute(&switch_root, &switch_kind, mode));
        let this = Rc::clone(self);
        (self.parts.spawn)(Box::pin(async move {
            let outcome = result.await;
            this.end();
            match outcome {
                Some(Ok(outcome)) => {
                    let message = if outcome.stashed {
                        ToastMessage::BranchSwitchedAfterStash
                    } else {
                        ToastMessage::BranchSwitched
                    };
                    this.parts.toasts.show(
                        ToastViewModel::new(message, outcome.branch, ToastIcon::Success)
                            .dismissable(),
                        None,
                    );
                }
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        branch = kind.branch_name(),
                        "could not switch branch"
                    );
                    this.offer_retry(target, kind.branch_name());
                }
                None => return,
            }
            // Shows the new branch, or what a partial failure left behind
            // (e.g. changes stashed but the switch refused).
            this.parts.repository.open(root);
        }));
    }

    /// Reports a failed switch to `branch`, offering to try again. Trying
    /// again starts over with the change check: a failed stash-first switch
    /// may already have stashed the changes.
    fn offer_retry(self: &Rc<Self>, target: BranchTarget, branch: &str) {
        let toast = ToastViewModel::new(ToastMessage::BranchSwitchFailed, branch, ToastIcon::Error)
            .with_actions(vec![ToastActionKind::Retry, ToastActionKind::Dismiss]);
        let weak = Rc::downgrade(self);
        self.parts.toasts.show(
            toast,
            Some(Box::new(move |action| {
                if action == ToastActionKind::Retry
                    && let Some(this) = weak.upgrade()
                {
                    this.start(target.clone());
                }
            })),
        );
    }

    /// Marks work as running; `false` when some already is.
    fn begin(&self) -> bool {
        let mut state = self.state.borrow_mut();
        if state.busy {
            return false;
        }
        state.busy = true;
        drop(state);
        self.set_switching(true);
        true
    }

    fn end(&self) {
        self.state.borrow_mut().busy = false;
        self.set_switching(false);
    }

    fn set_switching(&self, switching: bool) {
        let mut toolbar = self.parts.toolbar.borrow_mut();
        toolbar.switching_branch = switching;
        if let Some(window) = self.parts.window.upgrade() {
            apply_toolbar(&window, &toolbar);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Arc;
    use std::task::{Context, Poll, Waker};

    use slint::Model;

    use super::*;
    use crate::presenters::fixtures::fixture_snapshot;
    use crate::presenters::initial_toolbar;
    use crate::repository_controller::ControllerParts;
    use crate::repository_controller::tests::{
        FixtureCheckout, FixtureGit, immediate_spawner, parts_with_services, services_with,
    };
    use crate::toast_controller::tests::window;
    use crate::ui::BranchMenuRowKind as SlintRowKind;

    // Fixture menu rows (no search): 0 title, 1 feature/agent-panel,
    // 2 fix/rebase-conflict, 3 main (current), 4 release/2.4, 5 title,
    // 6 origin/develop, 7 origin/feature/agent-panel, 8 origin/main.
    const FEATURE: usize = 1;
    const MAIN: usize = 3;
    const ORIGIN_DEVELOP: usize = 6;
    const ORIGIN_MAIN: usize = 8;

    struct Harness {
        window: MainWindow,
        checkout: Arc<FixtureCheckout>,
        toasts: Rc<ToastController>,
        toolbar: Rc<RefCell<ToolbarViewModel>>,
        controller: Rc<BranchSwitchController>,
    }

    fn harness_with(checkout: FixtureCheckout, spawn: LocalSpawner) -> Harness {
        harness_for(checkout, spawn, FixtureGit::default())
    }

    /// [`harness_with`] reading the repository from `git`.
    fn harness_for(checkout: FixtureCheckout, spawn: LocalSpawner, git: FixtureGit) -> Harness {
        let window = window();
        let checkout = Arc::new(checkout);
        let services = services_with(Arc::new(git), Arc::clone(&checkout));
        let toolbar = Rc::new(RefCell::new(initial_toolbar()));
        let repository = RepositoryController::new(ControllerParts {
            toolbar: Rc::clone(&toolbar),
            ..parts_with_services(&window, services.clone())
        });
        repository.open(fixture_snapshot().root);
        let toasts = ToastController::new(&window);
        let controller = BranchSwitchController::new(BranchSwitchParts {
            window: slint::ComponentHandle::as_weak(&window),
            prepare: services.prepare_branch_switch,
            switch: services.switch_branch,
            repository,
            toasts: Rc::clone(&toasts),
            worker: Rc::new(RepositoryWorker::inline()),
            spawn,
            toolbar: Rc::clone(&toolbar),
        });
        controller.menu_opened();
        Harness {
            window,
            checkout,
            toasts,
            toolbar,
            controller,
        }
    }

    fn harness(checkout: FixtureCheckout) -> Harness {
        harness_with(checkout, immediate_spawner())
    }

    fn dirty(blocked: bool) -> FixtureCheckout {
        FixtureCheckout {
            changed: vec!["notes.md".into(), "src/app.rs".into()],
            differing: if blocked {
                vec!["src/app.rs".into()]
            } else {
                vec!["README.md".into()]
            },
            ..FixtureCheckout::default()
        }
    }

    fn toast_messages(harness: &Harness) -> Vec<(ToastMessage, String)> {
        harness
            .toasts
            .toasts()
            .into_iter()
            .map(|toast| (toast.message, toast.arg))
            .collect()
    }

    #[test]
    fn opening_the_menu_lists_branches_and_search_filters_them() {
        let harness = harness(FixtureCheckout::default());
        let rows = harness.window.get_branch_rows();
        assert_eq!(rows.row_count(), 9);
        let main = rows.row_data(MAIN).unwrap();
        assert_eq!(main.label, "main");
        assert!(main.current);
        assert_eq!(rows.row_data(0).unwrap().kind, SlintRowKind::LocalHeader);

        harness.controller.search_changed("AGENT");
        let labels: Vec<_> = harness
            .window
            .get_branch_rows()
            .iter()
            .map(|row| row.label.to_string())
            .collect();
        assert_eq!(
            labels,
            ["", "feature/agent-panel", "", "origin/feature/agent-panel"]
        );
        // Rows now refer to the filtered list.
        harness.controller.picked(1);
        assert_eq!(harness.checkout.calls(), ["switch feature/agent-panel"]);
    }

    #[test]
    fn picking_the_current_branch_or_a_title_does_nothing() {
        let harness = harness(FixtureCheckout::default());
        for index in [0, MAIN, ORIGIN_MAIN, 99] {
            harness.controller.picked(index);
        }
        assert!(harness.checkout.calls().is_empty());
        assert!(harness.toasts.toasts().is_empty());
    }

    #[test]
    fn clean_switch_reports_success_and_ends_busy() {
        let harness = harness(FixtureCheckout::default());
        harness.controller.picked(FEATURE);
        assert_eq!(harness.checkout.calls(), ["switch feature/agent-panel"]);
        assert_eq!(
            toast_messages(&harness),
            [(
                ToastMessage::BranchSwitched,
                "feature/agent-panel".to_owned()
            )]
        );
        assert!(harness.toasts.toasts()[0].auto_dismiss);
        assert!(!harness.toolbar.borrow().switching_branch);
        assert!(!harness.window.get_switching_branch());
        assert!(!harness.window.get_switch_prompt_open());
    }

    #[test]
    fn remote_branch_gets_a_tracking_branch() {
        let harness = harness(FixtureCheckout::default());
        harness.controller.picked(ORIGIN_DEVELOP);
        assert_eq!(harness.checkout.calls(), ["track origin/develop develop"]);
        assert_eq!(
            toast_messages(&harness),
            [(ToastMessage::BranchSwitched, "develop".to_owned())]
        );
    }

    #[test]
    fn changes_ask_first_and_switching_carries_them_over() {
        let harness = harness(dirty(false));
        harness.controller.picked(FEATURE);
        assert!(harness.window.get_switch_prompt_open());
        let prompt = harness.window.get_switch_prompt();
        assert_eq!(prompt.branch, "feature/agent-panel");
        assert_eq!(prompt.changed_files, 2);
        assert_eq!(prompt.blocked_count, 0);
        assert!(!harness.window.get_switching_branch(), "idle while asking");

        harness.controller.confirmed(SwitchMode::Plain);
        assert!(!harness.window.get_switch_prompt_open());
        assert_eq!(
            harness.checkout.calls(),
            [
                "diff refs/heads/feature/agent-panel",
                "switch feature/agent-panel"
            ]
        );
        // Answering again does nothing.
        harness.controller.confirmed(SwitchMode::Plain);
        assert_eq!(harness.checkout.calls().len(), 2);
    }

    #[test]
    fn blocking_changes_can_be_stashed_first() {
        let harness = harness(dirty(true));
        harness.controller.picked(FEATURE);
        let prompt = harness.window.get_switch_prompt();
        assert_eq!(prompt.blocked_count, 1);
        assert_eq!(prompt.blocked_files.row_data(0).unwrap(), "src/app.rs");

        harness.controller.confirmed(SwitchMode::StashFirst);
        assert_eq!(
            harness.checkout.calls(),
            [
                "diff refs/heads/feature/agent-panel",
                "stash",
                "switch feature/agent-panel"
            ]
        );
        assert_eq!(
            toast_messages(&harness),
            [(
                ToastMessage::BranchSwitchedAfterStash,
                "feature/agent-panel".to_owned()
            )]
        );
    }

    #[test]
    fn cancelling_switches_nothing() {
        let harness = harness(dirty(true));
        harness.controller.picked(FEATURE);
        harness.controller.cancelled();
        assert!(!harness.window.get_switch_prompt_open());
        harness.controller.confirmed(SwitchMode::Plain);
        assert_eq!(
            harness.checkout.calls(),
            ["diff refs/heads/feature/agent-panel"]
        );
    }

    #[test]
    fn failed_check_is_reported_and_switches_nothing() {
        let checkout = FixtureCheckout::default();
        *checkout.fail.lock().unwrap() = Some("status");
        let harness = harness(checkout);
        harness.controller.picked(ORIGIN_DEVELOP);
        assert!(harness.checkout.calls().is_empty());
        let toasts = harness.toasts.toasts();
        assert_eq!(toasts[0].message, ToastMessage::BranchCheckFailed);
        assert_eq!(toasts[0].arg, "develop");
        assert!(!toasts[0].auto_dismiss, "stays until closed");
        assert!(!harness.window.get_switching_branch());
    }

    #[test]
    fn failed_switch_offers_retry_which_checks_again() {
        let checkout = FixtureCheckout::default();
        *checkout.fail.lock().unwrap() = Some("switch");
        let harness = harness(checkout);
        harness.controller.picked(FEATURE);
        let failed = harness.toasts.toasts()[0].clone();
        assert_eq!(failed.message, ToastMessage::BranchSwitchFailed);
        assert_eq!(
            failed.actions,
            [ToastActionKind::Retry, ToastActionKind::Dismiss]
        );

        *harness.checkout.fail.lock().unwrap() = None;
        harness.toasts.invoke(failed.id, ToastActionKind::Retry);
        assert_eq!(
            harness.checkout.calls(),
            ["switch feature/agent-panel", "switch feature/agent-panel"]
        );
        assert_eq!(
            harness.toasts.toasts().last().unwrap().message,
            ToastMessage::BranchSwitched
        );
    }

    #[test]
    fn dismissing_a_failed_switch_does_not_retry() {
        let checkout = FixtureCheckout::default();
        *checkout.fail.lock().unwrap() = Some("track");
        let harness = harness(checkout);
        harness.controller.picked(ORIGIN_DEVELOP);
        let id = harness.toasts.toasts()[0].id;
        harness.toasts.invoke(id, ToastActionKind::Dismiss);
        assert_eq!(harness.checkout.calls(), ["track origin/develop develop"]);
    }

    fn detach(commit: &str) -> SwitchKind {
        SwitchKind::Detach {
            commit: commit.to_owned(),
            short_id: commit[..3].to_owned(),
        }
    }

    #[test]
    fn only_the_checked_out_branch_or_commit_counts_as_current() {
        let main = SwitchKind::Existing("main".into());
        assert!(is_checked_out(&main, &Head::Branch("main".into())));
        assert!(is_checked_out(&main, &Head::Unborn("main".into())));
        assert!(!is_checked_out(&main, &Head::Branch("dev".into())));
        assert!(!is_checked_out(&main, &Head::Detached("abcd".into())));
        let track = SwitchKind::Track {
            remote: "origin/main".into(),
            local: "main".into(),
        };
        assert!(!is_checked_out(&track, &Head::Branch("main".into())));
        assert!(is_checked_out(
            &detach("abcd"),
            &Head::Detached("abcd".into())
        ));
        assert!(!is_checked_out(
            &detach("abcd"),
            &Head::Detached("ef01".into())
        ));
        assert!(!is_checked_out(
            &detach("abcd"),
            &Head::Branch("abcd".into())
        ));
    }

    /// Full and abbreviated ids of fixture history row `index`.
    fn row_ids(index: usize) -> (String, String) {
        let commit = &fixture_snapshot().commits[index - 1];
        (commit.id.clone(), commit.short_id.clone())
    }

    #[test]
    fn checkout_on_a_commit_row_detaches_at_it() {
        let harness = harness(FixtureCheckout::default());
        let (id, short_id) = row_ids(3);
        harness.controller.checkout_commit(3);
        assert_eq!(harness.checkout.calls(), [format!("detach {id}")]);
        assert_eq!(
            toast_messages(&harness),
            [(ToastMessage::BranchSwitched, short_id)]
        );
    }

    #[test]
    fn checkout_with_blocking_changes_asks_and_can_stash_first() {
        let harness = harness(dirty(true));
        let (id, short_id) = row_ids(2);
        harness.controller.checkout_commit(2);
        let prompt = harness.window.get_switch_prompt();
        assert_eq!(prompt.branch, short_id.as_str());
        assert_eq!(prompt.blocked_count, 1);
        harness.controller.confirmed(SwitchMode::StashFirst);
        assert_eq!(
            harness.checkout.calls(),
            [
                format!("diff {id}"),
                "stash".to_owned(),
                format!("detach {id}")
            ]
        );
    }

    #[test]
    fn checkout_on_the_working_tree_or_a_missing_row_does_nothing() {
        let harness = harness(FixtureCheckout::default());
        harness.controller.checkout_commit(0);
        harness.controller.checkout_commit(10_000);
        assert!(harness.checkout.calls().is_empty());
        assert!(harness.toasts.toasts().is_empty());
    }

    #[test]
    fn checkout_on_a_sidebar_branch_switches_to_it() {
        let harness = harness(FixtureCheckout::default());
        // Sidebar branch 1 of the fixture.
        harness.controller.checkout_branch(1);
        assert_eq!(harness.checkout.calls(), ["switch fix/rebase-conflict"]);
        assert_eq!(
            toast_messages(&harness),
            [(
                ToastMessage::BranchSwitched,
                "fix/rebase-conflict".to_owned()
            )]
        );
    }

    #[test]
    fn checkout_in_branch_folders_uses_the_row_of_the_branch() {
        let harness = harness(FixtureCheckout::default());
        let repository = &harness.controller.parts.repository;
        repository.set_branch_layout(cherry_git_domain::BranchLayout::Folders);
        // Rows: 0 feature, 1 agent-panel, 2 fix, 3 rebase-conflict, ...
        harness.controller.checkout_branch(2);
        assert!(harness.checkout.calls().is_empty(), "a folder does nothing");
        harness.controller.checkout_branch(3);
        assert_eq!(harness.checkout.calls(), ["switch fix/rebase-conflict"]);
    }

    #[test]
    fn checkout_on_a_sidebar_branch_with_blocking_changes_asks_first() {
        let harness = harness(dirty(true));
        harness.controller.checkout_branch(0);
        assert_eq!(
            harness.window.get_switch_prompt().branch,
            "feature/agent-panel"
        );
        assert!(
            !harness
                .checkout
                .calls()
                .iter()
                .any(|call| call.starts_with("switch"))
        );
        harness.controller.cancelled();
        assert!(
            !harness
                .checkout
                .calls()
                .iter()
                .any(|call| call.starts_with("switch"))
        );
    }

    #[test]
    fn checkout_on_the_current_or_a_missing_sidebar_branch_does_nothing() {
        let harness = harness(FixtureCheckout::default());
        let current = fixture_snapshot()
            .local_branches
            .iter()
            .position(|branch| branch.name == "main")
            .unwrap();
        harness.controller.checkout_branch(current);
        harness.controller.checkout_branch(10_000);
        assert!(harness.checkout.calls().is_empty());
        assert!(harness.toasts.toasts().is_empty());
    }

    /// Row of remote branch `name` in the flat Remotes section.
    fn remote_row_of(name: &str) -> usize {
        fixture_snapshot()
            .remote_branches
            .iter()
            .position(|branch| branch.name == name)
            .unwrap()
    }

    #[test]
    fn checkout_on_a_remote_branch_creates_a_tracking_branch() {
        let harness = harness(FixtureCheckout::default());
        let row = remote_row_of("origin/develop");
        harness.controller.checkout_remote_branch(row);
        assert_eq!(harness.checkout.calls(), ["track origin/develop develop"]);
        assert_eq!(
            toast_messages(&harness),
            [(ToastMessage::BranchSwitched, "develop".to_owned())]
        );
    }

    #[test]
    fn checkout_on_a_remote_branch_uses_its_existing_local_branch() {
        let mut snapshot = fixture_snapshot();
        let mut existing = snapshot.local_branches[0].clone();
        existing.name = "develop".to_owned();
        snapshot.local_branches.push(existing);
        let harness = harness_for(
            FixtureCheckout::default(),
            immediate_spawner(),
            FixtureGit {
                snapshot: std::sync::Mutex::new(Some(snapshot)),
                ..FixtureGit::default()
            },
        );
        let row = remote_row_of("origin/develop");
        harness.controller.checkout_remote_branch(row);
        assert_eq!(harness.checkout.calls(), ["switch develop"]);
    }

    #[test]
    fn checkout_on_a_remote_folder_a_missing_row_or_the_current_branch_does_nothing() {
        let harness = harness(FixtureCheckout::default());
        let current = remote_row_of("origin/main");
        harness.controller.checkout_remote_branch(current);
        harness.controller.checkout_remote_branch(10_000);
        let repository = &harness.controller.parts.repository;
        repository.set_branch_layout(cherry_git_domain::BranchLayout::Folders);
        // Row 0 is the remote's folder.
        harness.controller.checkout_remote_branch(0);
        assert!(harness.checkout.calls().is_empty());
        assert!(harness.toasts.toasts().is_empty());
    }

    /// Futures waiting to be run by the test.
    type Deferred = Rc<RefCell<Vec<Pin<Box<dyn Future<Output = ()>>>>>>;

    fn run_deferred(deferred: &Deferred) {
        let futures: Vec<_> = deferred.borrow_mut().drain(..).collect();
        for mut future in futures {
            let mut context = Context::from_waker(Waker::noop());
            assert!(future.as_mut().poll(&mut context) == Poll::Ready(()));
        }
    }

    #[test]
    fn picks_while_a_switch_runs_are_ignored() {
        let deferred: Deferred = Rc::default();
        let queue = Rc::clone(&deferred);
        let spawn: LocalSpawner = Rc::new(move |future| queue.borrow_mut().push(future));
        let harness = harness_with(FixtureCheckout::default(), spawn);
        harness.controller.picked(FEATURE);
        assert!(harness.window.get_switching_branch());
        harness.controller.picked(ORIGIN_DEVELOP);
        // Check finished → switch starts; its result is applied next.
        run_deferred(&deferred);
        run_deferred(&deferred);
        assert_eq!(harness.checkout.calls(), ["switch feature/agent-panel"]);
        assert!(!harness.window.get_switching_branch());
    }
}
