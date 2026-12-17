//! Tests for the Changes controller, with a working copy that applies
//! stage, unstage, and discard to its own list of files.

use std::cell::Cell;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};

use cherry_git_application::{
    AgentQuestion, AgentSandbox, CommitOptions, TerminalAssistant, ToolAccess, WorkingCopy,
};
use cherry_git_domain::{
    ChangeSide, CommitMessage, DiffContext, DiffLayout, DiffLine, DiffLineKind, EntryState, HunkId,
    WorkingDiff, WorkingTreeChanges, WorkingTreeEntry,
};
use slint::{ComponentHandle, Model};

use super::*;
use crate::operation_controller::tests::{Harness, harness_with, toasts};
use crate::presenters::fixtures::fixture_snapshot;
use crate::repository_controller::tests::RecordingClipboard;
use crate::ui::{
    ActiveView, ChangeListKind, ChangesBridge, CommitBlock as SlintCommitBlock,
    DraftBlock as SlintDraftBlock,
};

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
    /// Commit messages on `HEAD`, newest first.
    messages: Mutex<Vec<String>>,
    /// Times the messages were read.
    message_reads: Mutex<usize>,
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

    fn diff(
        &self,
        _root: &Path,
        _side: ChangeSide,
        _path: &str,
        context: DiffContext,
    ) -> Result<WorkingDiff, GitError> {
        let mut lines = vec![
            DiffLine::new(DiffLineKind::Hunk, None, None, "@@ -1 +1 @@"),
            DiffLine::new(DiffLineKind::Deleted, Some(1), None, "old"),
            DiffLine::new(DiffLineKind::Added, None, Some(1), "new"),
        ];
        if context == DiffContext::FullFile {
            // The rest of the file.
            lines.push(DiffLine::new(
                DiffLineKind::Context,
                Some(2),
                Some(2),
                "rest",
            ));
        }
        Ok(WorkingDiff {
            lines,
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

    fn recent_messages(&self, _root: &Path, limit: usize) -> Result<Vec<String>, GitError> {
        *self.message_reads.lock().unwrap() += 1;
        let messages = self.messages.lock().unwrap();
        Ok(messages.iter().take(limit).cloned().collect())
    }
}

/// Answers AI commit message requests with a fixed reply, recording each
/// prompt.
struct FakeAssistant {
    reply: Mutex<Result<String, fn() -> AgentError>>,
    prompts: Mutex<Vec<String>>,
}

impl Default for FakeAssistant {
    fn default() -> Self {
        Self {
            reply: Mutex::new(Ok("Update the files".into())),
            prompts: Mutex::default(),
        }
    }
}

impl FakeAssistant {
    fn reply_with(&self, reply: Result<&str, fn() -> AgentError>) {
        *self.reply.lock().unwrap() = reply.map(str::to_owned);
    }

    fn prompts(&self) -> Vec<String> {
        self.prompts.lock().unwrap().clone()
    }
}

impl TerminalAssistant for FakeAssistant {
    fn sandbox(&self, _agent: AiAgent) -> AgentSandbox {
        AgentSandbox::ReadOnly
    }

    fn ask(
        &self,
        question: &AgentQuestion<'_>,
        cancel: &CancellationToken,
    ) -> Result<String, AgentError> {
        assert_eq!(question.access, ToolAccess::None);
        self.prompts
            .lock()
            .unwrap()
            .push(question.prompt.to_owned());
        if cancel.is_cancelled() {
            return Err(AgentError::Cancelled);
        }
        self.reply.lock().unwrap().clone().map_err(|error| error())
    }
}

type HeldFuture = Pin<Box<dyn Future<Output = ()>>>;

/// Polls futures at once, or keeps them for [`Spawner::pump`] while held
/// (so a request can be seen in flight).
#[derive(Clone, Default)]
struct Spawner {
    hold: Rc<Cell<bool>>,
    queue: Rc<RefCell<Vec<HeldFuture>>>,
}

impl Spawner {
    fn spawner(&self) -> LocalSpawner {
        let this = self.clone();
        Rc::new(move |mut future| {
            if this.hold.get() {
                this.queue.borrow_mut().push(future);
            } else {
                let mut context = Context::from_waker(Waker::noop());
                assert!(
                    future.as_mut().poll(&mut context) == Poll::Ready(()),
                    "future did not complete immediately"
                );
            }
        })
    }

    /// Releases the held futures and polls them.
    fn pump(&self) {
        self.hold.set(false);
        let futures = std::mem::take(&mut *self.queue.borrow_mut());
        let mut context = Context::from_waker(Waker::noop());
        for mut future in futures {
            assert!(future.as_mut().poll(&mut context) == Poll::Ready(()));
        }
    }
}

struct Setup {
    harness: Harness,
    fixture: Arc<FixtureWorkingCopy>,
    clipboard: Arc<RecordingClipboard>,
    changes: Rc<ChangesController>,
    assistant: Arc<FakeAssistant>,
    spawner: Spawner,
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
    let assistant = Arc::new(FakeAssistant::default());
    let spawner = Spawner::default();
    let changes = ChangesController::new(ChangesParts {
        window: harness.window.as_weak(),
        services: ChangesServices {
            load: LoadWorkingCopy::new(Arc::clone(&working_copy)),
            files: ChangeFiles::new(Arc::clone(&working_copy)),
            hunk: ApplyHunk::new(Arc::clone(&working_copy)),
            draft: DraftCommitMessage::new(assistant.clone(), Arc::clone(&working_copy)),
            commit: CommitChanges::new(working_copy),
            clipboard: clipboard.clone(),
        },
        repository: Rc::clone(&harness.repository),
        conflicts: Rc::clone(&harness.conflicts),
        toasts: Rc::clone(&harness.toasts),
        confirmations: Rc::clone(&harness.confirmations),
        worker: Rc::new(RepositoryWorker::inline()),
        operation_worker: Rc::new(RepositoryWorker::inline()),
        draft_worker: Rc::new(RepositoryWorker::inline()),
        spawn: spawner.spawner(),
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
        assistant,
        spawner,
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
    assert_eq!(workspace, [false, true, false], "Changes is highlighted");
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
fn diff_options_read_the_whole_file_and_lay_it_out_side_by_side() {
    let setup = shown(vec![modified("a.rs")]);
    let bridge = bridge(&setup);
    assert_eq!(bridge.get_diff().row_count(), 3);
    assert_eq!(bridge.get_split_diff().row_count(), 0, "unified");

    let full = DiffViewPreference {
        context: DiffContext::FullFile,
        layout: DiffLayout::Unified,
    };
    setup.changes.set_diff_view(full);
    assert_eq!(bridge.get_diff().row_count(), 4, "the rest of the file");

    setup.changes.set_diff_view(DiffViewPreference {
        layout: DiffLayout::SideBySide,
        ..full
    });
    let rows: Vec<_> = bridge.get_split_diff().iter().collect();
    assert_eq!(rows.len(), 3, "header, old next to new, and the rest");
    assert!(rows[0].hunk);
    assert_eq!(rows[0].hunk_index, 0, "its hunk can be staged");
    assert_eq!(
        (rows[1].old_text.as_str(), rows[1].new_text.as_str()),
        ("old", "new")
    );
    assert_eq!(
        bridge.get_diff().row_count(),
        4,
        "kept for the unified layout"
    );
}

#[test]
fn the_diff_options_and_side_by_side_hunk_buttons_reach_rust() {
    use i_slint_backend_testing::ElementHandle;
    let setup = shown(vec![modified("a.rs")]);
    let window = &setup.harness.window;
    window.show().unwrap();
    window
        .window()
        .set_size(slint::LogicalSize::new(1240.0, 760.0));
    let settle = || {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1000));
        slint::platform::update_timers_and_animations();
    };
    settle();
    let options = window.global::<crate::ui::DiffOptionsBridge>();
    let toggled = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&toggled);
    options.on_full_file_toggled(move |on| recorded.borrow_mut().push(on));
    let actions = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&actions);
    bridge(&setup).on_hunk_action(move |hunk, action| recorded.borrow_mut().push((hunk, action)));

    let chip = ElementHandle::find_by_accessible_label(window, "Full file")
        .next()
        .expect("Full file chip in the diff header");
    assert_eq!(chip.accessible_checked(), Some(false));
    chip.invoke_accessible_default_action();
    assert_eq!(*toggled.borrow(), [true], "Rust decides; the chip asks");
    crate::bindings::apply_diff_view(
        window,
        DiffViewPreference {
            context: DiffContext::FullFile,
            layout: DiffLayout::SideBySide,
        },
    );
    assert_eq!(chip.accessible_checked(), Some(true));
    // The side-by-side view fades in.
    settle();

    setup.changes.set_diff_view(DiffViewPreference {
        context: DiffContext::Changes,
        layout: DiffLayout::SideBySide,
    });
    assert!(
        ElementHandle::find_by_accessible_label(window, "Side-by-side diff")
            .next()
            .is_some()
    );
    let stage: Vec<_> = ElementHandle::find_by_accessible_label(window, "Stage hunk").collect();
    assert_eq!(stage.len(), 1, "only the side-by-side view has rows");
    stage[0].invoke_accessible_default_action();
    assert_eq!(*actions.borrow(), [(0, crate::ui::HunkActionKind::Stage)]);
}

#[test]
fn long_diffs_only_have_the_rows_in_view() {
    use crate::ui::{DiffLineData, SplitDiffRowData};
    use i_slint_backend_testing::{ElementHandle, ElementQuery};
    let setup = shown(vec![modified("a.rs")]);
    let window = &setup.harness.window;
    window.show().unwrap();
    window
        .window()
        .set_size(slint::LogicalSize::new(1240.0, 760.0));
    let settle = || {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(1000));
        slint::platform::update_timers_and_animations();
    };
    let rows = |label: &str| {
        let list: ElementHandle = ElementHandle::find_by_accessible_label(window, label)
            .next()
            .expect("the diff");
        ElementQuery::from_root(window)
            .match_accessible_role(i_slint_backend_testing::AccessibleRole::ListItem)
            .find_all()
            .into_iter()
            .filter(|row| {
                row.accessible_label()
                    .is_some_and(|label| label.starts_with("row "))
            })
            .inspect(|row| assert!(row.size().width >= list.size().width - 20.0))
            .count()
    };
    let bridge = bridge(&setup);
    let lines: Vec<_> = (0..5_000)
        .map(|index| DiffLineData {
            text: format!("row {index}").into(),
            ..DiffLineData::default()
        })
        .collect();
    bridge.set_diff(slint::ModelRc::new(slint::VecModel::from(lines)));
    settle();
    let unified = rows("Diff");
    assert!((5..200).contains(&unified), "{unified} rows");

    let split: Vec<_> = (0..5_000)
        .map(|index| SplitDiffRowData {
            has_old: true,
            old_text: format!("row {index}").into(),
            ..SplitDiffRowData::default()
        })
        .collect();
    crate::bindings::apply_diff_view(
        window,
        DiffViewPreference {
            context: DiffContext::Changes,
            layout: DiffLayout::SideBySide,
        },
    );
    bridge.set_split_diff(slint::ModelRc::new(slint::VecModel::from(split)));
    settle();
    let split = rows("Side-by-side diff");
    assert!((5..200).contains(&split), "{split} rows");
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
    setup.harness.confirmations.accept(false);
    assert_eq!(setup.fixture.calls(), [Call::Discard(vec!["dir/a".into()])]);
    assert_eq!(names(&bridge(&setup).get_unstaged()), ["b"]);

    setup.changes.discard_all();
    assert_eq!(window.get_confirm().arg, "1");
    setup.harness.confirmations.accept(false);
    assert_eq!(setup.fixture.calls()[1], Call::Discard(vec!["b".into()]));
    setup.changes.discard_all();
    assert!(!window.get_confirm_open(), "nothing left to discard");
}

