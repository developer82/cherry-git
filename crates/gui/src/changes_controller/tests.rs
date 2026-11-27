//! Tests for the Changes controller, with a working copy that applies
//! stage, unstage, and discard to its own list of files.

use std::sync::Mutex;

use cherry_git_application::{CommitOptions, WorkingCopy};
use cherry_git_domain::{
    ChangeSide, CommitMessage, DiffLine, DiffLineKind, EntryState, HunkId, WorkingDiff,
    WorkingTreeChanges, WorkingTreeEntry,
};
use slint::{ComponentHandle, Model};

use super::*;
use crate::operation_controller::tests::{Harness, harness_with, toasts};
use crate::presenters::fixtures::fixture_snapshot;
use crate::repository_controller::tests::{RecordingClipboard, immediate_spawner};
use crate::ui::{ActiveView, ChangeListKind, ChangesBridge, CommitBlock as SlintCommitBlock};

/// A call the fixture received.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Stage(Vec<String>),
    Unstage(Vec<String>),
    Discard(Vec<String>),
    Hunk(String, HunkAction),
    Commit(String, bool),
}

#[derive(Default)]
struct FixtureWorkingCopy {
    entries: Mutex<Vec<WorkingTreeEntry>>,
    calls: Mutex<Vec<Call>>,
    /// Failure for the next change or commit.
    fail: Mutex<Option<GitError>>,
    head_message: Mutex<Option<String>>,
}

fn hunk_id() -> HunkId {
    HunkId {
        header: "@@ -1 +1 @@".into(),
        body: "-old\n+new\n".into(),
    }
}

impl FixtureWorkingCopy {
    fn with(entries: Vec<WorkingTreeEntry>) -> Arc<Self> {
        let fixture = Self::default();
        *fixture.entries.lock().unwrap() = entries;
        *fixture.head_message.lock().unwrap() = Some("Last commit".into());
        Arc::new(fixture)
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }

    fn change(&self, call: Call) -> Result<(), GitError> {
        if let Some(error) = self.fail.lock().unwrap().take() {
            return Err(error);
        }
        let mut entries = self.entries.lock().unwrap();
        match &call {
            Call::Stage(paths) => {
                for entry in entries
                    .iter_mut()
                    .filter(|entry| paths.contains(&entry.path))
                {
                    entry.staged = match entry.unstaged {
                        EntryState::Untracked => EntryState::Added,
                        state => state,
                    };
                    entry.unstaged = EntryState::Unchanged;
                }
            }
            Call::Unstage(paths) => {
                for entry in entries
                    .iter_mut()
                    .filter(|entry| paths.contains(&entry.path))
                {
                    entry.unstaged = match entry.staged {
                        EntryState::Added => EntryState::Untracked,
                        state => state,
                    };
                    entry.staged = EntryState::Unchanged;
                }
            }
            Call::Discard(paths) => {
                for entry in entries
                    .iter_mut()
                    .filter(|entry| paths.contains(&entry.path))
                {
                    entry.unstaged = EntryState::Unchanged;
                }
            }
            Call::Hunk(..) | Call::Commit(..) => {}
        }
        entries.retain(|entry| {
            entry.conflicted || entry.staged.is_changed() || entry.unstaged.is_changed()
        });
        drop(entries);
        self.calls.lock().unwrap().push(call);
        Ok(())
    }
}

impl WorkingCopy for FixtureWorkingCopy {
    fn changes(&self, _root: &Path) -> Result<WorkingTreeChanges, GitError> {
        Ok(WorkingTreeChanges::new(
            self.entries.lock().unwrap().clone(),
        ))
    }

    fn diff(&self, _root: &Path, _side: ChangeSide, _path: &str) -> Result<WorkingDiff, GitError> {
        Ok(WorkingDiff {
            lines: vec![
                DiffLine::new(DiffLineKind::Hunk, None, None, "@@ -1 +1 @@"),
                DiffLine::new(DiffLineKind::Deleted, Some(1), None, "old"),
                DiffLine::new(DiffLineKind::Added, None, Some(1), "new"),
            ],
            hunks: vec![hunk_id()],
        })
    }

    fn stage(&self, _root: &Path, paths: &[String]) -> Result<(), GitError> {
        self.change(Call::Stage(paths.to_vec()))
    }

