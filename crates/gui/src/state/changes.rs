//! State of the Changes screen: the uncommitted files, which one is
//! selected and its diff, and the commit message being written.
//!
//! Pure state with explicit transitions; the changes controller performs
//! the git work and feeds the results in. Loads carry a generation number
//! so a result that arrives after a newer request is dropped.

use std::path::Path;

use cherry_git_application::SurfaceHunk;
use cherry_git_domain::{
    COMMIT_SUMMARY_SOFT_LIMIT, ChangeSide, DiffContext, DiffViewPreference, HunkAction, HunkId,
    WorkingDiff, WorkingTreeChanges, WorkingTreeEntry, is_media_path, summary_length,
};

use crate::code_surface_controller::{DiffOrigin, DiffSpec, ShownDiff};
use crate::presenters::{ChangesInput, hunk_lines, present_changes};
use crate::state::message_history::{MessageHistory, on_first_line, on_last_line};
use crate::view_models::{ChangeList, ChangesLoad, ChangesViewModel, CommitBlock, DraftBlock};

/// Lists in the order they are shown (and keyboard navigation follows).
const LIST_ORDER: [ChangeList; 3] = [
    ChangeList::Conflicts,
    ChangeList::Unstaged,
    ChangeList::Staged,
];

/// A file picked in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Selection {
    pub list: ChangeList,
    pub path: String,
}

/// A diff to read for the selected file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffRequest {
    pub generation: u64,
    pub side: ChangeSide,
    pub path: String,
    /// Which lines to read.
    pub context: DiffContext,
}

/// What the commit box needs to know about `HEAD`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct HeadInfo {
    /// Checked-out branch; `None` when detached.
    pub branch: Option<String>,
    /// There is a commit (so it can be amended).
    pub has_commit: bool,
    /// The commit is already on the upstream branch.
    pub pushed: bool,
}

/// UI-thread state of the Changes screen. See the module documentation.
#[derive(Debug, Default)]
pub(crate) struct ChangesState {
    load: ChangesLoad,
    changes: WorkingTreeChanges,
    selection: Option<Selection>,
    /// The diff shown, and the selection it belongs to.
    diff: Option<(Selection, WorkingDiff)>,
    diff_loading: bool,
    load_generation: u64,
    diff_generation: u64,
    message: String,
    /// Earlier commit messages, browsed with Up and Down.
    history: MessageHistory,
    head: HeadInfo,
    busy: bool,
    /// An AI agent is chosen in the settings.
    agent_ready: bool,
    /// Committing with nothing staged stages every change first (a
    /// setting).
    auto_stage: bool,
    /// The request of the AI commit message being written, if one is.
    draft: Option<u64>,
    draft_generation: u64,
    /// How diffs are shown (a setting).
    diff_view: DiffViewPreference,
}

/// The side a list's diff comes from; conflicted files have none.
fn side(list: ChangeList) -> Option<ChangeSide> {
    match list {
        ChangeList::Unstaged => Some(ChangeSide::Unstaged),
        ChangeList::Staged => Some(ChangeSide::Staged),
        ChangeList::Conflicts => None,
    }
}

impl ChangesState {
    /// Forgets everything (another repository was opened).
    pub fn reset(&mut self) {
        let generations = (
            self.load_generation,
            self.diff_generation,
            self.draft_generation,
        );
        let (agent_ready, auto_stage, diff_view) =
            (self.agent_ready, self.auto_stage, self.diff_view);
        *self = Self::default();
        self.agent_ready = agent_ready;
        self.auto_stage = auto_stage;
        self.diff_view = diff_view;
        // Results of the old repository's requests must be dropped.
        (
            self.load_generation,
            self.diff_generation,
            self.draft_generation,
        ) = (generations.0 + 1, generations.1 + 1, generations.2 + 1);
    }

    pub fn set_head(&mut self, head: HeadInfo) {
        self.head = head;
    }

    /// The last commit is already on the upstream branch (amending it
    /// rewrites published history).
    pub fn head_pushed(&self) -> bool {
        self.head.pushed
    }

    /// Starts reading the changes. The lists shown stay until the result.
    pub fn begin_load(&mut self) -> u64 {
        self.load_generation += 1;
        if self.load != ChangesLoad::Ready {
            self.load = ChangesLoad::Loading;
        }
        self.load_generation
    }