#[test]
fn discarding_a_path_from_the_file_tree_asks_first() {
    let setup = shown(vec![modified("dir/a"), modified("b")]);
    setup.changes.discard_path("dir/a");
    let window = &setup.harness.window;
    assert!(window.get_confirm_open());
    assert_eq!(window.get_confirm().arg, "a");
    setup.harness.confirmations.cancel();
    assert!(setup.fixture.calls().is_empty());
    setup.changes.discard_path("dir/a");
    setup.harness.confirmations.accept(false);
    assert_eq!(setup.fixture.calls(), [Call::Discard(vec!["dir/a".into()])]);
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
    setup.harness.confirmations.accept(false);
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
fn auto_stage_commits_every_change_when_nothing_is_staged() {
    let setup = shown(vec![modified("a"), modified("b")]);
    let bridge = bridge(&setup);
    setup.changes.message_edited("All");
    assert_eq!(
        bridge.get_data().commit_block,
        SlintCommitBlock::NothingStaged
    );
    setup.changes.set_auto_stage(true);
    assert_eq!(bridge.get_data().commit_block, SlintCommitBlock::None);
    setup.changes.commit(CommitKind::Commit);
    assert_eq!(
        setup.fixture.calls(),
        [
            Call::Stage(vec!["a".into(), "b".into()]),
            Call::Commit("All".into(), false),
        ]
    );
    assert_eq!(names(&bridge.get_unstaged()), Vec::<String>::new());
    let (message, _, _) = toasts(&setup.harness).pop().expect("toast");
    assert_eq!(message, ToastMessage::Committed);
}

#[test]
fn auto_stage_leaves_unstaged_changes_when_something_is_staged() {
    let setup = shown(vec![staged("a"), modified("b")]);
    setup.changes.set_auto_stage(true);
    setup.changes.message_edited("Only a");
    setup.changes.commit(CommitKind::Commit);
    assert_eq!(
        setup.fixture.calls(),
        [Call::Commit("Only a".into(), false)]
    );
    assert_eq!(names(&bridge(&setup).get_unstaged()), ["b"]);
}

#[test]
fn without_auto_stage_unstaged_changes_cannot_be_committed() {
    let setup = shown(vec![modified("a")]);
    setup.changes.message_edited("Nothing");
    setup.changes.commit(CommitKind::Commit);
    assert!(setup.fixture.calls().is_empty());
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
    setup.harness.confirmations.accept(false);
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
    setup.harness.confirmations.accept(false);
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
    setup.harness.confirmations.accept(false);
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

// ── AI commit messages ───────────────────────────────────────────────────

/// A shown setup with an AI agent chosen.
fn with_agent(entries: Vec<WorkingTreeEntry>) -> Setup {
    let setup = shown(entries);
    setup
        .changes
        .set_agent(Some(AiAgent::Claude), TerminalAssistSettings::default());
    setup
}

fn draft_block(setup: &Setup) -> SlintDraftBlock {
    bridge(setup).get_data().draft_block
}

#[test]
fn without_an_agent_the_ai_button_is_disabled_and_does_nothing() {
    let setup = shown(vec![staged("a")]);
    assert_eq!(draft_block(&setup), SlintDraftBlock::NoAgent);
    setup.changes.draft_message();
    assert!(setup.assistant.prompts().is_empty());
    setup
        .changes
        .set_agent(None, TerminalAssistSettings::default());
    assert_eq!(draft_block(&setup), SlintDraftBlock::NoAgent);
}

#[test]
fn without_changes_the_ai_button_is_disabled() {
    let setup = with_agent(Vec::new());
    assert_eq!(draft_block(&setup), SlintDraftBlock::NoChanges);
    setup.changes.draft_message();
    assert!(setup.assistant.prompts().is_empty());
}

#[test]
fn the_agent_message_fills_an_empty_box_without_a_toast() {
    let setup = with_agent(vec![modified("a.rs"), staged("c.md")]);
    assert_eq!(draft_block(&setup), SlintDraftBlock::None);
    setup
        .assistant
        .reply_with(Ok("```\nDocument the setup\n```"));
    setup.changes.draft_message();
    assert_eq!(bridge(&setup).get_message(), "Document the setup");
    assert_eq!(bridge(&setup).get_data().summary_length, 18);
    assert!(!bridge(&setup).get_data().drafting);
    assert!(toasts(&setup.harness).is_empty());
    let prompt = setup.assistant.prompts().remove(0);
    assert!(prompt.contains("c.md"), "staged changes are described");
    assert!(!prompt.contains("a.rs"));
}

#[test]
fn a_written_message_is_replaced_and_undo_puts_it_back() {
    let setup = with_agent(vec![staged("c.md")]);
    setup.changes.message_edited("wip");
    setup.changes.draft_message();
    assert_eq!(bridge(&setup).get_message(), "Update the files");
    let shown = setup.harness.toasts.toasts();
    let toast = shown.last().unwrap();
    assert_eq!(toast.message, ToastMessage::DraftReplaced);
    assert_eq!(
        toast.actions,
        [ToastActionKind::Undo, ToastActionKind::Dismiss]
    );
    setup.harness.toasts.invoke(toast.id, ToastActionKind::Undo);
    assert_eq!(bridge(&setup).get_message(), "wip");
}

#[test]
fn undo_leaves_an_edited_message_alone() {
    let setup = with_agent(vec![staged("c.md")]);
    setup.changes.message_edited("wip");
    setup.changes.draft_message();
    let id = setup.harness.toasts.toasts().last().unwrap().id;
    setup.changes.message_edited("Update the files, edited");
    setup.harness.toasts.invoke(id, ToastActionKind::Undo);
    assert_eq!(
        setup.changes.state.borrow().message(),
        "Update the files, edited"
    );
}

#[test]
fn stopping_the_agent_leaves_an_empty_message_empty() {
    let setup = with_agent(vec![staged("c.md")]);
    setup.spawner.hold.set(true);
    setup.changes.draft_message();
    assert!(bridge(&setup).get_data().drafting);
    setup.changes.draft_message();
    assert!(!bridge(&setup).get_data().drafting, "stopped");
    let cancelled = setup.assistant.prompts().len();
    assert_eq!(cancelled, 1, "stopping asks nothing new");
    setup.spawner.pump();
    assert_eq!(bridge(&setup).get_message(), "", "the answer is dropped");
    assert!(toasts(&setup.harness).is_empty(), "no toast for a stop");
    assert_eq!(draft_block(&setup), SlintDraftBlock::None, "can ask again");
}

#[test]
fn stopping_the_agent_keeps_a_written_message() {
    let setup = with_agent(vec![staged("c.md")]);
    // As typing does: the box holds the text and Rust is told.
    bridge(&setup).set_message("My own words".into());
    setup.changes.message_edited("My own words");
    setup.spawner.hold.set(true);
    setup.changes.draft_message();
    setup.changes.draft_message();
    setup.spawner.pump();
    assert_eq!(setup.changes.state.borrow().message(), "My own words");
    assert_eq!(bridge(&setup).get_message(), "My own words");
    assert!(toasts(&setup.harness).is_empty());
}

#[test]
fn stopping_cancels_the_running_agent() {
    let setup = with_agent(vec![staged("c.md")]);
    setup.spawner.hold.set(true);
    setup.changes.draft_message();
    let cancel = setup.changes.draft_cancel.borrow().clone().unwrap();
    setup.changes.draft_message();
    assert!(cancel.is_cancelled());
    assert!(setup.changes.draft_cancel.borrow().is_none());
    setup.spawner.pump();
}

#[test]
fn committing_stops_the_message_being_written() {
    let setup = with_agent(vec![staged("c.md")]);
    setup.changes.message_edited("Mine");
    setup.spawner.hold.set(true);
    setup.changes.draft_message();
    setup.changes.commit(CommitKind::Commit);
    setup.spawner.pump();
    assert_eq!(setup.fixture.calls(), [Call::Commit("Mine".into(), false)]);
    assert_eq!(bridge(&setup).get_message(), "");
}

#[test]
fn an_answer_for_another_repository_is_dropped() {
    let setup = with_agent(vec![staged("c.md")]);
    setup.spawner.hold.set(true);
    setup.changes.draft_message();
    // Another repository is followed when the answer arrives.
    *setup.changes.root.borrow_mut() = Some("/elsewhere".into());
    setup.spawner.pump();
    assert!(!bridge(&setup).get_data().drafting);
    assert_eq!(bridge(&setup).get_message(), "");
}

#[test]
fn agent_failures_are_reported_and_can_be_retried() {
    let setup = with_agent(vec![staged("c.md")]);
    setup.assistant.reply_with(Err(|| AgentError::TimedOut));
    setup.changes.draft_message();
    let toast = setup.harness.toasts.toasts().pop().unwrap();
    assert_eq!(toast.message, ToastMessage::DraftTimedOut);
    assert_eq!(
        toast.actions,
        [ToastActionKind::Retry, ToastActionKind::Dismiss]
    );
    setup.assistant.reply_with(Ok("Retry worked"));
    setup
        .harness
        .toasts
        .invoke(toast.id, ToastActionKind::Retry);
    assert_eq!(bridge(&setup).get_message(), "Retry worked");
    assert_eq!(setup.assistant.prompts().len(), 2);
}

#[test]
fn each_failure_has_its_own_toast() {
    /// An agent error, the toast it shows, its text, and whether it retries.
    type Case = (fn() -> AgentError, ToastMessage, &'static str, bool);
    let cases: [Case; 3] = [
        (
            || AgentError::NotInstalled,
            ToastMessage::DraftNotInstalled,
            "",
            false,
        ),
        (
            || AgentError::Failed("  rate limited ".into()),
            ToastMessage::DraftFailed,
            "rate limited",
            true,
        ),
        (
            || AgentError::Io(std::io::Error::other("pipe")),
            ToastMessage::DraftFailed,
            "",
            true,
        ),
    ];
    let setup = with_agent(vec![staged("c.md")]);
    for (error, message, arg, retry) in cases {
        setup.assistant.reply_with(Err(error));
        setup.changes.draft_message();
        let (shown, shown_arg, actions) = toasts(&setup.harness).pop().unwrap();
        assert_eq!((shown, shown_arg.as_str()), (message, arg));
        assert_eq!(actions.contains(&ToastActionKind::Retry), retry);
    }
}

#[test]
fn an_empty_answer_offers_to_try_again() {
    let setup = with_agent(vec![staged("c.md")]);
    setup.assistant.reply_with(Ok("```\n```"));
    setup.changes.draft_message();
    let (message, _, actions) = toasts(&setup.harness).pop().unwrap();
    assert_eq!(message, ToastMessage::DraftNoAnswer);
    assert!(actions.contains(&ToastActionKind::Retry));
}

#[test]
fn changes_that_vanished_before_the_request_are_reported() {
    let setup = with_agent(vec![staged("c.md")]);
    setup.fixture.entries.lock().unwrap().clear();
    setup.changes.draft_message();
    assert_eq!(
        toasts(&setup.harness).pop().map(|toast| toast.0),
        Some(ToastMessage::DraftNothing)
    );
    assert!(setup.assistant.prompts().is_empty());
}

#[test]
fn draft_failure_toasts_name_the_repository_problem() {
    let toast = draft_failure_toast(&DraftError::Repository(ApplicationError::from(
        GitError::GitNotFound,
    )));
    assert_eq!(toast.message, ToastMessage::DraftFailed);
    let toast = draft_failure_toast(&DraftError::Agent(AgentError::Cancelled));
    assert_eq!(toast.message, ToastMessage::DraftFailed);
}

#[test]
fn finishing_cancels_the_request_in_flight() {
    let setup = with_agent(vec![staged("c.md")]);
    setup.spawner.hold.set(true);
    setup.changes.draft_message();
    let cancel = setup.changes.draft_cancel.borrow().clone().unwrap();
    setup.changes.finish();
    assert!(cancel.is_cancelled());
    setup.spawner.pump();
}

/// The first element labelled `label`.
fn element(setup: &Setup, label: &str) -> i_slint_backend_testing::ElementHandle {
    i_slint_backend_testing::ElementHandle::find_by_accessible_label(&setup.harness.window, label)
        .next()
        .unwrap_or_else(|| panic!("no element labelled {label:?}"))
}

/// Advances Slint's mock clock and runs pending animations.
fn advance(setup: &Setup, millis: u64) {
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(millis));
    slint::platform::update_timers_and_animations();
    setup.harness.window.window().request_redraw();
}

#[test]
fn the_ai_button_sits_at_the_reading_end_and_a_ribbon_circles_the_box_while_drafting() {
    let setup = with_agent(vec![staged("c.md")]);
    let window = &setup.harness.window;
    bridge(&setup).set_active_view(ActiveView::Changes);
    window.show().unwrap();
    window
        .window()
        .set_size(slint::LogicalSize::new(1240.0, 760.0));
    let weak = Rc::downgrade(&setup.changes);
    bridge(&setup).on_draft_message(move || {
        if let Some(changes) = weak.upgrade() {
            changes.draft_message();
        }
    });
    advance(&setup, 1000);

    let label = "Write commit message with AI";
    let input = element(&setup, "Commit message");
    let button = element(&setup, label);
    let input_end = input.absolute_position().x + input.size().width;
    let button_start = button.absolute_position().x;
    assert!(
        button_start >= input_end,
        "the text stays clear of the button"
    );
    assert!(button.absolute_position().y < input.absolute_position().y + 10.0);

    window.global::<crate::ui::Locale>().set_rtl(true);
    advance(&setup, 1000);
    let input = element(&setup, "Commit message");
    let button = element(&setup, label);
    assert!(
        button.absolute_position().x + button.size().width <= input.absolute_position().x,
        "mirrored to the left in right-to-left languages"
    );

    let ribbon = || {
        i_slint_backend_testing::ElementHandle::find_by_element_id(
            window,
            "CommitBox::draft-ribbon",
        )
        .next()
    };
    assert!(ribbon().is_none(), "no ribbon while idle");
    setup.spawner.hold.set(true);
    button.invoke_accessible_default_action();
    advance(&setup, 100);
    let fading_in = ribbon().expect("the ribbon fades in").computed_opacity();
    assert!(
        fading_in > 0.05 && fading_in < 0.95,
        "mid-fade: {fading_in}"
    );
    advance(&setup, 1000);
    let shown = ribbon().expect("the ribbon circles the box");
    assert!(shown.computed_opacity() > 0.99);
    let input = element(&setup, "Commit message");
    assert!(
        shown.size().width > input.size().width,
        "it follows the box border"
    );
    assert!(
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
            .next()
            .is_none(),
        "the AI button became a stop button"
    );
    let stop = element(&setup, "Stop writing the commit message");
    assert_eq!(stop.accessible_enabled(), Some(true));
    stop.invoke_accessible_default_action();
    assert!(!bridge(&setup).get_data().drafting, "stopped");
    advance(&setup, 1000);
    assert!(ribbon().is_none(), "the ribbon fades out once stopped");
    let button = element(&setup, label);
    assert_eq!(
        button.accessible_enabled(),
        Some(true),
        "ready to ask again"
    );
    setup.spawner.pump();
    assert_eq!(
        bridge(&setup).get_message(),
        "",
        "the message is left as it was"
    );
}

#[test]
fn a_disabled_ai_button_ignores_clicks_and_explains_why_in_a_tooltip() {
    let setup = shown(vec![staged("c.md")]);
    let window = &setup.harness.window;
    bridge(&setup).set_active_view(ActiveView::Changes);
    window.show().unwrap();
    window
        .window()
        .set_size(slint::LogicalSize::new(1240.0, 760.0));
    let clicked = Rc::new(Cell::new(false));
    let seen = Rc::clone(&clicked);
    bridge(&setup).on_draft_message(move || seen.set(true));
    advance(&setup, 1000);
    let reason = "Choose an AI agent in Settings to write commit messages";
    let button = element(&setup, "Write commit message with AI");
    assert_eq!(button.accessible_description().as_deref(), Some(reason));
    button.invoke_accessible_default_action();
    assert!(!clicked.get());

    let tooltip = || {
        i_slint_backend_testing::ElementHandle::find_by_element_id(
            window,
            "CommitBox::draft-tooltip",
        )
        .next()
    };
    let input_top = element(&setup, "Commit message").absolute_position().y;
    let position = button.absolute_position();
    let size = button.size();
    let center = slint::LogicalPosition::new(
        position.x + size.width / 2.0,
        position.y + size.height / 2.0,
    );
    window
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved { position: center });
    advance(&setup, 100);
    assert!(tooltip().is_none(), "waits before appearing");
    advance(&setup, 1000);
    let tip = tooltip().expect("shown after the delay");
    assert!(tip.computed_opacity() > 0.99);
    assert!(tip.size().width > 40.0 && tip.size().width <= 260.0);
    assert!(tip.absolute_position().y >= position.y + size.height);
    // Nothing is added to the layout: no text row appears and nothing moves.
    assert!(
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, reason)
            .next()
            .is_none(),
        "the reason is not shown as a row under the Commit button"
    );
    assert_eq!(
        element(&setup, "Commit message").absolute_position().y,
        input_top
    );

    window
        .window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(1000.0, 700.0),
        });
    advance(&setup, 1000);
    assert!(tooltip().is_none(), "hidden once the pointer leaves");
}

