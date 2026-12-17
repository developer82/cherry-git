//! Presentation state of the open repository: what is open or opening, the
//! recent list, the selected history row and file, and their details.
//!
//! Pure data and transitions, without Slint or threads, so every workflow
//! (open, fail, select, stale results) is unit-tested directly. Requests
//! carry a generation number; results for an older generation are ignored,
//! so a slow answer never overwrites a newer choice.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

use cherry_git_application::{ApplicationError, GitError, OpenedRepository};
use std::collections::{BTreeSet, HashMap};

use cherry_git_domain::{
    Bookmark, Bookmarks, BranchLayout, ChangeDetails, ChangeTarget, ContextItem, DescriptionLinks,
    DiffContext, DiffLayout, DiffLine, DiffViewPreference, EditorRules, FolderPath,
    RecentRepositories, RepositorySnapshot, TagFolderTree, WorkingTreeStatus, is_media_path,
};

use crate::code_surface_controller::{DiffOrigin, DiffSpec, ShownDiff};
use crate::presenters::{
    BranchRow, BranchTreeInput, ExpandedSections, PickedRef, RemoteTreeInput, SidebarInput, TagRow,
    apply_editor_rules, branch_folders, commit_link, default_selection, message_parts,
    present_branch_tree, present_change_details, present_remote_tree, present_repository_history,
    present_sidebar, present_status_bar, present_tag_tree, select_row, side_by_side,
    starts_expanded, trailing_whitespace_lines,
};
use crate::view_models::{
    AgentTabStateView, CommitDetailViewModel, CommitRowKind, HistoryFilter, HistoryViewModel,
    RepositoryErrorKind, RepositoryErrorView, SidebarSectionKind, SidebarViewModel,
    StatusBarViewModel, WorkspaceKind,
};

/// A request to load the details (and one file's diff) of a history row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DetailsRequest {
    pub generation: u64,
    pub root: PathBuf,
    pub target: ChangeTarget,
    /// The file whose diff to load when it is still changed (the one shown
    /// when the same details are read again); otherwise the first file.
    pub file: Option<String>,
    /// Which lines of that diff to read.
    pub context: DiffContext,
}

/// Index of the file among `paths` whose diff is shown with newly read
/// details: `preferred` when it is listed, otherwise the first file.
pub(crate) fn shown_file<'a>(
    mut paths: impl ExactSizeIterator<Item = &'a str>,
    preferred: Option<&str>,
) -> Option<usize> {
    let count = paths.len();
    preferred
        .and_then(|preferred| paths.position(|path| path == preferred))
        .or((count > 0).then_some(0))
}

/// A request to load the diff of one changed file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffRequest {
    pub generation: u64,
    pub root: PathBuf,
    pub target: ChangeTarget,
    pub path: String,
    /// Which lines to read.
    pub context: DiffContext,
}

/// Result of picking a branch or tag in the sidebar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RefSelection {
    /// History row now selected; `None` when the commit the branch or tag
    /// points at is not in the loaded history (or there is no such ref).
    pub row: Option<usize>,
    /// Request for the selected row's details.
    pub details: Option<DetailsRequest>,
}

/// History rows of `snapshot` listing `filter`'s commits, with row
/// `selected` selected, and what each row describes. A graph that cannot be
/// laid out leaves the history empty.
fn history_rows(
    snapshot: &RepositorySnapshot,
    selected: Option<usize>,
    filter: HistoryFilter,
) -> (HistoryViewModel, Vec<ChangeTarget>) {
    present_repository_history(snapshot, selected, filter).unwrap_or_else(|error| {
        tracing::error!(%error, "could not lay out the commit graph");
        (HistoryViewModel::default(), Vec::new())
    })
}

/// Everything the window shows about repositories.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct RepositoryViews {
    pub sidebar: SidebarViewModel,
    /// Shared with the state: the same allocation as in the views before
    /// means that nothing in it changed (as long as those are kept).
    pub history: Rc<HistoryViewModel>,
    /// As `history`.
    pub commit_detail: Rc<CommitDetailViewModel>,
    /// Whether the user has asked for commit details, which opens the
    /// inspector. The default selection on opening does not count.
    pub details_open: bool,
    pub status_bar: StatusBarViewModel,
    /// Repository name for the title bar; empty when none is open.
    pub title: String,
}

/// UI-thread repository state. See the module documentation.
#[derive(Debug, Default)]
pub(crate) struct RepositoryState {
    snapshot: Option<RepositorySnapshot>,
    recent: RecentRepositories,
    recent_branches: Vec<Option<String>>,
    opening: Option<PathBuf>,
    error: Option<RepositoryErrorView>,
    /// Changed through [`Rc::make_mut`], so views handed out keep theirs.
    history: Rc<HistoryViewModel>,
    targets: Vec<ChangeTarget>,
    selected_row: Option<usize>,
    /// Set when the user selects a history row or a ref; cleared when they
    /// close the inspector. Kept when another repository opens.
    details_open: bool,
    details: Option<ChangeDetails>,
    selected_file: Option<usize>,
    diff: Vec<DiffLine>,
    /// The details generation `diff` was read for.
    diff_version: u64,
    /// The commit details as last presented; cleared by
    /// [`Self::forget_detail_view`] when anything they are made from changes.
    detail_view: RefCell<Option<Rc<CommitDetailViewModel>>>,
    open_generation: u64,
    details_generation: u64,
    /// Sidebar sections showing their items; kept when another repository
    /// opens.
    expanded_sections: ExpandedSections,
    /// Branch or tag picked in the sidebar; cleared when another row is
    /// selected or a repository opens (the checked-out branch is then
    /// highlighted).
    picked: Option<PickedRef>,
    /// History rows marked to add to the agent chat together.
    marked: BTreeSet<usize>,
    /// Row a Shift-click range starts from.
    mark_anchor: Option<usize>,
    /// The open repository's tag folders (empty until loaded).
    tag_folders: TagFolderTree,
    /// The open repository's description links (empty until loaded).
    description_links: DescriptionLinks,
    /// The open repository's commit bookmarks (empty until loaded).
    bookmarks: Bookmarks,
    /// Tag folders showing their contents (presentation state; folders
    /// start collapsed).
    expanded_folders: BTreeSet<FolderPath>,
    /// How the sidebar lists local branches (the user's setting).
    branch_layout: BranchLayout,
    /// How diffs are shown (the user's setting).
    diff_view: DiffViewPreference,
    /// Branch folders (full paths) showing their contents (presentation
    /// state). On opening another repository only the folders holding the
    /// checked-out branch are open.
    expanded_branch_folders: BTreeSet<String>,
    /// Remote branch folders (full paths, e.g. `origin/feature`) showing
    /// their contents (presentation state; they start collapsed, also when
    /// another repository opens).
    expanded_remote_folders: BTreeSet<String>,
    /// EditorConfig rules of the file whose diff is shown (by path).
    diff_rules: Option<(String, EditorRules)>,
    /// The workspace screen in the main content (presentation state; kept
    /// when another repository opens).
    active_view: WorkspaceKind,
    /// Whether the sidebar offers the Readme screen (set by the Readme
    /// controller: the repository has a README and the setting shows it).
    readme: bool,
    /// Whether the user's setting hides the sidebar's Dashboard entry.
    dashboard_hidden: bool,
    /// Whether the user's setting hides the sidebar's Files entry.
    files_hidden: bool,
    /// Which commits the history lists (presentation state; kept when the
    /// open repository refreshes, reset when another one opens).
    history_filter: HistoryFilter,
    /// What the agents of each repository are doing (repository menu
    /// badges; presentation state).
    agent_badges: Vec<(PathBuf, AgentTabStateView)>,
}

impl RepositoryState {
    /// State with no repository open and `recent` as the recent list.
    pub fn new(recent: RecentRepositories) -> Self {
        Self {
            recent,
            ..Self::default()
        }
    }

    /// The open repository, if any.
    pub fn snapshot(&self) -> Option<&RepositorySnapshot> {
        self.snapshot.as_ref()
    }

    /// The selected history row, if any.
    #[must_use]
    pub fn selected_row(&self) -> Option<usize> {
        self.selected_row
    }

    /// The recent repositories.
    pub fn recent(&self) -> &RecentRepositories {
        &self.recent
    }

    /// The folder being opened, if any.
    #[cfg(test)]
    pub fn opening(&self) -> Option<&Path> {
        self.opening.as_deref()
    }

    /// Starts opening `path`; returns the generation its result must carry.
    pub fn begin_open(&mut self, path: PathBuf) -> u64 {
        self.open_generation += 1;
        self.opening = Some(path);
        self.open_generation
    }

    /// Applies the result of opening for `generation`. On success the
    /// repository replaces the open one, the default row is selected, and
    /// the request for its details is returned. On failure the open
    /// repository (if any) stays and the error is shown. Stale results are
    /// ignored.
    pub fn finish_open(
        &mut self,
        generation: u64,
        result: Result<OpenedRepository, ApplicationError>,
    ) -> Option<DetailsRequest> {
        if generation != self.open_generation {
            return None;
        }
        let path = self.opening.take().unwrap_or_default();
        match result {
            Ok(opened) => {
                self.error = None;
                self.replace_recent(opened.recent);
                // The opened repository's branch is known now (e.g. after a
                // switch); the others' are read again in the background.
                if let Some(index) = self
                    .recent
                    .iter()
                    .position(|path| path == opened.snapshot.root.as_path())
                {
                    self.recent_branches.resize(self.recent.len(), None);
                    self.recent_branches[index] =
                        opened.snapshot.head.branch_name().map(str::to_owned);
                }
                if self.snapshot.as_ref().map(|shown| &shown.root) != Some(&opened.snapshot.root) {
                    // Another repository: its folders load separately, and
                    // its whole history is listed.
                    self.history_filter = HistoryFilter::All;
                    self.tag_folders = TagFolderTree::default();
                    self.description_links = DescriptionLinks::default();
                    self.bookmarks = Bookmarks::default();
                    self.expanded_folders.clear();
                    self.expanded_remote_folders.clear();
                    self.expanded_branch_folders = opened
                        .snapshot
                        .head
                        .branch_name()
                        .map(branch_folders)
                        .unwrap_or_default()
                        .into_iter()
                        .collect();
                }
                self.picked = None;
                self.marked.clear();
                self.mark_anchor = None;
                let selected = default_selection(&opened.snapshot, self.history_filter);
                let (history, targets) =
                    history_rows(&opened.snapshot, selected, self.history_filter);
                self.history = Rc::new(history);
                self.targets = targets;
                self.link_history();
                self.snapshot = Some(opened.snapshot);
                self.select(selected.filter(|&row| row < self.targets.len()))
            }
            Err(error) => {
                tracing::warn!(
                    path = %path.display(),
                    error = &error as &dyn std::error::Error,
                    "could not open repository"
                );
                self.error = Some(repository_error(&path, &error));
                None
            }
        }
    }