    fn unstage(&self, _root: &Path, paths: &[String]) -> Result<(), GitError> {
        self.change(Call::Unstage(paths.to_vec()))
    }

    fn discard(&self, _root: &Path, paths: &[String]) -> Result<(), GitError> {
        self.change(Call::Discard(paths.to_vec()))
    }

    fn apply_hunk(
        &self,
        _root: &Path,
        path: &str,
        action: HunkAction,
        hunk: &HunkId,
    ) -> Result<(), GitError> {
        assert_eq!(hunk, &hunk_id());
        self.change(Call::Hunk(path.to_owned(), action))
    }

    fn commit(
        &self,
        _root: &Path,
        message: &CommitMessage,
        options: CommitOptions,
    ) -> Result<String, GitError> {
        self.change(Call::Commit(message.as_str().to_owned(), options.amend))?;
        self.entries
            .lock()
            .unwrap()
            .retain(|entry| entry.unstaged.is_changed());
        Ok("f00ba12".into())
    }

    fn head_message(&self, _root: &Path) -> Result<Option<String>, GitError> {
        Ok(self.head_message.lock().unwrap().clone())
    }
}

struct Setup {
    harness: Harness,
    fixture: Arc<FixtureWorkingCopy>,
    clipboard: Arc<RecordingClipboard>,
    changes: Rc<ChangesController>,
}

fn modified(path: &str) -> WorkingTreeEntry {
    WorkingTreeEntry::tracked(path, EntryState::Unchanged, EntryState::Modified)
}

fn staged(path: &str) -> WorkingTreeEntry {
    WorkingTreeEntry::tracked(path, EntryState::Modified, EntryState::Unchanged)
}

fn setup_with(entries: Vec<WorkingTreeEntry>) -> Setup {
    setup_in(entries, None)
}

/// A setup with `snapshot` (or the fixture) open.
fn setup_in(
    entries: Vec<WorkingTreeEntry>,
    snapshot: Option<cherry_git_domain::RepositorySnapshot>,
) -> Setup {
    let harness = harness_with(snapshot);
    let fixture = FixtureWorkingCopy::with(entries);
    let clipboard = Arc::new(RecordingClipboard::default());
    let working_copy: Arc<dyn WorkingCopy> = fixture.clone();
    let changes = ChangesController::new(ChangesParts {
        window: harness.window.as_weak(),
        services: ChangesServices {
            load: LoadWorkingCopy::new(Arc::clone(&working_copy)),
            files: ChangeFiles::new(Arc::clone(&working_copy)),
            hunk: ApplyHunk::new(Arc::clone(&working_copy)),
            commit: CommitChanges::new(working_copy),
            clipboard: clipboard.clone(),
        },
        repository: Rc::clone(&harness.repository),
        conflicts: Rc::clone(&harness.conflicts),
        toasts: Rc::clone(&harness.toasts),
        confirmations: Rc::clone(&harness.confirmations),
        worker: Rc::new(RepositoryWorker::inline()),
        operation_worker: Rc::new(RepositoryWorker::inline()),
        spawn: immediate_spawner(),
    });
    let listener = Rc::downgrade(&changes);
    harness.repository.add_opened_listener(Box::new(move || {
        if let Some(changes) = listener.upgrade() {
            changes.repository_changed();
        }
    }));
    let operations = Rc::downgrade(&harness.operations);
    changes.set_follow_up(Rc::new(move |kind| {
        if let Some(operations) = operations.upgrade() {
            operations.after_commit(kind);
        }
    }));
    changes.repository_changed();
    Setup {
        harness,
        fixture,
        clipboard,
        changes,
    }
}

fn setup() -> Setup {
    setup_with(vec![
        modified("src/a.rs"),
        modified("b.txt"),
        staged("c.md"),
    ])
}

fn shown(entries: Vec<WorkingTreeEntry>) -> Setup {
    let setup = setup_with(entries);
    setup.changes.show_view(WorkspaceKind::Changes);
    setup
}

fn bridge(setup: &Setup) -> ChangesBridge<'_> {
    setup.harness.window.global::<ChangesBridge>()
}

fn names(model: &slint::ModelRc<crate::ui::ChangeRowData>) -> Vec<String> {
    model
        .iter()
        .map(|row| format!("{}{}", row.dir, row.name))
        .collect()
}

