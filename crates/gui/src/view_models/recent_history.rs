//! What the Settings dialog's History page shows.

use crate::view_models::ChatAge;

/// One repository on the History page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecentHistoryRow {
    /// Repository name (its folder name).
    pub name: String,
    /// Location, as shown to the user (and passed back to identify it).
    pub path: String,
    /// Initials shown when it has no icon.
    pub initials: String,
    /// Whether it is pinned to the top of the list.
    pub pinned: bool,
    /// Position among the pinned repositories (meaningless when unpinned).
    pub pinned_index: usize,
    /// Whether it is the open repository.
    pub current: bool,
    /// Whether it could be read; `None` while not checked yet.
    pub available: Option<bool>,
    /// How long ago its checked-out commit was made; `None` when unknown
    /// (not read yet, no commits, or unavailable).
    pub last_commit: Option<ChatAge>,
}

/// The History page.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecentHistoryView {
    /// Pinned repositories first, in the user's order, then the others,
    /// most recently used first.
    pub rows: Vec<RecentHistoryRow>,
    /// Number of pinned repositories (the first rows).
    pub pinned_count: usize,
    /// Whether the details (icons, commit dates) are being read.
    pub loading: bool,
    /// Whether a change is being saved.
    pub busy: bool,
}