    /// The changes were read (`None`: reading failed). Keeps the selection
    /// on the same file when it still has changes (moving to the other list
    /// if it was fully staged or unstaged), otherwise selects the row now at
    /// its place. Returns the diff to read for the selection.
    pub fn finish_load(
        &mut self,
        generation: u64,
        changes: Option<WorkingTreeChanges>,
    ) -> Option<DiffRequest> {
        if generation != self.load_generation {
            return None;
        }
        let Some(changes) = changes else {
            self.load = ChangesLoad::Failed;
            return None;
        };
        let previous_index = self.selection.as_ref().and_then(|selection| {
            self.rows(selection.list)
                .iter()
                .position(|entry| entry.path == selection.path)
                .map(|index| (selection.list, index))
        });
        self.changes = changes;
        self.load = ChangesLoad::Ready;
        self.selection = self.next_selection(previous_index);
        if self.selection.is_none() {
            self.diff = None;
            self.diff_loading = false;
        }
        self.request_diff()
    }

    fn next_selection(&self, previous: Option<(ChangeList, usize)>) -> Option<Selection> {
        let selection = |list: ChangeList, entry: &WorkingTreeEntry| Selection {
            list,
            path: entry.path.clone(),
        };
        if let Some(current) = &self.selection {
            if self.is_listed(current.list, &current.path) {
                return Some(current.clone());
            }
            if let Some(list) = LIST_ORDER
                .into_iter()
                .find(|list| self.is_listed(*list, &current.path))
            {
                return Some(Selection {
                    list,
                    path: current.path.clone(),
                });
            }
        }
        if let Some((list, index)) = previous {
            let rows = self.rows(list);
            if let Some(entry) = rows.get(index).or(rows.last()) {
                return Some(selection(list, entry));
            }
        }
        LIST_ORDER
            .into_iter()
            .find_map(|list| self.rows(list).first().map(|entry| selection(list, entry)))
    }

    fn is_listed(&self, list: ChangeList, path: &str) -> bool {
        self.rows(list).iter().any(|entry| entry.path == path)
    }

    /// Files in `list`, in order.
    pub fn rows(&self, list: ChangeList) -> Vec<&WorkingTreeEntry> {
        match side(list) {
            Some(side) => self.changes.side(side).collect(),
            None => self.changes.conflicted().collect(),
        }
    }

    /// The file at `index` of `list`.
    pub fn entry(&self, list: ChangeList, index: usize) -> Option<&WorkingTreeEntry> {
        self.rows(list).get(index).copied()
    }

    /// The selected file and its list.
    pub fn selected(&self) -> Option<(ChangeList, &WorkingTreeEntry)> {
        let selection = self.selection.as_ref()?;
        self.changes
            .entry(&selection.path)
            .filter(|entry| self.is_listed(selection.list, &entry.path))
            .map(|entry| (selection.list, entry))
    }

    /// Selects file `index` of `list`; returns the diff to read.
    pub fn select(&mut self, list: ChangeList, index: usize) -> Option<DiffRequest> {
        let path = self.entry(list, index)?.path.clone();
        let selection = Selection { list, path };
        if self.selection.as_ref() == Some(&selection) {
            return None;
        }
        self.selection = Some(selection);
        self.request_diff()
    }

    /// Moves the selection `delta` rows through the lists (conflicts,
    /// unstaged, staged), stopping at the ends.
    pub fn move_selection(&mut self, delta: isize) -> Option<DiffRequest> {
        let flat: Vec<(ChangeList, usize)> = LIST_ORDER
            .into_iter()
            .flat_map(|list| (0..self.rows(list).len()).map(move |index| (list, index)))
            .collect();
        if flat.is_empty() {
            return None;
        }
        let current = self.selected().and_then(|(list, entry)| {
            let index = self
                .rows(list)
                .iter()
                .position(|row| row.path == entry.path)?;
            flat.iter().position(|&item| item == (list, index))
        });
        let target = match current {
            Some(position) => position.saturating_add_signed(delta).min(flat.len() - 1),
            None => 0,
        };
        let (list, index) = flat[target];
        self.select(list, index)
    }