fn selected(model: &slint::ModelRc<crate::ui::ChangeRowData>) -> Vec<bool> {
    model.iter().map(|row| row.selected).collect()
}

#[test]
fn showing_the_screen_lists_the_files_and_selects_the_first() {
    let setup = setup();
    assert_eq!(bridge(&setup).get_active_view(), ActiveView::History);
    setup.changes.show_view(WorkspaceKind::Changes);
    let bridge = bridge(&setup);
    assert_eq!(bridge.get_active_view(), ActiveView::Changes);
    assert_eq!(
        setup.harness.repository.active_view(),
        WorkspaceKind::Changes
    );
    let workspace: Vec<bool> = setup
        .harness
        .window
        .get_sidebar()
        .workspace
        .iter()
        .map(|item| item.selected)
        .collect();
    assert_eq!(workspace, [true, false], "Changes is highlighted");
    assert_eq!(names(&bridge.get_unstaged()), ["src/a.rs", "b.txt"]);
    assert_eq!(names(&bridge.get_staged()), ["c.md"]);
    assert_eq!(selected(&bridge.get_unstaged()), [true, false]);
    let data = bridge.get_data();
    assert!(data.has_diff && !data.diff_loading && !data.diff_whole_file);
    assert_eq!(data.diff_path, "src/a.rs");
    assert_eq!(data.branch, crate::presenters::fixtures::FIXTURE_BRANCH);
    let hunks: Vec<i32> = bridge
        .get_diff()
        .iter()
        .map(|line| line.hunk_index)
        .collect();
    assert_eq!(hunks, [0, -1, -1]);

    setup.changes.show_view(WorkspaceKind::History);
    assert_eq!(bridge.get_active_view(), ActiveView::History);
}

#[test]
fn toggling_a_row_stages_it_and_the_selection_follows() {
    let setup = shown(vec![modified("a"), modified("b")]);
    let reloads = Rc::new(std::cell::Cell::new(0));
    let counter = Rc::clone(&reloads);
    setup
        .harness
        .repository
        .add_opened_listener(Box::new(move || counter.set(counter.get() + 1)));
    setup.changes.toggle_row(ChangeList::Unstaged, 0);
    assert_eq!(setup.fixture.calls(), [Call::Stage(vec!["a".into()])]);
    let bridge = bridge(&setup);
    assert_eq!(names(&bridge.get_unstaged()), ["b"]);
    assert_eq!(names(&bridge.get_staged()), ["a"]);
    assert_eq!(selected(&bridge.get_staged()), [true]);
    assert_eq!(bridge.get_data().diff_list, ChangeListKind::Staged);
    assert_eq!(reloads.get(), 1, "the repository is read again");
    setup.changes.toggle_row(ChangeList::Staged, 0);
    assert_eq!(setup.fixture.calls()[1], Call::Unstage(vec!["a".into()]));
    setup.changes.toggle_row(ChangeList::Conflicts, 0);
    setup.changes.toggle_row(ChangeList::Unstaged, 9);
    assert_eq!(setup.fixture.calls().len(), 2, "nothing else ran");
}

#[test]
fn stage_all_and_unstage_all() {
    let setup = shown(vec![modified("a"), modified("b"), staged("c")]);
    setup.changes.toggle_all(ChangeList::Unstaged);
    assert_eq!(
        setup.fixture.calls(),
        [Call::Stage(vec!["a".into(), "b".into()])]
    );
    setup.changes.toggle_all(ChangeList::Staged);
    assert_eq!(
        setup.fixture.calls()[1],
        Call::Unstage(vec!["a".into(), "b".into(), "c".into()])
    );
    setup.changes.toggle_all(ChangeList::Conflicts);
    assert_eq!(setup.fixture.calls().len(), 2);
}