    /// Which commits the history lists.
    #[must_use]
    pub fn history_filter(&self) -> HistoryFilter {
        self.history_filter
    }

    /// Lists every commit or only the unpushed ones. The selected and
    /// marked rows stay selected and marked when they are still listed; a
    /// selected row that is not is replaced by the default row, whose
    /// details request is returned. Without a repository only the choice
    /// is kept.
    pub fn set_history_filter(&mut self, filter: HistoryFilter) -> Option<DetailsRequest> {
        if filter == self.history_filter {
            return None;
        }
        self.history_filter = filter;
        let snapshot = self.snapshot.as_ref()?;
        let target_of = |row: usize| self.targets.get(row).cloned();
        let selected = self.selected_row.and_then(target_of);
        let marked: Vec<ChangeTarget> = self
            .marked
            .iter()
            .filter_map(|&row| target_of(row))
            .collect();
        let (history, targets) = history_rows(snapshot, None, filter);
        let row_of = |target: &ChangeTarget| targets.iter().position(|shown| shown == target);
        self.marked = marked.iter().filter_map(row_of).collect();
        self.mark_anchor = None;
        let kept = selected.as_ref().and_then(row_of);
        let fallback = default_selection(snapshot, filter);
        self.history = Rc::new(history);
        self.targets = targets;
        self.link_history();
        self.show_marks();
        match (selected, kept) {
            // Nothing (or a stash) was selected: nothing to replace.
            (None, _) => None,
            (Some(_), Some(row)) => {
                self.selected_row = Some(row);
                select_row(Rc::make_mut(&mut self.history), Some(row));
                None
            }
            (Some(_), None) => self.select(fallback.filter(|&row| row < self.targets.len())),
        }
    }

    /// Full id of the commit in the selected history row, if a commit (not
    /// the working tree) is selected.
    #[must_use]
    pub fn selected_commit(&self) -> Option<&str> {
        match self.targets.get(self.selected_row?)? {
            ChangeTarget::Commit(id) => Some(id),
            ChangeTarget::WorkingTree | ChangeTarget::Stash(_) | ChangeTarget::Comparison(_) => {
                None
            }
        }
    }

    /// Abbreviated id of the commit in history row `index`, as the table
    /// shows it, or `None` for the working-tree row or a missing row.
    #[must_use]
    pub fn short_commit_id(&self, index: usize) -> Option<&str> {
        let row = self.history.rows.get(index)?;
        match row.kind {
            CommitRowKind::Commit => Some(&row.sha),
            CommitRowKind::WorkingTree { .. } => None,
        }
    }

    /// Full and abbreviated ids of the commit in history row `index`, or
    /// `None` for the working-tree row or a missing row.
    #[must_use]
    pub fn commit_ids(&self, index: usize) -> Option<(&str, &str)> {
        match self.targets.get(index)? {
            ChangeTarget::Commit(id) => Some((id, self.short_commit_id(index)?)),
            ChangeTarget::WorkingTree | ChangeTarget::Stash(_) | ChangeTarget::Comparison(_) => {
                None
            }
        }
    }

    /// Marks history row `index` for the agent chat (or unmarks it). With
    /// `range`, marks every row from the last marked (or selected) row to
    /// `index` instead.
    pub fn mark_row(&mut self, index: usize, range: bool) {
        if index >= self.targets.len() {
            return;
        }
        match (range, self.mark_anchor.or(self.selected_row)) {
            (true, Some(anchor)) => {
                let (start, end) = (anchor.min(index), anchor.max(index));
                self.marked.extend(start..=end);
            }
            _ => {
                if !self.marked.remove(&index) {
                    self.marked.insert(index);
                }
            }
        }
        self.mark_anchor = Some(index);
        self.show_marks();
    }

    /// Unmarks every row.
    pub fn clear_marks(&mut self) {
        self.marked.clear();
        self.mark_anchor = None;
        self.show_marks();
    }

    /// Number of marked rows.
    #[must_use]
    pub fn marked_count(&self) -> usize {
        self.marked.len()
    }

    fn show_marks(&mut self) {
        for (index, row) in Rc::make_mut(&mut self.history).rows.iter_mut().enumerate() {
            row.marked = self.marked.contains(&index);
        }
    }

    /// What to put in the agent's context for history row `index`: every
    /// marked row when `index` is marked (or `None`), else that row.
    #[must_use]
    pub fn context_items(&self, index: Option<usize>) -> Vec<ContextItem> {
        let rows: Vec<usize> = match index {
            Some(index) if !self.marked.contains(&index) => vec![index],
            _ => self.marked.iter().copied().collect(),
        };
        rows.into_iter()
            .filter_map(|row| self.row_context(row))
            .collect()
    }

    /// What to pin for history row `index` alone (ignoring the marks), if
    /// it exists.
    #[must_use]
    pub fn row_context(&self, index: usize) -> Option<ContextItem> {
        let target = self.targets.get(index)?;
        let view = self.history.rows.get(index)?;
        Some(match target {
            ChangeTarget::Commit(id) => ContextItem::Commit {
                id: id.clone(),
                short_id: view.sha.clone(),
                subject: view.message.clone(),
            },
            // History rows are never stashes or comparisons.
            ChangeTarget::WorkingTree | ChangeTarget::Stash(_) | ChangeTarget::Comparison(_) => {
                ContextItem::WorkingTree
            }
        })
    }

    /// History row of the commit whose id starts with `prefix`.
    #[must_use]
    pub fn row_of_commit(&self, prefix: &str) -> Option<usize> {
        let prefix = prefix.to_ascii_lowercase();
        self.targets.iter().position(|target| {
            matches!(target, ChangeTarget::Commit(id) if !prefix.is_empty() && id.starts_with(&prefix))
        })
    }

    /// Selects history row `index`; returns the request for its details,
    /// or `None` if there is no such row.
    pub fn select_row(&mut self, index: usize) -> Option<DetailsRequest> {
        if index >= self.targets.len() {
            return None;
        }
        self.picked = None;
        self.details_open = true;
        self.select(Some(index))
    }

    /// The history row `delta` rows from the selected one (negative is up),
    /// kept within the listed rows; the first row when nothing is selected.
    /// `None` when no rows are listed or the selection would not move.
    #[must_use]
    pub fn row_after_step(&self, delta: isize) -> Option<usize> {
        let last = self.targets.len().checked_sub(1)?;
        let next = match self.selected_row {
            Some(row) => row.saturating_add_signed(delta).min(last),
            None => 0,
        };
        (self.selected_row != Some(next)).then_some(next)
    }

    /// Hides the commit details (the user closed the inspector). The
    /// selection stays; selecting a row or a ref shows the details again.
    pub fn close_details(&mut self) {
        self.details_open = false;
    }