/// A setup on the Changes screen whose `HEAD` history holds `messages`
/// (newest first), read after `HEAD` moved.
fn with_history(messages: &[&str]) -> Setup {
    let setup = shown(vec![staged("a")]);
    *setup.fixture.messages.lock().unwrap() = messages
        .iter()
        .map(|message| (*message).to_owned())
        .collect();
    let mut snapshot = fixture_snapshot();
    snapshot.head_commit = Some("moved".into());
    *setup.harness.git.snapshot.lock().unwrap() = Some(snapshot);
    setup.harness.repository.reload();
    // As the app wires it.
    let weak = Rc::downgrade(&setup.changes);
    bridge(&setup).on_history_step(move |older, text, cursor| {
        let Some(changes) = weak.upgrade() else {
            return false;
        };
        usize::try_from(cursor).is_ok_and(|cursor| changes.history_step(older, &text, cursor))
    });
    setup
}

#[test]
fn the_message_history_is_read_when_the_repository_or_head_changes() {
    let setup = with_history(&["Second", "First"]);
    assert_eq!(*setup.fixture.message_reads.lock().unwrap(), 2);
    // Read again without `HEAD` moving: the history is kept.
    setup.harness.repository.reload();
    assert_eq!(*setup.fixture.message_reads.lock().unwrap(), 2);
}