#[test]
fn discarding_asks_first() {
    let setup = shown(vec![modified("dir/a"), modified("b")]);
    setup.changes.discard_row(0);
    let window = &setup.harness.window;
    assert!(window.get_confirm_open());
    assert_eq!(window.get_confirm().arg, "a");
    setup.harness.confirmations.cancel();
    assert!(setup.fixture.calls().is_empty());
    setup.changes.discard_row(0);
    setup.harness.confirmations.accept();
    assert_eq!(setup.fixture.calls(), [Call::Discard(vec!["dir/a".into()])]);
    assert_eq!(names(&bridge(&setup).get_unstaged()), ["b"]);

    setup.changes.discard_all();
    assert_eq!(window.get_confirm().arg, "1");
    setup.harness.confirmations.accept();
    assert_eq!(setup.fixture.calls()[1], Call::Discard(vec!["b".into()]));
    setup.changes.discard_all();
    assert!(!window.get_confirm_open(), "nothing left to discard");
}

#[test]
fn keyboard_moves_toggles_and_discards_the_selection() {
    let setup = shown(vec![modified("a"), modified("b"), staged("c")]);
    setup.changes.move_selection(1);
    assert_eq!(selected(&bridge(&setup).get_unstaged()), [false, true]);
    setup.changes.toggle_selected();
    assert_eq!(setup.fixture.calls(), [Call::Stage(vec!["b".into()])]);
    // The staged "b" is selected now; Delete only discards unstaged rows.
    setup.changes.discard_selected();
    assert!(!setup.harness.window.get_confirm_open());
    setup.changes.move_selection(-5);
    setup.changes.discard_selected();
    assert!(setup.harness.window.get_confirm_open());
}

#[test]
fn hunks_are_staged_and_discarded_after_asking() {
    let setup = shown(vec![modified("a")]);
    setup.changes.hunk_action(0, HunkAction::Stage);
    assert_eq!(
        setup.fixture.calls(),
        [Call::Hunk("a".into(), HunkAction::Stage)]
    );
    setup.changes.hunk_action(0, HunkAction::Unstage);
    assert_eq!(setup.fixture.calls().len(), 1, "the diff is unstaged");
    setup.changes.hunk_action(3, HunkAction::Stage);
    assert_eq!(setup.fixture.calls().len(), 1, "no such hunk");
    setup.changes.hunk_action(0, HunkAction::Discard);
    assert!(setup.harness.window.get_confirm_open());
    setup.harness.confirmations.accept();
    assert_eq!(
        setup.fixture.calls()[1],
        Call::Hunk("a".into(), HunkAction::Discard)
    );
}

#[test]
fn a_stale_hunk_reloads_and_says_so() {
    let setup = shown(vec![modified("a")]);
    *setup.fixture.fail.lock().unwrap() = Some(GitError::HunkChanged);
    setup.changes.hunk_action(0, HunkAction::Stage);
    let shown = toasts(&setup.harness);
    assert_eq!(
        shown.last().map(|toast| toast.0),
        Some(ToastMessage::HunkChanged)
    );
    assert!(!bridge(&setup).get_data().busy);
}

#[test]
fn failed_changes_show_what_git_said() {
    let setup = shown(vec![modified("a")]);
    *setup.fixture.fail.lock().unwrap() = Some(GitError::CommandFailed {
        command: "add".into(),
        message: "fatal: index.lock exists\n\nanother git process".into(),
    });
    setup.changes.toggle_row(ChangeList::Unstaged, 0);
    let (message, arg, _) = toasts(&setup.harness).pop().expect("toast");
    assert_eq!(message, ToastMessage::StageFailed);
    assert_eq!(arg, "fatal: index.lock exists another git process");
}

#[test]
fn committing_clears_the_message_and_reports_the_commit() {
    let setup = shown(vec![staged("a"), modified("b")]);
    let bridge = bridge(&setup);
    assert_eq!(
        bridge.get_data().commit_block,
        SlintCommitBlock::EmptyMessage
    );
    bridge.set_message("Add a".into());
    setup.changes.message_edited("Add a");
    assert_eq!(bridge.get_data().commit_block, SlintCommitBlock::None);
    assert_eq!(bridge.get_data().summary_length, 5);
    setup.changes.commit(CommitKind::Commit);
    assert_eq!(setup.fixture.calls(), [Call::Commit("Add a".into(), false)]);
    assert_eq!(bridge.get_message(), "");
    assert_eq!(names(&bridge.get_staged()), Vec::<String>::new());
    let (message, arg, _) = toasts(&setup.harness).pop().expect("toast");
    assert_eq!(
        (message, arg.as_str()),
        (ToastMessage::Committed, "f00ba12")
    );
    assert_eq!(
        bridge.get_data().commit_block,
        SlintCommitBlock::EmptyMessage
    );
}