    /// Picks tag `index` (in the sidebar's order) and selects the history
    /// row of the commit it points at. The tag is highlighted even when its
    /// commit is not in the loaded history; the row selection then stays.
    pub fn select_tag(&mut self, index: usize) -> RefSelection {
        let picked = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.tags.get(index))
            .map(|tag| (PickedRef::Tag(tag.name.clone()), tag.target.clone()));
        self.pick(picked)
    }

    /// Picks local branch `index` (in the sidebar's order) and selects the
    /// history row of its tip, like [`Self::select_tag`].
    pub fn select_branch(&mut self, index: usize) -> RefSelection {
        let picked = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.local_branches.get(index))
            .map(|branch| (PickedRef::Branch(branch.name.clone()), branch.tip.clone()));
        self.pick(picked)
    }

    /// Picks remote-tracking branch `index` (in the repository's list of
    /// remote-tracking branches) and selects the history row of its tip,
    /// like [`Self::select_tag`].
    pub fn select_remote(&mut self, index: usize) -> RefSelection {
        let picked = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.remote_branches.get(index))
            .map(|branch| (PickedRef::Remote(branch.name.clone()), branch.tip.clone()));
        self.pick(picked)
    }

    /// Picks stash `index` (in the sidebar's order) and shows it in the
    /// inspector, like a commit: the history selection is cleared, since
    /// stashes are not history rows. Returns the request for its details,
    /// or `None` if there is no such stash.
    pub fn select_stash(&mut self, index: usize) -> Option<DetailsRequest> {
        let id = self.snapshot.as_ref()?.stashes.get(index)?.id.clone();
        self.picked = Some(PickedRef::Stash(id.clone()));
        self.details_open = true;
        self.select_target(None, Some(ChangeTarget::Stash(id)))
    }

    /// Shows the working directory compared with the commit in history row
    /// `index` in the inspector: the history selection is cleared, since
    /// the comparison is not a history row. Returns the request for its
    /// details, or `None` for the working-tree row or a missing row.
    pub fn select_comparison(&mut self, index: usize) -> Option<DetailsRequest> {
        let (id, _) = self.commit_ids(index)?;
        let id = id.to_owned();
        self.picked = None;
        self.details_open = true;
        self.select_target(None, Some(ChangeTarget::Comparison(id)))
    }

    /// The web page of the commit in history row `index` on the site of the
    /// main remote, or `None` for the working-tree row, a missing row, or a
    /// remote without commit pages.
    #[must_use]
    pub fn commit_link(&self, index: usize) -> Option<String> {
        let (id, _) = self.commit_ids(index)?;
        commit_link(self.snapshot.as_ref()?, id)
    }

    /// The stash shown in the inspector, if one is: its commit id and its
    /// index in the stash list.
    #[must_use]
    pub fn shown_stash(&self) -> Option<(&str, usize)> {
        let Some(PickedRef::Stash(id)) = &self.picked else {
            return None;
        };
        let index = self
            .snapshot
            .as_ref()?
            .stashes
            .iter()
            .position(|stash| stash.id == *id)?;
        Some((id, index))
    }

    /// Highlights `picked` (a ref and the commit it points at) and selects
    /// that commit's history row when it is loaded.
    fn pick(&mut self, picked: Option<(PickedRef, String)>) -> RefSelection {
        let Some((picked, commit)) = picked else {
            return RefSelection::default();
        };
        self.picked = Some(picked);
        match self.row_of_commit(&commit) {
            Some(row) => {
                self.details_open = true;
                RefSelection {
                    row: Some(row),
                    details: self.select(Some(row)),
                }
            }
            None => RefSelection::default(),
        }
    }

    fn select(&mut self, row: Option<usize>) -> Option<DetailsRequest> {
        let target = row.and_then(|row| self.targets.get(row)).cloned();
        self.select_target(row, target)
    }

    /// Selects history row `row` (or none) and requests the details of
    /// `target` (the row's, or a stash's).
    fn select_target(
        &mut self,
        row: Option<usize>,
        target: Option<ChangeTarget>,
    ) -> Option<DetailsRequest> {
        self.details_generation += 1;
        self.selected_row = row;
        // The same details read again (e.g. the repository was read again
        // after a fetch) stay shown until the new ones arrive, so the
        // inspector does not blank and flicker.
        let same = target.is_some()
            && self.details.as_ref().map(|details| &details.target) == target.as_ref();
        if !same {
            self.details = None;
            self.selected_file = None;
            self.diff.clear();
        }
        self.forget_detail_view();
        select_row(Rc::make_mut(&mut self.history), row);
        let root = self.snapshot.as_ref()?.root.clone();
        let target = target?;
        Some(self.details_request(root, target))
    }

    /// A request for `target`'s details at the current generation, keeping
    /// the shown file when they are the shown details.
    fn details_request(&self, root: PathBuf, target: ChangeTarget) -> DetailsRequest {
        let file = self
            .details
            .as_ref()
            .filter(|details| details.target == target)
            .and_then(|_| self.diff_path());
        DetailsRequest {
            generation: self.details_generation,
            root,
            target,
            file,
            context: self.diff_view.context,
        }
    }

    /// Applies loaded details (and the first file's diff) for `generation`.
    /// Failures leave the details empty.
    pub fn finish_details(
        &mut self,
        generation: u64,
        result: Result<(ChangeDetails, Vec<DiffLine>), ApplicationError>,
    ) {
        if generation != self.details_generation {
            return;
        }
        self.diff_version = generation;
        self.forget_detail_view();
        match result {
            Ok((details, diff)) => {
                // The loader read the diff of the shown file when it is
                // still changed (see `DetailsRequest::file`).
                let shown = self.diff_path();
                self.selected_file = shown_file(
                    details.files.iter().map(|file| file.path.as_str()),
                    shown.as_deref(),
                );
                self.details = Some(details);
                self.diff = diff;
            }
            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "could not load change details"
                );
            }
        }
    }

    /// Selects changed file `index` of the shown details; returns the
    /// request for its diff, or `None` if there is no such file.
    pub fn select_file(&mut self, index: usize) -> Option<DiffRequest> {
        let details = self.details.as_ref()?;
        let path = details.files.get(index)?.path.clone();
        let target = details.target.clone();
        let root = self.snapshot.as_ref()?.root.clone();
        self.details_generation += 1;
        self.selected_file = Some(index);
        self.diff.clear();
        self.forget_detail_view();
        Some(DiffRequest {
            generation: self.details_generation,
            root,
            target,
            path,
            context: self.diff_view.context,
        })
    }

    /// Sets how diffs are shown. Returns the shown file's diff to read
    /// again when other lines are to be shown; the shown diff stays until
    /// it is read.
    pub fn set_diff_view(&mut self, diff_view: DiffViewPreference) -> Option<DiffRequest> {
        let reread = diff_view.context != self.diff_view.context;
        self.diff_view = diff_view;
        self.forget_detail_view();
        if !reread {
            return None;
        }
        let path = self.diff_path()?;
        let target = self.details.as_ref()?.target.clone();
        let root = self.snapshot.as_ref()?.root.clone();
        self.details_generation += 1;
        Some(DiffRequest {
            generation: self.details_generation,
            root,
            target,
            path,
            context: diff_view.context,
        })
    }

    /// Applies a loaded diff for `generation`. Failures leave it empty.
    pub fn finish_diff(
        &mut self,
        generation: u64,
        result: Result<Vec<DiffLine>, ApplicationError>,
    ) {
        if generation != self.details_generation {
            return;
        }
        self.diff_version = generation;
        self.forget_detail_view();
        match result {
            Ok(diff) => self.diff = diff,
            Err(error) => tracing::warn!(
                error = &error as &dyn std::error::Error,
                "could not load diff"
            ),
        }
    }

    /// Replaces the recent repositories (after the user changed them); their
    /// branches are read again.
    pub fn set_recent(&mut self, recent: RecentRepositories) {
        self.replace_recent(recent);
    }

    /// Replaces the recent repositories, keeping the known branch of each
    /// repository still listed until its branches are read again, so a
    /// reopen or reorder does not blank (flicker) the menu's branches.
    fn replace_recent(&mut self, recent: RecentRepositories) {
        if recent == self.recent {
            return;
        }
        let known: HashMap<&Path, &Option<String>> =
            self.recent.iter().zip(&self.recent_branches).collect();
        let branches = recent
            .iter()
            .map(|path| known.get(path).and_then(|branch| (*branch).clone()))
            .collect();
        self.recent_branches = branches;
        self.recent = recent;
    }

    /// Records the branches of the recent repositories, if `recent` is still
    /// the current list.
    pub fn set_recent_branches(
        &mut self,
        recent: &RecentRepositories,
        branches: Vec<Option<String>>,
    ) {
        if *recent == self.recent {
            self.recent_branches = branches;
        }
    }

    /// Path of the file whose diff is shown, if any.
    #[must_use]
    pub fn diff_path(&self) -> Option<String> {
        let details = self.details.as_ref()?;
        Some(details.files.get(self.selected_file?)?.path.clone())
    }

    /// The shown file's diff for the embedded code editor.
    pub(crate) fn shown_diff(&self) -> ShownDiff {
        if self.diff_version != self.details_generation {
            return ShownDiff::Loading;
        }
        let (Some(details), Some(path), Some(snapshot)) =
            (&self.details, self.diff_path(), &self.snapshot)
        else {
            return ShownDiff::Nothing;
        };
        if self.diff.is_empty() && !is_media_path(&path) {
            return ShownDiff::Nothing;
        }
        let rules = self
            .diff_rules
            .as_ref()
            .filter(|(file, _)| *file == path)
            .map(|(_, rules)| rules);
        let trim = rules.is_some_and(|rules| rules.trim_trailing_whitespace == Some(true));
        ShownDiff::Ready(Box::new(DiffSpec {
            root: snapshot.root.clone(),
            origin: DiffOrigin::Target(details.target.clone()),
            version: self.diff_version,
            has_lines: !self.diff.is_empty(),
            view: self.diff_view,
            hunks: Vec::new(),
            actions: Vec::new(),
            guide_column: rules
                .and_then(|rules| rules.max_line_length)
                .map(usize::from),
            trailing_whitespace: if trim {
                trailing_whitespace_lines(&self.diff)
            } else {
                Vec::new()
            },
            path,
        }))
    }

    /// Records the EditorConfig rules of the file at `path`.
    pub fn set_diff_rules(&mut self, path: String, rules: EditorRules) {
        self.diff_rules = Some((path, rules));
        self.forget_detail_view();
    }

    /// Replaces the tag folders (loaded or changed in the background).
    /// Expanded folders that no longer exist are forgotten.
    pub fn set_tag_folders(&mut self, folders: TagFolderTree) {
        self.expanded_folders
            .retain(|path| folders.folder(path).is_some());
        self.tag_folders = folders;
    }

    /// The tag folders.
    #[must_use]
    pub fn tag_folders(&self) -> &TagFolderTree {
        &self.tag_folders
    }

    /// Replaces the description links (loaded or changed in the
    /// background).
    pub fn set_description_links(&mut self, links: DescriptionLinks) {
        self.description_links = links;
        self.forget_detail_view();
        self.link_history();
    }

    /// Cuts the history subjects into plain text and description links
    /// (once per history or rule change, not on every render).
    fn link_history(&mut self) {
        for row in &mut Rc::make_mut(&mut self.history).rows {
            row.message_parts = message_parts(&row.message, &self.description_links);
        }
    }

    /// The description links.
    #[must_use]
    pub fn description_links(&self) -> &DescriptionLinks {
        &self.description_links
    }

    /// Replaces the commit bookmarks (loaded or changed in the background).
    pub fn set_bookmarks(&mut self, bookmarks: Bookmarks) {
        self.bookmarks = bookmarks;
    }

    /// The commit bookmarks.
    #[must_use]
    pub fn bookmarks(&self) -> &Bookmarks {
        &self.bookmarks
    }

    /// The bookmark on row `index` of the sidebar's Bookmarks section.
    #[must_use]
    pub fn bookmark_row(&self, index: usize) -> Option<&Bookmark> {
        self.bookmarks.entries().get(index)
    }

    /// Shows or hides the contents of tag folder `path`.
    pub fn toggle_folder(&mut self, path: &FolderPath) {
        if !self.expanded_folders.remove(path) {
            self.expanded_folders.insert(path.clone());
        }
    }

    /// Shows the contents of tag folder `path` (and its parents).
    pub fn expand_folder(&mut self, path: &FolderPath) {
        let mut current = Some(path.clone());
        while let Some(folder) = current {
            current = folder.parent();
            self.expanded_folders.insert(folder);
        }
    }

    /// What row `index` of the Tags section is.
    #[must_use]
    pub fn tag_row(&self, index: usize) -> Option<TagRow> {
        let snapshot = self.snapshot.as_ref()?;
        present_tag_tree(
            &snapshot.tags,
            &self.tag_folders,
            &self.expanded_folders,
            None,
        )
        .rows
        .get(index)
        .cloned()
    }

    /// Sets how the sidebar lists local branches.
    pub fn set_branch_layout(&mut self, layout: BranchLayout) {
        self.branch_layout = layout;
    }

    /// What the agents of each repository are doing, for the repository
    /// menu's badges. Returns whether that changed.
    pub fn set_agent_badges(&mut self, badges: Vec<(PathBuf, AgentTabStateView)>) -> bool {
        let changed = self.agent_badges != badges;
        self.agent_badges = badges;
        changed
    }

    /// Shows or hides the contents of branch folder `path` (e.g.
    /// `feature/ui`).
    pub fn toggle_branch_folder(&mut self, path: &str) {
        if !self.expanded_branch_folders.remove(path) {
            self.expanded_branch_folders.insert(path.to_owned());
        }
    }

    /// What row `index` of the Branches section is.
    #[must_use]
    pub fn branch_row(&self, index: usize) -> Option<BranchRow> {
        let snapshot = self.snapshot.as_ref()?;
        present_branch_tree(&BranchTreeInput {
            branches: &snapshot.local_branches,
            head: None,
            selected: None,
            layout: self.branch_layout,
            expanded: &self.expanded_branch_folders,
            working_changes: None,
        })
        .rows
        .get(index)
        .cloned()
    }

    /// Index in the local branches of the branch on row `index` of the
    /// Branches section; `None` for a folder or a missing row.
    #[must_use]
    pub fn branch_at_row(&self, index: usize) -> Option<usize> {
        match self.branch_row(index)? {
            BranchRow::Branch(branch) => Some(branch),
            BranchRow::Folder(_) => None,
        }
    }

    /// Shows or hides the contents of remote branch folder `path` (e.g.
    /// `origin/feature`).
    pub fn toggle_remote_folder(&mut self, path: &str) {
        if !self.expanded_remote_folders.remove(path) {
            self.expanded_remote_folders.insert(path.to_owned());
        }
    }

    /// What row `index` of the Remotes section is.
    #[must_use]
    pub fn remote_row(&self, index: usize) -> Option<BranchRow> {
        let snapshot = self.snapshot.as_ref()?;
        present_remote_tree(&RemoteTreeInput {
            branches: &snapshot.remote_branches,
            selected: None,
            layout: self.branch_layout,
            expanded: &self.expanded_remote_folders,
        })
        .rows
        .get(index)
        .cloned()
    }

    /// Names of the open repository's tags.
    #[must_use]
    pub fn tag_names(&self) -> Vec<String> {
        self.snapshot
            .as_ref()
            .map(|snapshot| snapshot.tags.iter().map(|tag| tag.name.clone()).collect())
            .unwrap_or_default()
    }

    /// Expands sidebar section `kind` if collapsed, collapses it if expanded.
    pub fn toggle_section(&mut self, kind: SidebarSectionKind) {
        let default = starts_expanded(kind, self.snapshot.as_ref());
        self.expanded_sections.toggle(kind, default);
    }

    /// Takes newly read counts of the uncommitted changes without reading
    /// the whole repository again (files changed on disk). Returns `None`
    /// when the history must be read again instead (the uncommitted-changes
    /// row appears or goes away), otherwise the request to read the
    /// uncommitted changes' details again when that row is selected.
    pub fn update_working_tree(
        &mut self,
        status: WorkingTreeStatus,
    ) -> Option<Option<DetailsRequest>> {
        let snapshot = self.snapshot.as_mut()?;
        if snapshot.working_tree.is_clean() != status.is_clean() {
            return None;
        }
        snapshot.working_tree = status;
        let root = snapshot.root.clone();
        for row in &mut Rc::make_mut(&mut self.history).rows {
            if let CommitRowKind::WorkingTree { changed_files } = &mut row.kind {
                *changed_files = status.changed;
            }
        }
        let selected = self
            .selected_row
            .and_then(|row| self.targets.get(row))
            .filter(|target| **target == ChangeTarget::WorkingTree);
        // A comparison with the working directory changes with it too.
        let compared = self
            .details
            .as_ref()
            .map(|details| &details.target)
            .filter(|target| matches!(target, ChangeTarget::Comparison(_)));
        let Some(target) = selected.or(compared).cloned() else {
            return Some(None);
        };
        // The shown details stay until the new ones arrive.
        self.details_generation += 1;
        Some(Some(self.details_request(root, target)))
    }

    /// The workspace screen shown in the main content.
    pub fn active_view(&self) -> WorkspaceKind {
        self.active_view
    }

    /// Shows the `view` workspace screen.
    pub fn set_active_view(&mut self, view: WorkspaceKind) {
        self.active_view = view;
    }

    /// Offers or withdraws the sidebar's Readme entry.
    pub fn set_readme_offered(&mut self, offered: bool) {
        self.readme = offered;
    }

    /// Offers or withdraws the sidebar's Dashboard entry.
    pub fn set_dashboard_offered(&mut self, offered: bool) {
        self.dashboard_hidden = !offered;
    }

    /// Whether the sidebar offers the Dashboard entry.
    pub fn dashboard_offered(&self) -> bool {
        !self.dashboard_hidden
    }

    /// Offers or withdraws the sidebar's Files entry.
    pub fn set_files_offered(&mut self, offered: bool) {
        self.files_hidden = !offered;
    }

    /// Presents the commit details again at the next [`Self::views`]. Call
    /// it when the details, the diff, or how they are shown change.
    fn forget_detail_view(&mut self) {
        self.detail_view.get_mut().take();
    }

    /// The commit details, presented once until something in them changes:
    /// a diff can be long, and most renders have nothing to do with it.
    fn detail_view(&self) -> Rc<CommitDetailViewModel> {
        Rc::clone(
            self.detail_view
                .borrow_mut()
                .get_or_insert_with(|| Rc::new(self.present_detail())),
        )
    }

    fn present_detail(&self) -> CommitDetailViewModel {
        let Some(details) = &self.details else {
            return CommitDetailViewModel::default();
        };
        let mut view = present_change_details(
            details,
            self.selected_file,
            &self.diff,
            &self.description_links,
        );
        if let Some((path, rules)) = &self.diff_rules
            && *path == view.diff_path
        {
            apply_editor_rules(&mut view, &self.diff, rules);
        }
        if self.diff_view.layout == DiffLayout::SideBySide {
            view.split_diff = side_by_side(&view.diff);
        }
        view
    }

    /// View models for everything the state affects, at time `now`.
    pub fn views(&self, now: SystemTime) -> RepositoryViews {
        let snapshot = self.snapshot.as_ref();
        let mut sidebar = present_sidebar(&SidebarInput {
            snapshot,
            recent: &self.recent,
            recent_branches: &self.recent_branches,
            opening: self.opening.as_deref(),
            error: self.error.as_ref(),
            now,
            expanded: &self.expanded_sections,
            picked: self.picked.as_ref(),
            tag_folders: &self.tag_folders,
            expanded_folders: &self.expanded_folders,
            active_view: self.active_view,
            readme: self.readme,
            dashboard: !self.dashboard_hidden,
            files: !self.files_hidden,
            branch_layout: self.branch_layout,
            expanded_branch_folders: &self.expanded_branch_folders,
            expanded_remote_folders: &self.expanded_remote_folders,
            bookmarks: &self.bookmarks,
        });
        for (item, path) in sidebar.recent.iter_mut().zip(self.recent.iter()) {
            if let Some((_, badge)) = self.agent_badges.iter().find(|(root, _)| root == path) {
                item.agent = *badge;
            }
        }
        RepositoryViews {
            sidebar,
            history: Rc::clone(&self.history),
            commit_detail: self.detail_view(),
            details_open: self.details_open,
            status_bar: present_status_bar(snapshot),
            title: snapshot
                .map(|snapshot| cherry_git_domain::repository_display_name(&snapshot.root))
                .unwrap_or_default(),
        }
    }
}