#[test]
fn up_and_down_browse_the_history_and_bring_back_the_typed_message() {
    let setup = with_history(&["Second\n\nBody", "First"]);
    let bridge = bridge(&setup);
    bridge.set_message("typed".into());
    setup.changes.message_edited("typed");
    assert!(bridge.invoke_history_step(true, "typed".into(), 5));
    assert_eq!(bridge.get_message(), "Second\n\nBody");
    assert_eq!(bridge.get_data().summary_length, 6);
    assert!(bridge.invoke_history_step(true, "Second\n\nBody".into(), 0));
    assert_eq!(bridge.get_message(), "First");
    assert!(!bridge.invoke_history_step(true, "First".into(), 0));
    assert!(bridge.invoke_history_step(false, "First".into(), 5));
    assert!(bridge.invoke_history_step(false, "Second\n\nBody".into(), 12));
    assert_eq!(bridge.get_message(), "typed");
    assert!(!bridge.invoke_history_step(false, "typed".into(), 5));
    // A negative caret offset is ignored.
    assert!(!bridge.invoke_history_step(true, "typed".into(), -1));
}

#[test]
fn committing_forgets_the_browsing_and_reads_the_new_history() {
    let setup = with_history(&["Old"]);
    let bridge = bridge(&setup);
    assert!(bridge.invoke_history_step(true, "".into(), 0));
    setup.changes.commit(CommitKind::Commit);
    assert_eq!(setup.fixture.calls(), [Call::Commit("Old".into(), false)]);
    assert_eq!(bridge.get_message(), "");
    assert!(!bridge.invoke_history_step(false, "".into(), 0));
}