#[test]
fn a_failing_hook_keeps_the_message() {
    let setup = shown(vec![staged("a")]);
    setup.changes.message_edited("Add a");
    *setup.fixture.fail.lock().unwrap() = Some(GitError::CommandFailed {
        command: "commit".into(),
        message: "lint failed: a".into(),
    });
    setup.changes.commit(CommitKind::Commit);
    let (message, arg, _) = toasts(&setup.harness).pop().expect("toast");
    assert_eq!(
        (message, arg.as_str()),
        (ToastMessage::CommitFailed, "lint failed: a")
    );
    assert_eq!(setup.changes.state.borrow().message(), "Add a");
}

#[test]
fn amend_without_a_message_keeps_the_last_one_and_reports_amended() {
    let setup = shown(vec![modified("b")]);
    let bridge = bridge(&setup);
    assert!(bridge.get_data().can_amend, "nothing staged: amend rewords");
    setup.changes.commit(CommitKind::Amend);
    assert!(
        !setup.harness.window.get_confirm_open(),
        "the fixture is ahead"
    );
    assert_eq!(
        setup.fixture.calls(),
        [Call::Commit("Last commit".into(), true)]
    );
    let (message, _, _) = toasts(&setup.harness).pop().expect("toast");
    assert_eq!(message, ToastMessage::Amended);
}

#[test]
fn amend_uses_the_written_message() {
    let setup = shown(vec![staged("a")]);
    setup.changes.message_edited("Reworded");
    setup.changes.commit(CommitKind::Amend);
    assert_eq!(
        setup.fixture.calls(),
        [Call::Commit("Reworded".into(), true)]
    );
    assert_eq!(bridge(&setup).get_message(), "");
}

#[test]
fn amending_a_pushed_commit_asks_first() {
    let mut snapshot = fixture_snapshot();
    snapshot.upstream = Some(cherry_git_domain::AheadBehind {
        ahead: 0,
        behind: 0,
    });
    let setup = setup_in(vec![staged("a")], Some(snapshot));
    setup.changes.show_view(WorkspaceKind::Changes);
    setup.changes.commit(CommitKind::Amend);
    assert!(setup.harness.window.get_confirm_open());
    assert!(setup.fixture.calls().is_empty());
    setup.harness.confirmations.cancel();
    assert!(setup.fixture.calls().is_empty());
    setup.changes.commit(CommitKind::Amend);
    setup.harness.confirmations.accept();
    assert_eq!(
        setup.fixture.calls(),
        [Call::Commit("Last commit".into(), true)]
    );
}

#[test]
fn blocked_commits_do_nothing() {
    let setup = shown(vec![staged("a")]);
    setup.changes.commit(CommitKind::Commit);
    setup.changes.commit(CommitKind::Push);
    assert!(setup.fixture.calls().is_empty(), "no message");
    assert!(setup.harness.fake.calls().is_empty());
}

#[test]
fn commit_and_push_pushes_after_the_commit() {
    let setup = shown(vec![staged("a")]);
    assert!(bridge(&setup).get_data().can_push);
    setup.changes.message_edited("Add a");
    setup.changes.commit(CommitKind::Push);
    assert_eq!(setup.fixture.calls(), [Call::Commit("Add a".into(), false)]);
    assert_eq!(setup.harness.fake.calls(), vec!["push main false"]);
    let (message, _, _) = toasts(&setup.harness).pop().expect("toast");
    assert_eq!(message, ToastMessage::Pushed);
}

#[test]
fn commit_and_sync_pulls_then_pushes() {
    let setup = shown(vec![staged("a")]);
    setup.changes.message_edited("Add a");
    setup.changes.commit(CommitKind::Sync);
    // The fixture repository still has changed files: asks to stash.
    assert!(setup.harness.window.get_confirm_open());
    setup.harness.confirmations.accept();
    assert_eq!(
        setup.harness.fake.calls(),
        vec!["pull FastForwardOnly true", "push main false"]
    );
}