    /// Starts reading the selection's diff (none for conflicted files,
    /// whose pane is shown empty right away).
    fn request_diff(&mut self) -> Option<DiffRequest> {
        let selection = self.selection.clone()?;
        self.diff_generation += 1;
        match side(selection.list) {
            Some(side) => {
                self.diff_loading = true;
                Some(DiffRequest {
                    generation: self.diff_generation,
                    side,
                    path: selection.path,
                    context: self.diff_view.context,
                })
            }
            None => {
                self.diff_loading = false;
                self.diff = Some((selection, WorkingDiff::default()));
                None
            }
        }
    }

    /// How diffs are shown changed (a setting). Returns the selected
    /// file's diff to read again when other lines are to be shown; the
    /// diff shown stays until it is read.
    pub fn set_diff_view(&mut self, diff_view: DiffViewPreference) -> Option<DiffRequest> {
        let reread = diff_view.context != self.diff_view.context;
        self.diff_view = diff_view;
        if reread && self.diff.is_some() {
            self.request_diff()
        } else {
            None
        }
    }

    /// The diff of request `generation` was read (`None`: reading failed;
    /// an empty diff is shown).
    pub fn finish_diff(&mut self, generation: u64, diff: Option<WorkingDiff>) {
        if generation != self.diff_generation {
            return;
        }
        self.diff_loading = false;
        if let Some(selection) = self.selection.clone() {
            self.diff = Some((selection, diff.unwrap_or_default()));
        }
    }

    /// The selected file's path, `action`, and hunk `index` of the shown
    /// diff, if that hunk can be applied on its own.
    pub fn hunk(&self, index: usize, action: HunkAction) -> Option<(String, HunkId)> {
        if self.diff_loading {
            return None;
        }
        let (selection, diff) = self.diff.as_ref()?;
        if side(selection.list) != Some(action.side()) {
            return None;
        }
        let hunk = diff.hunks.get(index)?;
        Some((selection.path.clone(), hunk.clone()))
    }