#[test]
fn arrow_keys_in_the_message_box_browse_the_history() {
    use slint::platform::{Key, PointerEventButton, WindowEvent};
    let setup = with_history(&["Second", "First"]);
    bridge(&setup).set_active_view(ActiveView::Changes);
    setup.harness.window.show().unwrap();
    let window = setup.harness.window.window();
    window.set_size(slint::LogicalSize::new(1240.0, 760.0));
    advance(&setup, 1000);
    let input = element(&setup, "Commit message");
    let position = input.absolute_position();
    let size = input.size();
    let center = slint::LogicalPosition::new(
        position.x + size.width / 2.0,
        position.y + size.height / 2.0,
    );
    window.dispatch_event(WindowEvent::PointerPressed {
        position: center,
        button: PointerEventButton::Left,
    });
    window.dispatch_event(WindowEvent::PointerReleased {
        position: center,
        button: PointerEventButton::Left,
    });
    let key = |key: Key| {
        window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        window.dispatch_event(WindowEvent::KeyReleased { text: key.into() });
    };
    for text in ["h", "i"] {
        window.dispatch_event(WindowEvent::KeyPressed { text: text.into() });
        window.dispatch_event(WindowEvent::KeyReleased { text: text.into() });
    }
    assert_eq!(bridge(&setup).get_message(), "hi");
    key(Key::UpArrow);
    assert_eq!(bridge(&setup).get_message(), "Second");
    key(Key::UpArrow);
    assert_eq!(bridge(&setup).get_message(), "First");
    key(Key::DownArrow);
    key(Key::DownArrow);
    assert_eq!(bridge(&setup).get_message(), "hi");
    // Typing after going back down edits the user's own text at the end.
    window.dispatch_event(WindowEvent::KeyPressed { text: "!".into() });
    window.dispatch_event(WindowEvent::KeyReleased { text: "!".into() });
    assert_eq!(bridge(&setup).get_message(), "hi!");
}