/// The error note for failing to open `path` with `error`.
fn repository_error(path: &Path, error: &ApplicationError) -> RepositoryErrorView {
    let kind = match error.git_error() {
        Some(GitError::GitNotFound) => RepositoryErrorKind::GitNotFound,
        Some(GitError::MissingDirectory(_)) => RepositoryErrorKind::MissingDirectory,
        Some(GitError::NotARepository(_)) => RepositoryErrorKind::NotARepository,
        _ => RepositoryErrorKind::Failed,
    };
    RepositoryErrorView {
        kind,
        path: path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presenters::fixtures::{
        FIXTURE_BRANCH, fixture_details, fixture_diff, fixture_snapshot,
    };

    fn opened() -> OpenedRepository {
        let snapshot = fixture_snapshot();
        OpenedRepository {
            recent: RecentRepositories::from_paths([snapshot.root.clone()]),
            snapshot,
        }
    }

    fn git_failure(error: GitError) -> ApplicationError {
        ApplicationError::Repository(error)
    }

    fn open_fixture(state: &mut RepositoryState) -> DetailsRequest {
        let generation = state.begin_open(fixture_snapshot().root);
        state
            .finish_open(generation, Ok(opened()))
            .expect("details requested")
    }

    #[test]
    fn tag_folders_shape_the_tags_section_and_survive_reloads() {
        let mut state = RepositoryState::default();
        assert_eq!(state.tag_row(0), None, "no repository");
        open_fixture(&mut state);
        let mut folders = TagFolderTree::default();
        let a = folders.create(None, "A").unwrap();
        let b = folders.create(Some(&a), "B").unwrap();
        folders.file_tag("v2.4.0", Some(&b)).unwrap();
        state.set_tag_folders(folders);
        assert_eq!(state.tag_row(0), Some(TagRow::Folder(a.clone())));
        assert_eq!(state.tag_row(1), Some(TagRow::Folder(b.clone())));
        assert_eq!(state.tag_names(), ["v2.4.0", "v2.3.1"]);
        state.expand_folder(&b);
        let tags = |state: &RepositoryState| {
            state
                .views(SystemTime::UNIX_EPOCH)
                .sidebar
                .sections
                .into_iter()
                .find(|section| section.kind == SidebarSectionKind::Tags)
                .unwrap()
                .items
        };
        assert!(
            tags(&state).iter().all(|item| !item.hidden),
            "parents open too"
        );
        state.toggle_folder(&a);
        assert!(tags(&state)[1].hidden);
        // Reopening the same repository keeps the folders; deleted folders
        // are forgotten as expanded.
        open_fixture(&mut state);
        assert_eq!(state.tag_folders().folders().len(), 2);
        state.set_tag_folders(TagFolderTree::default());
        assert!(state.expanded_folders.is_empty());
        // Another repository starts without folders.
        let mut folders = TagFolderTree::default();
        folders.create(None, "A").unwrap();
        state.set_tag_folders(folders);
        let mut other = opened();
        other.snapshot.root = PathBuf::from("/elsewhere");
        let generation = state.begin_open(PathBuf::from("/elsewhere"));
        state.finish_open(generation, Ok(other));
        assert!(state.tag_folders().is_empty());
    }

    #[test]
    fn bookmarks_are_listed_and_forgotten_for_another_repository() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        let bookmarks = Bookmarks::from_entries([Bookmark {
            name: "Good".into(),
            commit_id: "abc".into(),
        }]);
        state.set_bookmarks(bookmarks.clone());
        assert_eq!(state.bookmarks(), &bookmarks);
        assert_eq!(state.bookmark_row(0).map(|b| b.name.as_str()), Some("Good"));
        assert_eq!(state.bookmark_row(1), None);
        assert!(
            state
                .views(SystemTime::UNIX_EPOCH)
                .sidebar
                .sections
                .iter()
                .any(|section| section.kind == SidebarSectionKind::Bookmarks)
        );
        // Reopening the same repository keeps them; another starts without.
        open_fixture(&mut state);
        assert_eq!(state.bookmarks(), &bookmarks);
        let mut other = opened();
        other.snapshot.root = PathBuf::from("/elsewhere");
        let generation = state.begin_open(PathBuf::from("/elsewhere"));
        state.finish_open(generation, Ok(other));
        assert!(state.bookmarks().is_empty());
    }

    #[test]
    fn branch_folders_shape_the_branches_section() {
        let mut state = RepositoryState::default();
        assert_eq!(state.branch_row(0), None, "no repository");
        open_fixture(&mut state);
        assert_eq!(state.branch_row(0), Some(BranchRow::Branch(0)), "flat");
        assert_eq!(state.branch_at_row(2), Some(2));
        state.set_branch_layout(BranchLayout::Folders);
        assert_eq!(
            state.branch_row(0),
            Some(BranchRow::Folder("feature".to_owned()))
        );
        assert_eq!(state.branch_at_row(0), None);
        assert_eq!(state.branch_at_row(1), Some(0));
        assert_eq!(state.branch_at_row(6), Some(2), "main at the top level");
        assert_eq!(state.branch_at_row(7), None);
        let branches = |state: &RepositoryState| {
            state
                .views(SystemTime::UNIX_EPOCH)
                .sidebar
                .sections
                .into_iter()
                .find(|section| section.kind == SidebarSectionKind::Branches)
                .unwrap()
        };
        let section = branches(&state);
        assert_eq!(section.object_count(), 4);
        assert!(section.items[1].hidden, "folders start collapsed");
        state.toggle_branch_folder("feature");
        assert!(!branches(&state).items[1].hidden);
        state.toggle_branch_folder("feature");
        assert!(branches(&state).items[1].hidden);
    }

    #[test]
    fn remote_folders_shape_the_remotes_section() {
        let mut state = RepositoryState::default();
        assert_eq!(state.remote_row(0), None, "no repository");
        open_fixture(&mut state);
        assert_eq!(state.remote_row(1), Some(BranchRow::Branch(1)), "flat");
        state.set_branch_layout(BranchLayout::Folders);
        assert_eq!(
            state.remote_row(0),
            Some(BranchRow::Folder("origin".to_owned()))
        );
        assert_eq!(
            state.remote_row(1),
            Some(BranchRow::Folder("origin/feature".to_owned()))
        );
        assert_eq!(state.remote_row(2), Some(BranchRow::Branch(1)));
        assert_eq!(state.remote_row(3), Some(BranchRow::Branch(0)));
        assert_eq!(state.remote_row(5), None);
        let remotes = |state: &RepositoryState| {
            state
                .views(SystemTime::UNIX_EPOCH)
                .sidebar
                .sections
                .into_iter()
                .find(|section| section.kind == SidebarSectionKind::Remotes)
                .unwrap()
        };
        let section = remotes(&state);
        assert_eq!(section.object_count(), 3);
        assert!(section.items[1].hidden, "remote folders start collapsed");
        state.toggle_remote_folder("origin");
        let section = remotes(&state);
        assert!(!section.items[1].hidden);
        assert!(section.items[2].hidden, "origin/feature still collapsed");
        // Picking a remote branch by its index highlights its row.
        state.select_remote(1);
        assert!(remotes(&state).items[2].selected);
        // Another repository starts with its remote folders collapsed.
        let mut other = opened();
        other.snapshot.root = PathBuf::from("/elsewhere");
        let generation = state.begin_open(PathBuf::from("/elsewhere"));
        state.finish_open(generation, Ok(other));
        assert!(state.expanded_remote_folders.is_empty());
        state.toggle_remote_folder("origin");
        state.toggle_remote_folder("origin");
        assert!(state.expanded_remote_folders.is_empty());
    }

    #[test]
    fn opening_another_repository_opens_the_folders_of_its_checked_out_branch() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        state.toggle_branch_folder("fix");
        let mut other = opened();
        other.snapshot.root = PathBuf::from("/elsewhere");
        other.snapshot.head = cherry_git_domain::Head::Branch("feature/agent-panel".to_owned());
        let generation = state.begin_open(PathBuf::from("/elsewhere"));
        state.finish_open(generation, Ok(other));
        assert_eq!(
            state.expanded_branch_folders.iter().collect::<Vec<_>>(),
            ["feature"]
        );
        // Reopening the same repository keeps what the user opened.
        state.toggle_branch_folder("fix");
        let mut same = opened();
        same.snapshot.root = PathBuf::from("/elsewhere");
        let generation = state.begin_open(PathBuf::from("/elsewhere"));
        state.finish_open(generation, Ok(same));
        assert!(state.expanded_branch_folders.contains("fix"));
    }

    #[test]
    fn shown_file_prefers_the_listed_file_then_the_first() {
        let paths = ["a.rs", "b.rs"];
        assert_eq!(shown_file(paths.into_iter(), Some("b.rs")), Some(1));
        assert_eq!(shown_file(paths.into_iter(), Some("gone.rs")), Some(0));
        assert_eq!(shown_file(paths.into_iter(), None), Some(0));
        assert_eq!(shown_file([].into_iter(), Some("a.rs")), None);
    }

    #[test]
    fn reading_the_repository_again_keeps_the_shown_details_and_file() {
        let mut state = RepositoryState::default();
        let request = open_fixture(&mut state);
        assert_eq!(request.file, None);
        let mut details = crate::presenters::fixtures::fixture_details();
        details.target = request.target.clone();
        let line = DiffLine::new(cherry_git_domain::DiffLineKind::Added, None, Some(1), "x");
        state.finish_details(
            request.generation,
            Ok((details.clone(), vec![line.clone()])),
        );
        let second = details.files[1].path.clone();
        let diff_request = state.select_file(1).expect("diff requested");
        state.finish_diff(diff_request.generation, Ok(vec![line.clone()]));
        let shown = state.views(SystemTime::UNIX_EPOCH).commit_detail;

        // A fetch reads the repository again: the inspector must not blank
        // (it flickered) while the same details are read again.
        let reread = open_fixture(&mut state);
        assert_eq!(reread.target, request.target);
        assert_eq!(reread.file.as_deref(), Some(second.as_str()));
        assert_eq!(state.views(SystemTime::UNIX_EPOCH).commit_detail, shown);

        // The new details keep the shown file selected.
        state.finish_details(reread.generation, Ok((details, vec![line])));
        assert_eq!(state.diff_path().as_deref(), Some(second.as_str()));
    }

    #[test]
    fn selecting_other_details_clears_the_shown_ones() {
        let mut state = RepositoryState::default();
        let request = open_fixture(&mut state);
        let mut details = crate::presenters::fixtures::fixture_details();
        details.target = request.target.clone();
        state.finish_details(request.generation, Ok((details, Vec::new())));
        let other = (0..state.targets.len())
            .find(|&row| state.targets[row] != request.target)
            .expect("another row");
        let next = state.select_row(other).expect("details requested");
        assert_eq!(next.file, None);
        assert!(state.details.is_none());
        assert_eq!(state.diff_path(), None);
    }

    #[test]
    fn diff_rules_apply_to_their_file_only() {
        let mut state = RepositoryState::default();
        let request = open_fixture(&mut state);
        let mut details = crate::presenters::fixtures::fixture_details();
        details.target = request.target.clone();
        let tab = DiffLine::new(cherry_git_domain::DiffLineKind::Added, None, Some(1), "\tx");
        state.finish_details(request.generation, Ok((details, vec![tab])));
        let path = state.diff_path().expect("a file is shown");
        let rules = EditorRules {
            tab_width: Some(2),
            ..EditorRules::default()
        };
        state.set_diff_rules("other.rs".to_owned(), rules);
        assert_eq!(
            state.views(SystemTime::UNIX_EPOCH).commit_detail.diff[0].text,
            "\tx"
        );
        state.set_diff_rules(path, rules);
        assert_eq!(
            state.views(SystemTime::UNIX_EPOCH).commit_detail.diff[0].text,
            "  x"
        );
    }

    #[test]
    fn row_context_is_the_row_alone_even_when_marked() {
        let mut state = RepositoryState::default();
        assert_eq!(state.row_context(0), None, "no repository");
        let mut opened = opened();
        let commit = &mut opened.snapshot.commits[1];
        commit.id = "5d02e7a0000000000000000000000000000000ab".to_owned();
        commit.short_id = "5d02e7a".to_owned();
        let generation = state.begin_open(fixture_snapshot().root);
        state.finish_open(generation, Ok(opened));
        state.mark_row(1, false);
        state.mark_row(2, false);
        assert_eq!(state.row_context(0), Some(ContextItem::WorkingTree));
        let Some(ContextItem::Commit { id, short_id, .. }) = state.row_context(2) else {
            panic!("row 2 is a commit");
        };
        assert_eq!(id, "5d02e7a0000000000000000000000000000000ab");
        assert_eq!(short_id, "5d02e7a");
        assert_eq!(state.context_items(Some(2)).len(), 2, "marks still apply");
        assert_eq!(state.row_context(500), None);
    }

    #[test]
    fn short_commit_id_is_the_displayed_id_of_commit_rows_only() {
        let mut state = RepositoryState::default();
        assert_eq!(state.short_commit_id(0), None);
        let mut opened = opened();
        // Row 2 of the history (row 0 is the working tree).
        let commit = &mut opened.snapshot.commits[1];
        commit.id = "5d02e7a0000000000000000000000000000000ab".to_owned();
        commit.short_id = "5d02e7a".to_owned();
        let generation = state.begin_open(fixture_snapshot().root);
        state.finish_open(generation, Ok(opened));
        assert_eq!(state.short_commit_id(0), None, "working-tree row");
        assert_eq!(state.short_commit_id(2), Some("5d02e7a"));
        assert_eq!(state.short_commit_id(500), None);
        assert_eq!(state.commit_ids(0), None, "working-tree row");
        assert_eq!(
            state.commit_ids(2),
            Some(("5d02e7a0000000000000000000000000000000ab", "5d02e7a"))
        );
        assert_eq!(state.commit_ids(500), None);
    }

    #[test]
    fn working_tree_counts_update_without_reading_the_history() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        let before = state.snapshot().expect("open").working_tree;
        assert!(!before.is_clean(), "the fixture has changes");
        let status = WorkingTreeStatus {
            changed: before.changed + 4,
            ..before
        };
        let request = state.update_working_tree(status).expect("applied");
        assert_eq!(state.snapshot().expect("open").working_tree, status);
        let views = state.views(SystemTime::UNIX_EPOCH);
        let row = views
            .history
            .rows
            .iter()
            .find(|row| matches!(row.kind, CommitRowKind::WorkingTree { .. }))
            .expect("working tree row");
        assert_eq!(
            row.kind,
            CommitRowKind::WorkingTree {
                changed_files: before.changed + 4
            }
        );
        // The uncommitted changes are selected on opening: read again.
        assert_eq!(
            request.expect("details request").target,
            ChangeTarget::WorkingTree
        );
        assert!(
            state
                .update_working_tree(WorkingTreeStatus::default())
                .is_none(),
            "the row goes away: read everything again"
        );
        assert!(
            RepositoryState::default()
                .update_working_tree(status)
                .is_none()
        );
    }

    #[test]
    fn comparing_a_commit_shows_it_against_the_working_tree() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        state.select_row(2);
        assert_eq!(state.select_comparison(0), None, "working-tree row");
        assert_eq!(state.select_comparison(500), None);
        let (id, _) = state.commit_ids(2).expect("commit row");
        let id = id.to_owned();
        let request = state.select_comparison(2).expect("details request");
        assert_eq!(request.target, ChangeTarget::Comparison(id.clone()));
        assert_eq!(state.selected_row(), None, "not a history row");
        let mut details = fixture_details();
        details.target = request.target.clone();
        state.finish_details(request.generation, Ok((details, vec![])));
        let views = state.views(SystemTime::UNIX_EPOCH);
        assert!(views.details_open);
        assert!(views.commit_detail.comparison && !views.commit_detail.stash);
        // Files changing on disk read the comparison again.
        let status = state.snapshot().expect("open").working_tree;
        let refreshed = state
            .update_working_tree(status)
            .expect("applied")
            .expect("details request");
        assert_eq!(refreshed.target, ChangeTarget::Comparison(id));
    }

    #[test]
    fn commit_links_use_the_main_remote() {
        let mut state = RepositoryState::default();
        assert_eq!(state.commit_link(2), None, "nothing open");
        open_fixture(&mut state);
        let (id, _) = state.commit_ids(2).expect("commit row");
        let expected = format!("https://github.com/orbit/orbit-api/commit/{id}");
        assert_eq!(state.commit_link(2), Some(expected));
        assert_eq!(state.commit_link(0), None, "working-tree row");
    }

    /// The fixture with commits 5d02e7a and 9f2b6d3 (rows 2 and 3 of the
    /// full history) to push.
    fn open_with_unpushed(state: &mut RepositoryState) {
        let mut opened = opened();
        opened.snapshot.unpushed_commit_ids = vec!["5d02e7a".to_owned(), "9f2b6d3".to_owned()];
        let generation = state.begin_open(opened.snapshot.root.clone());
        state.finish_open(generation, Ok(opened));
    }

    fn listed_shas(state: &RepositoryState) -> Vec<String> {
        state
            .history
            .rows
            .iter()
            .map(|row| row.sha.clone())
            .collect()
    }

    #[test]
    fn unpushed_filter_keeps_a_listed_selection_without_reloading() {
        let mut state = RepositoryState::default();
        open_with_unpushed(&mut state);
        state.select_row(3);
        let details_generation = state.details_generation;
        assert_eq!(state.set_history_filter(HistoryFilter::Unpushed), None);
        assert_eq!(state.history_filter(), HistoryFilter::Unpushed);
        assert_eq!(listed_shas(&state), ["5d02e7a", "9f2b6d3"]);
        assert_eq!(state.selected_row(), Some(1));
        assert_eq!(state.selected_commit(), Some("9f2b6d3"));
        assert!(state.history.rows[1].selected);
        assert_eq!(state.details_generation, details_generation);
        // Setting the same filter again changes nothing.
        assert_eq!(state.set_history_filter(HistoryFilter::Unpushed), None);

        // Back to every commit: the same commit stays selected.
        assert_eq!(state.set_history_filter(HistoryFilter::All), None);
        assert_eq!(state.selected_row(), Some(3));
        assert_eq!(
            state.views(SystemTime::UNIX_EPOCH).history.filter,
            HistoryFilter::All
        );
    }

    #[test]
    fn unpushed_filter_replaces_a_hidden_selection_with_the_first_row() {
        let mut state = RepositoryState::default();
        open_with_unpushed(&mut state);
        assert_eq!(state.selected_row(), Some(0), "the uncommitted changes");
        let request = state
            .set_history_filter(HistoryFilter::Unpushed)
            .expect("details of the newly selected row");
        assert_eq!(request.target, ChangeTarget::Commit("5d02e7a".to_owned()));
        assert_eq!(state.selected_row(), Some(0));
        assert_eq!(state.selected_commit(), Some("5d02e7a"));
    }

    #[test]
    fn unpushed_filter_keeps_listed_marks_only() {
        let mut state = RepositoryState::default();
        open_with_unpushed(&mut state);
        state.mark_row(1, false);
        state.mark_row(3, false);
        state.set_history_filter(HistoryFilter::Unpushed);
        assert_eq!(state.marked_count(), 1);
        assert!(state.history.rows[1].marked);
        assert!(!state.history.rows[0].marked);
        state.set_history_filter(HistoryFilter::All);
        assert_eq!(state.marked.iter().copied().collect::<Vec<_>>(), [3]);
    }

    #[test]
    fn unpushed_filter_leaves_a_shown_stash_alone() {
        let mut state = RepositoryState::default();
        open_with_unpushed(&mut state);
        state.select_stash(0).expect("fixture stash");
        assert_eq!(state.set_history_filter(HistoryFilter::Unpushed), None);
        assert_eq!(state.selected_row(), None);
        assert!(state.shown_stash().is_some());
    }

    #[test]
    fn current_branch_filter_replaces_the_unpushed_filter() {
        let mut state = RepositoryState::default();
        open_with_unpushed(&mut state);
        state.select_row(3);
        state.set_history_filter(HistoryFilter::Unpushed);
        assert_eq!(state.set_history_filter(HistoryFilter::CurrentBranch), None);
        assert_eq!(state.history_filter(), HistoryFilter::CurrentBranch);
        assert_eq!(state.selected_commit(), Some("9f2b6d3"));
        assert!(!listed_shas(&state).contains(&"a1f3c92".to_owned()));
        assert_eq!(state.targets[0], ChangeTarget::WorkingTree);
    }

    #[test]
    fn unpushed_filter_survives_refreshes_but_not_another_repository() {
        let mut state = RepositoryState::default();
        // Without a repository only the choice is kept.
        assert_eq!(state.set_history_filter(HistoryFilter::Unpushed), None);
        open_with_unpushed(&mut state);
        assert_eq!(
            state.history_filter(),
            HistoryFilter::All,
            "first repository"
        );
        state.set_history_filter(HistoryFilter::Unpushed);

        // Refreshing after a push: nothing left to list or select.
        let mut pushed = opened();
        pushed.snapshot.unpushed_commit_ids.clear();
        let generation = state.begin_open(fixture_snapshot().root);
        assert_eq!(state.finish_open(generation, Ok(pushed)), None);
        assert_eq!(state.history_filter(), HistoryFilter::Unpushed);
        assert!(listed_shas(&state).is_empty());
        assert_eq!(state.selected_row(), None);

        let mut other = opened();
        other.snapshot.root = PathBuf::from("/elsewhere");
        let generation = state.begin_open(PathBuf::from("/elsewhere"));
        state.finish_open(generation, Ok(other));
        assert_eq!(state.history_filter(), HistoryFilter::All);
        assert_eq!(state.history.rows.len(), 19);
    }

    #[test]
    fn new_state_shows_welcome() {
        let recent = RecentRepositories::from_paths(["/a".into()]);
        let state = RepositoryState::new(recent.clone());
        assert!(state.snapshot().is_none());
        assert_eq!(state.recent(), &recent);
        let views = state.views(SystemTime::UNIX_EPOCH);
        assert!(!views.sidebar.has_repository);
        assert!(views.history.rows.is_empty());
        assert_eq!(*views.commit_detail, CommitDetailViewModel::default());
        assert!(!views.status_bar.repository_open);
        assert_eq!(views.title, "");
    }

    fn selected_tags(state: &RepositoryState) -> Vec<String> {
        state
            .views(SystemTime::UNIX_EPOCH)
            .sidebar
            .sections
            .iter()
            .filter(|section| section.kind == SidebarSectionKind::Tags)
            .flat_map(|section| &section.items)
            .filter(|item| item.selected)
            .map(|item| item.label.clone())
            .collect()
    }

    fn selected_items(state: &RepositoryState) -> Vec<String> {
        state
            .views(SystemTime::UNIX_EPOCH)
            .sidebar
            .sections
            .iter()
            .flat_map(|section| &section.items)
            .filter(|item| item.selected)
            .map(|item| item.label.clone())
            .collect()
    }

    #[test]
    fn checked_out_branch_is_highlighted_when_a_repository_opens() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        assert_eq!(selected_items(&state), [FIXTURE_BRANCH]);
    }

    #[test]
    fn picking_a_branch_selects_its_tip_and_highlights_it() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        let expected = state.row_of_commit("9f2b6d3").expect("tip loaded");

        // `fix/rebase-conflict`, the second local branch.
        let selection = state.select_branch(1);
        assert_eq!(selection.row, Some(expected));
        assert!(selection.details.is_some());
        assert_eq!(state.selected_row(), Some(expected));
        assert_eq!(selected_items(&state), ["fix/rebase-conflict"]);

        // Selecting a history row returns the highlight to the checked-out
        // branch.
        state.select_row(0);
        assert_eq!(selected_items(&state), [FIXTURE_BRANCH]);
    }

    #[test]
    fn picking_a_remote_branch_selects_its_tip_and_highlights_it() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        let expected = state.row_of_commit("5d02e7a").expect("tip loaded");

        let selection = state.select_remote(2);
        assert_eq!(selection.row, Some(expected));
        assert_eq!(selected_items(&state), ["origin/main"]);
    }

    #[test]
    fn branch_outside_the_loaded_history_is_highlighted_without_moving_the_selection() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        state.select_row(2);
        // `origin/develop` points at a commit that is not loaded.
        assert_eq!(state.select_remote(0), RefSelection::default());
        assert_eq!(state.selected_row(), Some(2));
        assert_eq!(selected_items(&state), ["origin/develop"]);
    }

    #[test]
    fn picking_a_missing_branch_does_nothing() {
        let mut state = RepositoryState::default();
        assert_eq!(state.select_branch(0), RefSelection::default());
        assert_eq!(state.select_remote(0), RefSelection::default());
        open_fixture(&mut state);
        let before = state.selected_row();
        assert_eq!(state.select_branch(99), RefSelection::default());
        assert_eq!(state.select_remote(99), RefSelection::default());
        assert_eq!(state.selected_row(), before);
        assert_eq!(selected_items(&state), [FIXTURE_BRANCH]);
    }

    #[test]
    fn picking_a_stash_shows_it_and_clears_the_history_selection() {
        let mut state = RepositoryState::default();
        assert_eq!(state.select_stash(0), None);
        open_fixture(&mut state);
        state.close_details();
        let id = fixture_snapshot().stashes[1].id.clone();

        let request = state.select_stash(1).expect("details requested");
        assert_eq!(request.target, ChangeTarget::Stash(id.clone()));
        assert_eq!(state.selected_row(), None);
        assert_eq!(state.shown_stash(), Some((id.as_str(), 1)));
        assert_eq!(selected_items(&state), ["spike markdown"]);
        let views = state.views(SystemTime::UNIX_EPOCH);
        assert!(views.details_open);
        assert!(views.history.rows.iter().all(|row| !row.selected));

        // A missing stash changes nothing; a history row ends the pick.
        assert_eq!(state.select_stash(9), None);
        assert_eq!(state.shown_stash(), Some((id.as_str(), 1)));
        state.select_row(0);
        assert_eq!(state.shown_stash(), None);
        assert_eq!(selected_items(&state), [FIXTURE_BRANCH]);
    }

    #[test]
    fn dropped_stash_is_no_longer_shown() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        state.select_stash(0);
        open_fixture(&mut state);
        assert_eq!(state.shown_stash(), None);
    }

    #[test]
    fn picking_a_tag_selects_its_commit_and_highlights_it() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        let expected = state
            .row_of_commit("0c9e3d5")
            .expect("tagged commit loaded");

        let selection = state.select_tag(1);
        assert_eq!(selection.row, Some(expected));
        let details = selection.details.expect("details requested");
        assert_eq!(
            details.target,
            ChangeTarget::Commit(state.selected_commit().expect("commit").to_owned())
        );
        assert_eq!(state.selected_row(), Some(expected));
        assert!(
            state
                .selected_commit()
                .expect("commit")
                .starts_with("0c9e3d5")
        );
        assert_eq!(selected_tags(&state), ["v2.3.1"]);
    }

    #[test]
    fn selecting_another_row_or_reopening_clears_the_picked_tag() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        state.select_tag(0);
        assert_eq!(selected_tags(&state), ["v2.4.0"]);
        state.select_row(0);
        assert!(selected_tags(&state).is_empty());

        state.select_tag(0);
        open_fixture(&mut state);
        assert!(selected_tags(&state).is_empty());
    }

    #[test]
    fn tag_outside_the_loaded_history_is_highlighted_without_moving_the_selection() {
        let mut snapshot = fixture_snapshot();
        snapshot.tags[0].target = "fffffff".into();
        let mut state = RepositoryState::default();
        let generation = state.begin_open(snapshot.root.clone());
        state.finish_open(
            generation,
            Ok(OpenedRepository {
                recent: RecentRepositories::from_paths([snapshot.root.clone()]),
                snapshot,
            }),
        );
        state.select_row(2);

        assert_eq!(state.select_tag(0), RefSelection::default());
        assert_eq!(state.selected_row(), Some(2));
        assert_eq!(selected_tags(&state), ["v2.4.0"]);
    }

    #[test]
    fn picking_a_missing_tag_does_nothing() {
        let mut state = RepositoryState::default();
        assert_eq!(state.select_tag(0), RefSelection::default());
        open_fixture(&mut state);
        let before = state.selected_row();
        assert_eq!(state.select_tag(99), RefSelection::default());
        assert_eq!(state.selected_row(), before);
        assert!(selected_tags(&state).is_empty());
    }

    #[test]
    fn toggled_sections_stay_toggled_across_renders_and_reopens() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        let expanded = |state: &RepositoryState| -> Vec<SidebarSectionKind> {
            state
                .views(SystemTime::UNIX_EPOCH)
                .sidebar
                .sections
                .iter()
                .filter(|section| section.expanded)
                .map(|section| section.kind)
                .collect()
        };
        assert_eq!(expanded(&state), [SidebarSectionKind::Branches]);

        state.toggle_section(SidebarSectionKind::Tags);
        state.toggle_section(SidebarSectionKind::Branches);
        assert_eq!(expanded(&state), [SidebarSectionKind::Tags]);

        state.select_row(1);
        open_fixture(&mut state);
        assert_eq!(expanded(&state), [SidebarSectionKind::Tags]);
    }

    #[test]
    fn opening_shows_loading_until_the_result_arrives() {
        let mut state = RepositoryState::default();
        let target = fixture_snapshot().root;
        let generation = state.begin_open(target.clone());
        assert_eq!(state.opening(), Some(target.as_path()));
        assert!(state.views(SystemTime::UNIX_EPOCH).sidebar.loading);
        state.finish_open(generation, Ok(opened()));
        assert_eq!(state.opening(), None);
        assert!(!state.views(SystemTime::UNIX_EPOCH).sidebar.loading);
    }

    #[test]
    fn successful_open_shows_repository_and_requests_default_row() {
        let mut state = RepositoryState::default();
        let request = open_fixture(&mut state);
        assert_eq!(request.target, ChangeTarget::WorkingTree);
        assert_eq!(request.root, fixture_snapshot().root);
        let views = state.views(SystemTime::UNIX_EPOCH);
        assert!(views.sidebar.has_repository);
        assert_eq!(views.title, "orbit-api");
        assert_eq!(views.history.rows.len(), 19);
        assert!(views.history.rows[0].selected);
        assert!(views.status_bar.repository_open);
        assert_eq!(state.recent().len(), 1);
    }

    #[test]
    fn failed_open_keeps_current_repository_and_shows_error() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        let generation = state.begin_open("/nowhere".into());
        let request = state.finish_open(
            generation,
            Err(git_failure(GitError::NotARepository("/nowhere".into()))),
        );
        assert!(request.is_none());
        let views = state.views(SystemTime::UNIX_EPOCH);
        assert!(views.sidebar.has_repository, "previous repository stays");
        assert_eq!(
            views.sidebar.error,
            Some(RepositoryErrorView {
                kind: RepositoryErrorKind::NotARepository,
                path: "/nowhere".into()
            })
        );
        // A later success clears the error.
        open_fixture(&mut state);
        assert_eq!(state.views(SystemTime::UNIX_EPOCH).sidebar.error, None);
    }

    #[test]
    fn errors_map_to_their_kinds() {
        let path = Path::new("/p");
        let kind = |error| repository_error(path, &error).kind;
        assert_eq!(
            kind(git_failure(GitError::GitNotFound)),
            RepositoryErrorKind::GitNotFound
        );
        assert_eq!(
            kind(git_failure(GitError::MissingDirectory(path.into()))),
            RepositoryErrorKind::MissingDirectory
        );
        assert_eq!(
            kind(git_failure(GitError::Io(std::io::Error::other("x")))),
            RepositoryErrorKind::Failed
        );
        assert_eq!(
            kind(ApplicationError::SettingsNotSaved("x".into())),
            RepositoryErrorKind::Failed
        );
    }

    #[test]
    fn stale_open_results_are_ignored() {
        let mut state = RepositoryState::default();
        let first = state.begin_open("/first".into());
        let second = state.begin_open(fixture_snapshot().root);
        assert!(
            state
                .finish_open(first, Err(git_failure(GitError::GitNotFound)))
                .is_none()
        );
        assert!(state.opening().is_some(), "still opening the second");
        assert!(state.finish_open(second, Ok(opened())).is_some());
        assert_eq!(state.views(SystemTime::UNIX_EPOCH).sidebar.error, None);
    }

    #[test]
    fn details_stay_closed_until_the_user_selects_a_row() {
        let mut state = RepositoryState::default();
        assert!(!state.views(SystemTime::UNIX_EPOCH).details_open);
        open_fixture(&mut state);
        assert!(
            !state.views(SystemTime::UNIX_EPOCH).details_open,
            "the default selection does not open the inspector"
        );
        assert!(state.select_row(500).is_none());
        assert!(!state.views(SystemTime::UNIX_EPOCH).details_open);
        state.select_row(2);
        assert!(state.views(SystemTime::UNIX_EPOCH).details_open);
        open_fixture(&mut state);
        assert!(
            state.views(SystemTime::UNIX_EPOCH).details_open,
            "reopening keeps the inspector the user opened"
        );
    }

    #[test]
    fn stepping_moves_the_selection_within_the_listed_rows() {
        let mut state = RepositoryState::default();
        assert_eq!(state.row_after_step(1), None, "no repository, no rows");
        open_fixture(&mut state);
        let last = state.targets.len() - 1;
        state.selected_row = None;
        assert_eq!(state.row_after_step(1), Some(0), "nothing selected");
        assert_eq!(state.row_after_step(-1), Some(0), "nothing selected");
        state.select_row(1);
        assert_eq!(state.row_after_step(1), Some(2));
        assert_eq!(state.row_after_step(-1), Some(0));
        state.select_row(0);
        assert_eq!(state.row_after_step(-1), None, "already at the top");
        state.select_row(last);
        assert_eq!(state.row_after_step(1), None, "already at the bottom");
        assert_eq!(state.row_after_step(isize::MAX), None);
    }

    #[test]
    fn closing_details_keeps_the_selection_until_a_row_is_selected_again() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        state.select_row(2);
        state.close_details();
        assert!(!state.views(SystemTime::UNIX_EPOCH).details_open);
        assert_eq!(state.selected_row(), Some(2), "selection stays");
        state.select_row(2);
        assert!(
            state.views(SystemTime::UNIX_EPOCH).details_open,
            "selecting again reopens"
        );
        state.close_details();
        assert!(state.select_branch(0).row.is_some());
        assert!(state.views(SystemTime::UNIX_EPOCH).details_open);
    }

    #[test]
    fn picking_a_loaded_ref_opens_the_details() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        assert!(state.select_branch(usize::MAX).row.is_none());
        assert!(!state.views(SystemTime::UNIX_EPOCH).details_open);
        assert!(state.select_branch(0).row.is_some());
        assert!(state.views(SystemTime::UNIX_EPOCH).details_open);
    }

    #[test]
    fn details_fill_the_inspector_and_select_the_first_file() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        let request = state.select_row(2).expect("commit row");
        assert_eq!(request.target, ChangeTarget::Commit("5d02e7a".into()));
        state.finish_details(request.generation, Ok((fixture_details(), fixture_diff())));
        let views = state.views(SystemTime::UNIX_EPOCH);
        assert!(views.history.rows[2].selected);
        assert!(!views.history.rows[0].selected);
        assert_eq!(views.commit_detail.sha, "5d02e7a");
        assert!(views.commit_detail.files[0].selected);
        assert_eq!(views.commit_detail.diff.len(), fixture_diff().len());
    }

    #[test]
    fn views_share_the_history_and_details_until_they_change() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        let request = state.select_row(2).unwrap();
        state.finish_details(request.generation, Ok((fixture_details(), fixture_diff())));
        let views = |state: &RepositoryState| {
            let views = state.views(SystemTime::UNIX_EPOCH);
            (views.history, views.commit_detail)
        };
        let mut before = views(&state);
        state.toggle_section(SidebarSectionKind::Tags);
        let after = views(&state);
        assert!(Rc::ptr_eq(&before.0, &after.0), "only the sidebar changed");
        assert!(Rc::ptr_eq(&before.1, &after.1));

        // Everything the details are made from presents them again.
        type Change = fn(&mut RepositoryState);
        let changes: [(&str, Change); 5] = [
            ("layout", |state| {
                state.set_diff_view(DiffViewPreference {
                    layout: DiffLayout::SideBySide,
                    ..DiffViewPreference::default()
                });
            }),
            ("rules", |state| {
                let path = state.diff_path().unwrap();
                state.set_diff_rules(path, EditorRules::default());
            }),
            ("links", |state| {
                state.set_description_links(DescriptionLinks::default());
            }),
            ("file", |state| {
                let request = state.select_file(1).unwrap();
                state.finish_diff(request.generation, Ok(Vec::new()));
            }),
            ("row", |state| {
                state.select_row(3);
            }),
        ];
        for (name, change) in changes {
            change(&mut state);
            let after = views(&state);
            assert!(!Rc::ptr_eq(&before.1, &after.1), "{name}");
            before = after;
        }
        assert!(before.0.rows[3].selected);
        state.mark_row(4, false);
        let after = views(&state);
        assert!(!Rc::ptr_eq(&before.0, &after.0), "a row was marked");
        assert!(!before.0.rows[4].marked, "views handed out keep theirs");
        assert!(after.0.rows[4].marked);
    }

    #[test]
    fn stale_or_failed_details_leave_the_inspector_empty() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        let old = state.select_row(2).unwrap();
        let new = state.select_row(3).unwrap();
        state.finish_details(old.generation, Ok((fixture_details(), vec![])));
        assert_eq!(
            *state.views(SystemTime::UNIX_EPOCH).commit_detail,
            CommitDetailViewModel::default()
        );
        state.finish_details(new.generation, Err(git_failure(GitError::GitNotFound)));
        assert_eq!(
            *state.views(SystemTime::UNIX_EPOCH).commit_detail,
            CommitDetailViewModel::default()
        );
    }

    #[test]
    fn rows_beyond_the_history_are_ignored() {
        let mut state = RepositoryState::default();
        assert!(state.select_row(0).is_none());
        open_fixture(&mut state);
        assert!(state.select_row(99).is_none());
    }

    #[test]
    fn selecting_a_file_requests_its_diff() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        let details = state.select_row(2).unwrap();
        assert!(state.select_file(0).is_none(), "details not loaded yet");
        state.finish_details(details.generation, Ok((fixture_details(), fixture_diff())));
        let request = state.select_file(3).expect("file exists");
        assert_eq!(request.path, "src/ui/Diff.tsx");
        assert!(
            state
                .views(SystemTime::UNIX_EPOCH)
                .commit_detail
                .diff
                .is_empty()
        );
        state.finish_diff(request.generation, Ok(fixture_diff()[..2].to_vec()));
        let views = state.views(SystemTime::UNIX_EPOCH);
        assert!(views.commit_detail.files[3].selected);
        assert_eq!(views.commit_detail.diff_path, "src/ui/Diff.tsx");
        assert_eq!(views.commit_detail.diff.len(), 2);
        assert!(state.select_file(42).is_none());
    }

    #[test]
    fn stale_or_failed_diffs_are_ignored() {
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        let details = state.select_row(2).unwrap();
        state.finish_details(details.generation, Ok((fixture_details(), vec![])));
        let first = state.select_file(1).unwrap();
        let second = state.select_file(2).unwrap();
        state.finish_diff(first.generation, Ok(fixture_diff()));
        assert!(
            state
                .views(SystemTime::UNIX_EPOCH)
                .commit_detail
                .diff
                .is_empty()
        );
        state.finish_diff(second.generation, Err(git_failure(GitError::GitNotFound)));
        assert!(
            state
                .views(SystemTime::UNIX_EPOCH)
                .commit_detail
                .diff
                .is_empty()
        );
    }

    #[test]
    fn no_file_can_be_selected_without_details() {
        let mut state = RepositoryState::default();
        assert!(state.select_file(0).is_none());
    }

    #[test]
    fn setting_another_recent_list_keeps_the_branches_of_listed_repositories() {
        let recent = RecentRepositories::from_paths(["/a".into(), "/b".into()]);
        let mut state = RepositoryState::new(recent.clone());
        state.set_recent_branches(&recent, vec![Some("x".into()), Some("y".into())]);
        state.set_recent(recent.clone());
        assert_eq!(
            state.views(SystemTime::UNIX_EPOCH).sidebar.recent[0].branch,
            "x"
        );
        let mut pinned = recent;
        pinned.pin(Path::new("/b")).unwrap();
        state.set_recent(pinned.clone());
        assert_eq!(state.recent(), &pinned);
        let sidebar = state.views(SystemTime::UNIX_EPOCH).sidebar;
        assert_eq!(sidebar.recent[0].path, "/b");
        assert_eq!(sidebar.recent[0].branch, "y");
        assert_eq!(sidebar.recent[1].branch, "x");
        state.set_recent(RecentRepositories::from_paths(["/c".into(), "/a".into()]));
        let sidebar = state.views(SystemTime::UNIX_EPOCH).sidebar;
        assert_eq!(
            sidebar.recent[0].branch, "",
            "a new repository has no branch yet"
        );
        assert_eq!(sidebar.recent[1].branch, "x");
    }

    #[test]
    fn reopening_keeps_the_recent_branches_shown() {
        let root = fixture_snapshot().root;
        let other = PathBuf::from("/other");
        let mut state = RepositoryState::default();
        open_fixture(&mut state);
        let listed = RecentRepositories::from_paths([other.clone(), root.clone()]);
        state.set_recent(listed.clone());
        state.set_recent_branches(&listed, vec![Some("dev".into()), Some("old".into())]);

        // Reopening (e.g. after an operation) moves the repository first.
        let generation = state.begin_open(root.clone());
        let mut reopened = opened();
        reopened.recent = RecentRepositories::from_paths([root, other]);
        state.finish_open(generation, Ok(reopened));

        let sidebar = state.views(SystemTime::UNIX_EPOCH).sidebar;
        assert_eq!(
            sidebar.recent[0].branch, FIXTURE_BRANCH,
            "from the snapshot"
        );
        assert_eq!(sidebar.recent[1].branch, "dev", "kept until read again");
    }

    #[test]
    fn recent_branches_apply_only_to_the_same_list() {
        let recent = RecentRepositories::from_paths(["/a".into()]);
        let mut state = RepositoryState::new(recent.clone());
        state.set_recent_branches(
            &RecentRepositories::from_paths(["/b".into()]),
            vec![Some("x".into())],
        );
        assert_eq!(
            state.views(SystemTime::UNIX_EPOCH).sidebar.recent[0].branch,
            ""
        );
        state.set_recent_branches(&recent, vec![Some("dev".into())]);
        assert_eq!(
            state.views(SystemTime::UNIX_EPOCH).sidebar.recent[0].branch,
            "dev"
        );
    }
}