    /// The shown diff for the embedded code editor, of the repository at
    /// `root`.
    pub(crate) fn shown_diff(&self, root: &Path) -> ShownDiff {
        if self.diff_loading {
            return ShownDiff::Loading;
        }
        let Some((selection, diff)) = &self.diff else {
            return ShownDiff::Nothing;
        };
        let Some(side) = side(selection.list) else {
            return ShownDiff::Nothing;
        };
        if self.selection.as_ref() != Some(selection)
            || (diff.lines.is_empty() && !is_media_path(&selection.path))
        {
            return ShownDiff::Nothing;
        }
        let actions = match side {
            _ if self.busy => Vec::new(),
            ChangeSide::Unstaged => vec![HunkAction::Stage, HunkAction::Discard],
            ChangeSide::Staged => vec![HunkAction::Unstage],
        };
        ShownDiff::Ready(Box::new(DiffSpec {
            root: root.to_owned(),
            origin: DiffOrigin::Uncommitted(side),
            path: selection.path.clone(),
            version: self.diff_generation,
            has_lines: !diff.lines.is_empty(),
            view: self.diff_view,
            // Hunks past those git listed cannot be applied on their own.
            hunks: hunk_lines(&diff.lines)
                .into_iter()
                .enumerate()
                .take(diff.hunks.len())
                .map(|(index, line)| SurfaceHunk { index, line })
                .collect(),
            actions,
            guide_column: None,
            trailing_whitespace: Vec::new(),
        }))
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    /// The user edited the message (or it was replaced): browsing the
    /// message history ends.
    pub fn set_message(&mut self, text: &str) {
        text.clone_into(&mut self.message);
        self.history.end_navigation();
    }

    /// The repository's recent commit messages, newest first.
    pub fn set_history(&mut self, messages: Vec<String>) {
        self.history.set_entries(messages);
    }

    /// Up (`older`) or Down in the message box, with the caret at byte
    /// offset `cursor` of `text`: shows the next older or newer commit
    /// message (or, past the newest, what the user had typed) when the
    /// caret is on the first line (Up) or last line (Down). Returns whether
    /// the message changed; otherwise the key moves the caret as usual.
    pub fn history_step(&mut self, older: bool, text: &str, cursor: usize) -> bool {
        if self.busy || self.is_drafting() {
            return false;
        }
        let message = if older {
            if !on_first_line(text, cursor) {
                return false;
            }
            self.history.older(text).map(str::to_owned)
        } else {
            if !on_last_line(text, cursor) {
                return false;
            }
            self.history.newer()
        };
        let Some(message) = message else {
            return false;
        };
        self.message = message;
        true
    }

    pub fn set_busy(&mut self, busy: bool) {
        self.busy = busy;
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// Whether an AI agent is chosen in the settings.
    pub fn set_agent_ready(&mut self, ready: bool) {
        self.agent_ready = ready;
    }

    /// Whether committing with nothing staged stages every change first.
    pub fn set_auto_stage(&mut self, enabled: bool) {
        self.auto_stage = enabled;
    }

    /// Whether committing with nothing staged stages every change first.
    pub fn auto_stage(&self) -> bool {
        self.auto_stage
    }

    /// Starts writing an AI commit message; returns its request number.
    pub fn begin_draft(&mut self) -> u64 {
        self.draft_generation += 1;
        self.draft = Some(self.draft_generation);
        self.draft_generation
    }

    /// The AI commit message request `generation` ended (answered, failed,
    /// or cancelled). Returns whether it is still the current request (an
    /// older or abandoned one's result must be dropped).
    pub fn finish_draft(&mut self, generation: u64) -> bool {
        if self.draft != Some(generation) {
            return false;
        }
        self.draft = None;
        true
    }

    /// Abandons the AI commit message being written, if any.
    pub fn cancel_draft(&mut self) {
        self.draft = None;
    }

    /// Whether the AI agent is writing a commit message.
    pub fn is_drafting(&self) -> bool {
        self.draft.is_some()
    }

    /// Why an AI commit message cannot be requested now, if it cannot.
    /// (While one is being written, the button stops it.)
    pub fn draft_block(&self) -> DraftBlock {
        if !self.agent_ready {
            DraftBlock::NoAgent
        } else if self.busy {
            DraftBlock::Busy
        } else if self.changes.count(ChangeSide::Staged) == 0
            && self.changes.count(ChangeSide::Unstaged) == 0
        {
            DraftBlock::NoChanges
        } else {
            DraftBlock::None
        }
    }

    /// A commit succeeded: the message is cleared.
    pub fn committed(&mut self) {
        self.message.clear();
        self.history.end_navigation();
    }

    /// Why a commit cannot be made now, if it cannot.
    pub fn commit_block(&self) -> CommitBlock {
        if self.busy {
            CommitBlock::Busy
        } else if self.message.trim().is_empty() {
            CommitBlock::EmptyMessage
        } else if self.changes.has_conflicts() {
            CommitBlock::Conflicts
        } else if self.changes.count(ChangeSide::Staged) == 0
            && !(self.auto_stage && self.changes.count(ChangeSide::Unstaged) > 0)
        {
            CommitBlock::NothingStaged
        } else {
            CommitBlock::None
        }
    }

    /// Whether the last commit can be amended now. The message may be
    /// empty (the last commit's is kept) and nothing needs to be staged
    /// (amending can only reword).
    pub fn can_amend(&self) -> bool {
        !self.busy && self.head.has_commit && !self.changes.has_conflicts()
    }

    /// Whether the commit can be pushed after committing (a branch is
    /// checked out).
    pub fn can_push(&self) -> bool {
        self.head.branch.is_some()
    }

    /// The Changes screen view model.
    pub fn view(&self) -> ChangesViewModel {
        present_changes(&ChangesInput {
            load: self.load,
            changes: &self.changes,
            selection: self.selection.as_ref().map(|s| (s.list, s.path.as_str())),
            diff: self
                .diff
                .as_ref()
                .map(|(selection, diff)| (selection.list, selection.path.as_str(), diff)),
            // Reading the shown file's diff again (the changes were read
            // again) keeps it as it is shown, so its notes and hunk buttons
            // do not flicker; hunk actions still wait for it (`hunk`).
            diff_loading: self.diff_loading
                && self.diff.as_ref().map(|(selection, _)| selection) != self.selection.as_ref(),
            diff_layout: self.diff_view.layout,
            branch: self.head.branch.as_deref(),
            commit_block: self.commit_block(),
            can_amend: self.can_amend(),
            can_push: self.can_push(),
            summary_length: summary_length(&self.message),
            summary_limit: COMMIT_SUMMARY_SOFT_LIMIT,
            busy: self.busy,
            draft_block: self.draft_block(),
            drafting: self.is_drafting(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cherry_git_domain::{DiffLine, DiffLineKind, EntryState};

    fn changes(entries: Vec<WorkingTreeEntry>) -> WorkingTreeChanges {
        WorkingTreeChanges::new(entries)
    }

    fn modified(path: &str) -> WorkingTreeEntry {
        WorkingTreeEntry::tracked(path, EntryState::Unchanged, EntryState::Modified)
    }

    fn staged(path: &str) -> WorkingTreeEntry {
        WorkingTreeEntry::tracked(path, EntryState::Modified, EntryState::Unchanged)
    }

    fn loaded(entries: Vec<WorkingTreeEntry>) -> (ChangesState, Option<DiffRequest>) {
        let mut state = ChangesState::default();
        let generation = state.begin_load();
        let request = state.finish_load(generation, Some(changes(entries)));
        (state, request)
    }

    fn selected_path(state: &ChangesState) -> Option<(ChangeList, String)> {
        state
            .selected()
            .map(|(list, entry)| (list, entry.path.clone()))
    }

    #[test]
    fn the_first_file_is_selected_and_its_diff_requested() {
        let (state, request) = loaded(vec![modified("a"), staged("b")]);
        assert_eq!(
            selected_path(&state),
            Some((ChangeList::Unstaged, "a".into()))
        );
        let request = request.expect("diff requested");
        assert_eq!(request.side, ChangeSide::Unstaged);
        assert_eq!(request.path, "a");
        assert_eq!(state.view().load, ChangesLoad::Ready);
    }

    #[test]
    fn a_staged_file_keeps_the_selection_in_the_other_list() {
        let (mut state, _) = loaded(vec![modified("a"), modified("b")]);
        let generation = state.begin_load();
        let request =
            state.finish_load(generation, Some(changes(vec![staged("a"), modified("b")])));
        assert_eq!(
            selected_path(&state),
            Some((ChangeList::Staged, "a".into()))
        );
        assert_eq!(request.expect("diff").side, ChangeSide::Staged);
    }

    #[test]
    fn a_vanished_file_selects_the_row_at_its_place() {
        let (mut state, _) = loaded(vec![modified("a"), modified("b"), modified("c")]);
        state.select(ChangeList::Unstaged, 1);
        let generation = state.begin_load();
        state.finish_load(
            generation,
            Some(changes(vec![modified("a"), modified("c")])),
        );
        assert_eq!(
            selected_path(&state),
            Some((ChangeList::Unstaged, "c".into()))
        );
        let generation = state.begin_load();
        state.finish_load(generation, Some(changes(vec![modified("a")])));
        assert_eq!(
            selected_path(&state),
            Some((ChangeList::Unstaged, "a".into()))
        );
        let generation = state.begin_load();
        state.finish_load(generation, Some(changes(vec![])));
        assert_eq!(selected_path(&state), None);
        assert!(state.view().diff.is_none());
    }

    #[test]
    fn stale_and_failed_loads() {
        let mut state = ChangesState::default();
        let old = state.begin_load();
        let new = state.begin_load();
        assert!(
            state
                .finish_load(old, Some(changes(vec![modified("a")])))
                .is_none()
        );
        assert_eq!(state.view().load, ChangesLoad::Loading);
        state.finish_load(new, None);
        assert_eq!(state.view().load, ChangesLoad::Failed);
    }

    #[test]
    fn reloading_keeps_the_lists_shown() {
        let (mut state, _) = loaded(vec![modified("a")]);
        state.begin_load();
        assert_eq!(state.view().load, ChangesLoad::Ready);
        assert_eq!(state.view().unstaged.len(), 1);
    }

    #[test]
    fn keyboard_moves_through_all_lists_and_stops_at_the_ends() {
        let (mut state, _) = loaded(vec![
            WorkingTreeEntry::conflict("c"),
            modified("a"),
            staged("b"),
        ]);
        assert_eq!(
            selected_path(&state),
            Some((ChangeList::Conflicts, "c".into()))
        );
        assert!(state.move_selection(1).is_some());
        assert_eq!(
            selected_path(&state),
            Some((ChangeList::Unstaged, "a".into()))
        );
        state.move_selection(5);
        assert_eq!(
            selected_path(&state),
            Some((ChangeList::Staged, "b".into()))
        );
        assert!(state.move_selection(1).is_none(), "already at the end");
        state.move_selection(-10);
        assert_eq!(
            selected_path(&state),
            Some((ChangeList::Conflicts, "c".into()))
        );
    }

    #[test]
    fn conflicted_files_show_an_empty_diff_without_reading_one() {
        let (state, request) = loaded(vec![WorkingTreeEntry::conflict("c")]);
        assert!(request.is_none());
        let diff = state.view().diff.expect("pane shown");
        assert_eq!(diff.list, ChangeList::Conflicts);
        assert!(!diff.loading);
    }

    fn hunk_diff() -> WorkingDiff {
        WorkingDiff {
            lines: vec![DiffLine::new(DiffLineKind::Hunk, None, None, "@@ -1 +1 @@")],
            hunks: vec![HunkId {
                header: "@@ -1 +1 @@".into(),
                body: "-a\n+b\n".into(),
            }],
        }
    }

    #[test]
    fn hunks_come_from_the_shown_diff_of_the_matching_side() {
        let (mut state, request) = loaded(vec![modified("a")]);
        let request = request.expect("diff");
        assert!(state.hunk(0, HunkAction::Stage).is_none(), "still loading");
        state.finish_diff(request.generation, Some(hunk_diff()));
        let (path, hunk) = state.hunk(0, HunkAction::Stage).expect("hunk");
        assert_eq!(path, "a");
        assert_eq!(hunk.header, "@@ -1 +1 @@");
        assert!(state.hunk(0, HunkAction::Discard).is_some());
        assert!(state.hunk(0, HunkAction::Unstage).is_none(), "wrong side");
        assert!(state.hunk(1, HunkAction::Stage).is_none());
        assert_eq!(state.view().diff.expect("pane").hunk_count, 1);
    }

    #[test]
    fn reading_the_shown_diff_again_does_not_show_it_loading() {
        let (mut state, request) = loaded(vec![modified("a"), modified("b")]);
        state.finish_diff(request.expect("diff").generation, Some(hunk_diff()));
        // The changes are read again (e.g. after a fetch): the same file's
        // diff is read again, and its pane must not flicker meanwhile.
        let generation = state.begin_load();
        let reread = state
            .finish_load(
                generation,
                Some(changes(vec![modified("a"), modified("b")])),
            )
            .expect("diff read again");
        assert!(!state.view().diff.expect("pane").loading);
        assert!(
            state.hunk(0, HunkAction::Stage).is_none(),
            "hunks wait for the new diff"
        );
        state.finish_diff(reread.generation, Some(hunk_diff()));
        assert!(state.hunk(0, HunkAction::Stage).is_some());
        // Another file's diff still shows loading until it arrives.
        state.select(ChangeList::Unstaged, 1).expect("diff");
        assert!(state.view().diff.expect("pane").loading);
    }

    #[test]
    fn stale_diffs_are_dropped() {
        let (mut state, first) = loaded(vec![modified("a"), modified("b")]);
        let second = state.select(ChangeList::Unstaged, 1).expect("diff");
        state.finish_diff(first.expect("diff").generation, Some(hunk_diff()));
        assert!(state.view().diff.is_none());
        state.finish_diff(second.generation, None);
        let pane = state.view().diff.expect("pane");
        assert_eq!(pane.path, "b");
        assert!(pane.lines.is_empty());
    }

    #[test]
    fn selecting_the_selected_row_again_reads_nothing() {
        let (mut state, _) = loaded(vec![modified("a")]);
        assert!(state.select(ChangeList::Unstaged, 0).is_none());
        assert!(state.select(ChangeList::Staged, 0).is_none(), "no such row");
    }

    fn with_head(has_commit: bool) -> ChangesState {
        let (mut state, _) = loaded(vec![staged("a")]);
        state.set_head(HeadInfo {
            branch: Some("main".into()),
            has_commit,
            pushed: false,
        });
        state
    }

    #[test]
    fn commit_needs_a_message_staged_files_no_conflicts_and_no_running_work() {
        let mut state = with_head(true);
        assert_eq!(state.commit_block(), CommitBlock::EmptyMessage);
        state.set_message("Fix");
        assert_eq!(state.commit_block(), CommitBlock::None);
        state.set_busy(true);
        assert_eq!(state.commit_block(), CommitBlock::Busy);
        state.set_busy(false);
        let generation = state.begin_load();
        state.finish_load(generation, Some(changes(vec![modified("b")])));
        assert_eq!(state.commit_block(), CommitBlock::NothingStaged);
        let generation = state.begin_load();
        state.finish_load(
            generation,
            Some(changes(vec![WorkingTreeEntry::conflict("c")])),
        );
        assert_eq!(state.commit_block(), CommitBlock::Conflicts);
    }

    #[test]
    fn auto_stage_allows_committing_unstaged_changes_only() {
        let mut state = with_head(true);
        state.set_message("Fix");
        let generation = state.begin_load();
        state.finish_load(generation, Some(changes(vec![modified("b")])));
        assert_eq!(state.commit_block(), CommitBlock::NothingStaged);
        state.set_auto_stage(true);
        assert!(state.auto_stage());
        assert_eq!(state.commit_block(), CommitBlock::None);
        let generation = state.begin_load();
        state.finish_load(generation, Some(changes(Vec::new())));
        assert_eq!(state.commit_block(), CommitBlock::NothingStaged);
        let generation = state.begin_load();
        state.finish_load(
            generation,
            Some(changes(vec![
                modified("b"),
                WorkingTreeEntry::conflict("c"),
            ])),
        );
        assert_eq!(state.commit_block(), CommitBlock::Conflicts);
    }

    #[test]
    fn showing_other_lines_reads_the_diff_again_but_a_new_layout_does_not() {
        use cherry_git_domain::DiffLayout;
        let mut state = ChangesState::default();
        let full = DiffViewPreference {
            context: DiffContext::FullFile,
            layout: DiffLayout::Unified,
        };
        assert!(state.set_diff_view(full).is_none(), "no diff shown yet");
        let (mut state, request) = loaded(vec![modified("a")]);
        let request = request.expect("diff requested");
        assert_eq!(request.context, DiffContext::Changes);
        state.finish_diff(request.generation, Some(hunk_diff()));

        let request = state.set_diff_view(full).expect("read again");
        assert_eq!(
            (request.context, request.path.as_str()),
            (DiffContext::FullFile, "a")
        );
        assert!(
            !state.view().diff.expect("pane").loading,
            "the shown diff stays"
        );
        assert!(
            state.hunk(0, HunkAction::Stage).is_none(),
            "until it is read"
        );
        state.finish_diff(request.generation, Some(hunk_diff()));

        let side_by_side = DiffViewPreference {
            layout: DiffLayout::SideBySide,
            ..full
        };
        assert!(state.set_diff_view(side_by_side).is_none());
        assert_eq!(state.view().diff.expect("pane").split.len(), 1);
        state.reset();
        let generation = state.begin_load();
        let request = state.finish_load(generation, Some(changes(vec![modified("b")])));
        assert_eq!(
            request.expect("diff").context,
            DiffContext::FullFile,
            "kept on reset"
        );
    }

    #[test]
    fn reset_keeps_the_auto_stage_setting() {
        let mut state = ChangesState::default();
        state.set_auto_stage(true);
        state.reset();
        assert!(state.auto_stage());
    }

    #[test]
    fn amend_needs_a_commit_no_conflicts_and_no_running_work() {
        let state = with_head(false);
        assert!(!state.can_amend());
        let mut state = with_head(true);
        assert!(state.can_amend(), "an empty message keeps the last one");
        state.set_busy(true);
        assert!(!state.can_amend());
        state.set_busy(false);
        let generation = state.begin_load();
        state.finish_load(generation, Some(changes(vec![modified("b")])));
        assert!(state.can_amend(), "nothing staged: amending rewords");
        let generation = state.begin_load();
        state.finish_load(
            generation,
            Some(changes(vec![WorkingTreeEntry::conflict("c")])),
        );
        assert!(!state.can_amend());
    }

    #[test]
    fn pushing_needs_a_checked_out_branch() {
        let mut state = with_head(true);
        assert!(state.can_push());
        state.set_head(HeadInfo {
            branch: None,
            has_commit: true,
            pushed: true,
        });
        assert!(!state.can_push());
        assert!(state.head_pushed());
    }

    #[test]
    fn committing_clears_the_message() {
        let mut state = with_head(true);
        state.set_message("Fix");
        state.committed();
        assert_eq!(state.message(), "");
        assert_eq!(state.view().summary_length, 0);
    }

    #[test]
    fn up_and_down_browse_earlier_messages_from_the_edges_of_the_text() {
        let mut state = with_head(true);
        state.set_history(vec!["Second\n\nBody".into(), "First".into()]);
        state.set_message("typed");
        assert!(state.history_step(true, "typed", 5));
        assert_eq!(state.message(), "Second\n\nBody");
        // Caret on the last line: Up moves the caret, not the history.
        assert!(!state.history_step(true, "Second\n\nBody", 12));
        assert!(state.history_step(true, "Second\n\nBody", 0));
        assert_eq!(state.message(), "First");
        assert!(!state.history_step(true, "First", 0), "oldest reached");
        assert!(state.history_step(false, "First", 5));
        // Caret on the first line: Down moves the caret.
        assert!(!state.history_step(false, "Second\n\nBody", 0));
        assert!(state.history_step(false, "Second\n\nBody", 12));
        assert_eq!(state.message(), "typed");
        assert!(!state.history_step(false, "typed", 5), "back at the draft");
    }

    #[test]
    fn editing_committing_or_drafting_stops_browsing() {
        let mut state = with_head(true);
        state.set_history(vec!["Old".into()]);
        assert!(state.history_step(true, "", 0));
        state.set_message("Old edited");
        assert!(!state.history_step(false, "Old edited", 10));

        assert!(state.history_step(true, "Old edited", 0));
        state.committed();
        assert!(!state.history_step(false, "", 0));

        state.begin_draft();
        assert!(!state.history_step(true, "", 0));
        state.cancel_draft();
        state.set_busy(true);
        assert!(!state.history_step(true, "", 0));
    }

    #[test]
    fn reset_forgets_the_repository_but_drops_old_results() {
        let (mut state, _) = loaded(vec![modified("a")]);
        state.set_message("x");
        let old = state.begin_load();
        state.reset();
        assert!(
            state
                .finish_load(old, Some(changes(vec![modified("z")])))
                .is_none()
        );
        assert_eq!(state.message(), "");
        assert_eq!(state.view().load, ChangesLoad::Loading);
        assert!(state.view().unstaged.is_empty());
    }

    #[test]
    fn drafting_needs_an_agent_changes_and_no_running_work() {
        let mut state = ChangesState::default();
        assert_eq!(state.draft_block(), DraftBlock::NoAgent);
        state.set_agent_ready(true);
        assert_eq!(state.draft_block(), DraftBlock::NoChanges);
        let (mut state, _) = loaded(vec![modified("a")]);
        state.set_agent_ready(true);
        assert_eq!(state.draft_block(), DraftBlock::None);
        state.set_busy(true);
        assert_eq!(state.draft_block(), DraftBlock::Busy);
        let (mut state, _) = loaded(vec![staged("b")]);
        state.set_agent_ready(true);
        assert_eq!(state.view().draft_block, DraftBlock::None);
    }

    #[test]
    fn only_the_current_draft_request_finishes() {
        let mut state = ChangesState::default();
        let first = state.begin_draft();
        let second = state.begin_draft();
        assert!(state.view().drafting);
        assert!(!state.finish_draft(first));
        assert!(state.is_drafting());
        assert!(state.finish_draft(second));
        assert!(!state.is_drafting());
        assert!(!state.finish_draft(second));
    }

    #[test]
    fn a_cancelled_draft_is_dropped() {
        let mut state = ChangesState::default();
        let generation = state.begin_draft();
        state.cancel_draft();
        assert!(!state.is_drafting());
        assert!(!state.finish_draft(generation));
    }

    #[test]
    fn reset_keeps_the_agent_and_drops_the_draft() {
        let mut state = ChangesState::default();
        state.set_agent_ready(true);
        let generation = state.begin_draft();
        state.reset();
        assert!(!state.is_drafting());
        assert!(!state.finish_draft(generation));
        assert_ne!(state.draft_block(), DraftBlock::NoAgent);
    }
}