#[test]
fn sync_stops_when_the_pull_does_not_finish() {
    let setup = shown(vec![staged("a")]);
    setup.harness.fake.queue(Err(GitError::Diverged));
    setup.changes.message_edited("Add a");
    setup.changes.commit(CommitKind::Sync);
    setup.harness.confirmations.accept();
    assert_eq!(
        setup.harness.fake.calls(),
        vec!["pull FastForwardOnly true"]
    );
}

#[test]
fn a_failed_commit_is_not_pushed() {
    let setup = shown(vec![staged("a")]);
    setup.changes.message_edited("Add a");
    *setup.fixture.fail.lock().unwrap() = Some(GitError::CommandFailed {
        command: "commit".into(),
        message: "hook".into(),
    });
    setup.changes.commit(CommitKind::Push);
    assert!(setup.harness.fake.calls().is_empty());
    // A later reload does not push either.
    setup.harness.repository.reload();
    assert!(setup.harness.fake.calls().is_empty());
}

#[test]
fn copy_path_writes_the_full_path() {
    let setup = shown(vec![modified("src/a.rs")]);
    setup.changes.copy_path(ChangeList::Unstaged, 0);
    setup.changes.copy_path(ChangeList::Staged, 0);
    assert_eq!(*setup.clipboard.written.lock().unwrap(), ["src/a.rs"]);
}

#[test]
fn conflicted_files_open_the_resolver_and_block_commits() {
    let setup = shown(vec![WorkingTreeEntry::conflict("x"), staged("a")]);
    let bridge = bridge(&setup);
    assert_eq!(names(&bridge.get_conflicts()), ["x"]);
    assert_eq!(bridge.get_data().diff_list, ChangeListKind::Conflicts);
    setup.changes.message_edited("Merge");
    assert_eq!(bridge.get_data().commit_block, SlintCommitBlock::Conflicts);
    setup.changes.resolve_conflicts();
}

#[test]
fn hidden_screens_are_not_read_on_activation() {
    let setup = setup();
    setup.changes.refresh_if_shown();
    assert!(names(&bridge(&setup).get_unstaged()).is_empty());
    setup.changes.show_view(WorkspaceKind::Changes);
    setup.fixture.entries.lock().unwrap().push(modified("new"));
    setup.changes.refresh_if_shown();
    assert_eq!(names(&bridge(&setup).get_unstaged()).len(), 3);
}

#[test]
fn failure_details_are_short() {
    let long = ApplicationError::Repository(GitError::CommandFailed {
        command: "commit".into(),
        message: "x".repeat(MAX_DETAIL_CHARS + 10),
    });
    let detail = failure_detail(&long);
    assert_eq!(detail.chars().count(), MAX_DETAIL_CHARS + 1);
    assert!(detail.ends_with('…'));
    assert_eq!(
        failure_detail(&ApplicationError::Repository(GitError::GitNotFound)),
        ""
    );
    assert_eq!(file_name("a/b/c.rs"), "c.rs");
    assert_eq!(file_name("c.rs"), "c.rs");
}

#[test]
fn files_changed_on_disk_update_the_lists_and_counts() {
    let setup = setup();
    let reloads = Rc::new(std::cell::Cell::new(0));
    let counter = Rc::clone(&reloads);
    setup
        .harness
        .repository
        .add_opened_listener(Box::new(move || counter.set(counter.get() + 1)));
    setup
        .fixture
        .entries
        .lock()
        .unwrap()
        .push(modified("new.txt"));
    setup.changes.files_changed(false);
    assert_eq!(names(&bridge(&setup).get_unstaged()).len(), 3);
    let changed = setup
        .harness
        .repository
        .with_snapshot(|snapshot| snapshot.map(|snapshot| snapshot.working_tree.changed));
    assert_eq!(changed, Some(4), "the counts follow without a reload");
    assert_eq!(reloads.get(), 0);
    setup.changes.files_changed(true);
    assert_eq!(
        reloads.get(),
        1,
        "branches may have changed: read everything"
    );
}

#[test]
fn reports_during_a_change_are_ignored() {
    let setup = shown(vec![modified("a")]);
    setup.changes.state.borrow_mut().set_busy(true);
    setup.fixture.entries.lock().unwrap().push(modified("b"));
    setup.changes.files_changed(false);
    assert_eq!(names(&bridge(&setup).get_unstaged()), ["a"]);
}