#[test]
fn the_embedded_editor_shows_the_diff_and_its_hunk_buttons_work() {
    use cherry_git_application::{CodeContent, CodeSurfaceEvent};
    let setup = shown(vec![modified("a"), staged("b")]);
    let code = crate::code_surface_controller::tests::setup(&setup.harness.window);
    setup.changes.set_code(Rc::clone(&code.code));
    setup.changes.refresh();
    code.ready(&setup.harness.window, crate::ui::CodePane::Changes);
    let Some(CodeContent::Diff(diff)) = code.surface.content() else {
        panic!("a diff");
    };
    assert_eq!(diff.path, "a");
    assert_eq!(diff.actions, [HunkAction::Stage, HunkAction::Discard]);
    assert_eq!(diff.hunks.len(), 1);
    let stage = |revision| CodeSurfaceEvent::Hunk {
        revision,
        index: 0,
        action: HunkAction::Stage,
    };
    code.surface.report(stage(diff.revision + 1));
    assert!(setup.fixture.calls().is_empty(), "another diff's button");
    code.surface.report(stage(diff.revision));
    assert_eq!(
        setup.fixture.calls(),
        [Call::Hunk("a".into(), HunkAction::Stage)]
    );
}

#[test]
fn an_image_is_previewed_beside_its_whole_file_note() {
    let setup = shown(vec![modified("logo.png")]);
    let code = crate::code_surface_controller::tests::setup(&setup.harness.window);
    setup.changes.set_code(Rc::clone(&code.code));
    setup.changes.refresh();
    code.ready(&setup.harness.window, crate::ui::CodePane::Changes);
    assert!(code.code.is_embedded(crate::ui::CodePane::Changes));
}
