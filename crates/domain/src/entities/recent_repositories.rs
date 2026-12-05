//! The [`RecentRepositories`] entity.

use std::path::{Path, PathBuf};

use crate::errors::DomainError;

/// Maximum number of unpinned repositories remembered in the recent list.
/// Pinned repositories do not count toward it and are never dropped.
pub const MAX_RECENT_REPOSITORIES: usize = 10;

/// Repositories the user opened: the pinned ones first, in the order the
/// user chose, then the others, most recently used first. No path appears
/// twice, and at most [`MAX_RECENT_REPOSITORIES`] are unpinned.
///
/// Indices ([`Self::get`], [`Self::iter`]) count over that combined order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecentRepositories {
    pinned: Vec<PathBuf>,
    recent: Vec<PathBuf>,
    last_opened: Option<PathBuf>,
}

impl RecentRepositories {
    /// Builds an unpinned list from paths ordered most recently used first.
    /// Duplicates keep their first (most recent) position, and paths beyond
    /// [`MAX_RECENT_REPOSITORIES`] are dropped.
    #[must_use]
    pub fn from_paths(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        Self::from_entries(Vec::new(), paths, None)
    }

    /// Builds the list from the `pinned` repositories (in the user's order),
    /// the unpinned `recent` ones (most recently used first), and the one
    /// opened last. Duplicates keep their first position (a pinned path
    /// stays pinned), unpinned paths beyond [`MAX_RECENT_REPOSITORIES`] are
    /// dropped, and a `last_opened` path that is not listed is ignored.
    #[must_use]
    pub fn from_entries(
        pinned: impl IntoIterator<Item = PathBuf>,
        recent: impl IntoIterator<Item = PathBuf>,
        last_opened: Option<PathBuf>,
    ) -> Self {
        let mut list = Self::default();
        for path in pinned {
            if !list.contains(&path) {
                list.pinned.push(path);
            }
        }
        for path in recent {
            if list.recent.len() == MAX_RECENT_REPOSITORIES {
                break;
            }
            if !list.contains(&path) {
                list.recent.push(path);
            }
        }
        list.last_opened = last_opened.filter(|path| list.contains(path));
        list
    }

    /// Records that `path` was just opened. An unpinned path moves to the
    /// front of the unpinned repositories (the least recently used one is
    /// dropped when they are full); a pinned path keeps its place.
    pub fn record_opened(&mut self, path: PathBuf) {
        if !self.is_pinned(&path) {
            self.recent.retain(|existing| *existing != path);
            self.recent.insert(0, path.clone());
            self.recent.truncate(MAX_RECENT_REPOSITORIES);
        }
        self.last_opened = Some(path);
    }

    /// The repository opened last, if it is still listed; otherwise the
    /// first listed one, unpinned first.
    #[must_use]
    pub fn most_recent(&self) -> Option<&Path> {
        self.last_opened
            .as_deref()
            .or_else(|| self.recent.first().map(PathBuf::as_path))
            .or_else(|| self.pinned.first().map(PathBuf::as_path))
    }

    /// The repository opened last, as saved (it may be absent even when the
    /// list is not empty).
    #[must_use]
    pub fn last_opened(&self) -> Option<&Path> {
        self.last_opened.as_deref()
    }

    /// Whether `path` is in the list.
    #[must_use]
    pub fn contains(&self, path: &Path) -> bool {
        self.iter().any(|existing| existing == path)
    }

    /// Whether `path` is pinned.
    #[must_use]
    pub fn is_pinned(&self, path: &Path) -> bool {
        self.pinned.iter().any(|existing| existing == path)
    }

    /// The repositories: pinned first, then the others, most recently used
    /// first.
    pub fn iter(&self) -> impl Iterator<Item = &Path> {
        self.pinned
            .iter()
            .chain(self.recent.iter())
            .map(PathBuf::as_path)
    }

    /// The pinned repositories, in the user's order.
    pub fn pinned(&self) -> impl Iterator<Item = &Path> {
        self.pinned.iter().map(PathBuf::as_path)
    }

    /// The unpinned repositories, most recently used first.
    pub fn unpinned(&self) -> impl Iterator<Item = &Path> {
        self.recent.iter().map(PathBuf::as_path)
    }

    /// The repository at `index` in [`Self::iter`] order.
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&Path> {
        self.iter().nth(index)
    }

    /// Number of repositories in the list.
    #[must_use]
    pub fn len(&self) -> usize {
        self.pinned.len() + self.recent.len()
    }

    /// Number of pinned repositories.
    #[must_use]
    pub fn pinned_count(&self) -> usize {
        self.pinned.len()
    }

    /// Whether the list is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pinned.is_empty() && self.recent.is_empty()
    }

    /// Pins `path`: it moves to the end of the pinned repositories. Pinning
    /// a pinned path does nothing.
    ///
    /// # Errors
    ///
    /// [`DomainError::RecentRepositoryNotFound`] when `path` is not listed.
    pub fn pin(&mut self, path: &Path) -> Result<(), DomainError> {
        if self.is_pinned(path) {
            return Ok(());
        }
        let index = self
            .recent
            .iter()
            .position(|existing| existing == path)
            .ok_or(DomainError::RecentRepositoryNotFound)?;
        let path = self.recent.remove(index);
        self.pinned.push(path);
        Ok(())
    }

    /// Unpins `path`: it becomes the most recently used unpinned repository
    /// (the least recently used one is dropped when they are full).
    /// Unpinning an unpinned path does nothing.
    ///
    /// # Errors
    ///
    /// [`DomainError::RecentRepositoryNotFound`] when `path` is not listed.
    pub fn unpin(&mut self, path: &Path) -> Result<(), DomainError> {
        if !self.contains(path) {
            return Err(DomainError::RecentRepositoryNotFound);
        }
        if let Some(index) = self.pinned.iter().position(|existing| existing == path) {
            let path = self.pinned.remove(index);
            self.recent.insert(0, path);
            self.recent.truncate(MAX_RECENT_REPOSITORIES);
            self.forget_unlisted_last_opened();
        }
        Ok(())
    }

    /// Moves the pinned repository at `from` to position `to` among the
    /// pinned ones.
    ///
    /// # Errors
    ///
    /// [`DomainError::RecentRepositoryNotFound`] when there is no pinned
    /// repository at `from` or `to`.
    pub fn move_pinned(&mut self, from: usize, to: usize) -> Result<(), DomainError> {
        if from >= self.pinned.len() || to >= self.pinned.len() {
            return Err(DomainError::RecentRepositoryNotFound);
        }
        let path = self.pinned.remove(from);
        self.pinned.insert(to, path);
        Ok(())
    }

    /// Removes `path`, pinned or not.
    ///
    /// # Errors
    ///
    /// [`DomainError::RecentRepositoryNotFound`] when `path` is not listed.
    pub fn remove(&mut self, path: &Path) -> Result<(), DomainError> {
        if !self.contains(path) {
            return Err(DomainError::RecentRepositoryNotFound);
        }
        self.pinned.retain(|existing| existing != path);
        self.recent.retain(|existing| existing != path);
        self.forget_unlisted_last_opened();
        Ok(())
    }

    /// Removes every unpinned repository; the pinned ones stay.
    pub fn clear_unpinned(&mut self) {
        self.recent.clear();
        self.forget_unlisted_last_opened();
    }

    fn forget_unlisted_last_opened(&mut self) {
        if self
            .last_opened
            .as_deref()
            .is_some_and(|path| !self.contains(path))
        {
            self.last_opened = None;
        }
    }
}

/// Name to show for the repository at `path`: its last path component, or
/// the whole path when it has none (e.g. a filesystem root).
#[must_use]
pub fn repository_display_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(recent: &RecentRepositories) -> Vec<&Path> {
        recent.iter().collect()
    }

    #[test]
    fn empty_list_has_no_most_recent() {
        let recent = RecentRepositories::default();
        assert!(recent.is_empty());
        assert_eq!(recent.len(), 0);
        assert_eq!(recent.most_recent(), None);
        assert_eq!(recent.get(0), None);
    }

    #[test]
    fn opened_repository_moves_to_the_front() {
        let mut recent = RecentRepositories::default();
        recent.record_opened("a".into());
        recent.record_opened("b".into());
        recent.record_opened("a".into());
        assert_eq!(paths(&recent), [Path::new("a"), Path::new("b")]);
        assert_eq!(recent.most_recent(), Some(Path::new("a")));
        assert_eq!(recent.get(1), Some(Path::new("b")));
    }

    #[test]
    fn least_recent_entry_is_dropped_when_full() {
        let mut recent = RecentRepositories::default();
        for index in 0..=MAX_RECENT_REPOSITORIES {
            recent.record_opened(format!("repo{index}").into());
        }
        assert_eq!(recent.len(), MAX_RECENT_REPOSITORIES);
        assert!(!recent.contains(Path::new("repo0")));
        assert_eq!(
            recent.most_recent(),
            Some(Path::new(&format!("repo{MAX_RECENT_REPOSITORIES}")))
        );
    }

    #[test]
    fn from_paths_keeps_order_and_drops_duplicates_and_overflow() {
        let recent = RecentRepositories::from_paths(
            ["b", "a", "b"]
                .into_iter()
                .chain(std::iter::repeat_n("x", 3))
                .map(PathBuf::from)
                .chain((0..20).map(|index| PathBuf::from(format!("r{index}")))),
        );
        assert_eq!(recent.len(), MAX_RECENT_REPOSITORIES);
        assert_eq!(
            paths(&recent)[..3],
            [Path::new("b"), Path::new("a"), Path::new("x")]
        );
    }

    fn pinned_list() -> RecentRepositories {
        RecentRepositories::from_entries(
            ["p1".into(), "p2".into()],
            ["a".into(), "b".into()],
            Some("a".into()),
        )
    }

    #[test]
    fn pinned_repositories_come_first() {
        let recent = pinned_list();
        assert_eq!(
            paths(&recent),
            [
                Path::new("p1"),
                Path::new("p2"),
                Path::new("a"),
                Path::new("b")
            ]
        );
        assert_eq!(recent.get(2), Some(Path::new("a")));
        assert_eq!(recent.len(), 4);
        assert_eq!(recent.pinned_count(), 2);
        assert!(recent.is_pinned(Path::new("p2")));
        assert!(!recent.is_pinned(Path::new("a")));
        assert_eq!(
            recent.pinned().collect::<Vec<_>>(),
            [Path::new("p1"), Path::new("p2")]
        );
        assert_eq!(
            recent.unpinned().collect::<Vec<_>>(),
            [Path::new("a"), Path::new("b")]
        );
    }

    #[test]
    fn from_entries_keeps_a_path_pinned_and_ignores_an_unlisted_last_opened() {
        let recent = RecentRepositories::from_entries(
            ["a".into(), "a".into()],
            ["a".into()],
            Some("z".into()),
        );
        assert_eq!(paths(&recent), [Path::new("a")]);
        assert!(recent.is_pinned(Path::new("a")));
        assert_eq!(recent.last_opened(), None);
        assert_eq!(recent.most_recent(), Some(Path::new("a")));
    }

    #[test]
    fn opening_a_pinned_repository_keeps_its_place_but_is_most_recent() {
        let mut recent = pinned_list();
        recent.record_opened("p2".into());
        assert_eq!(paths(&recent)[..2], [Path::new("p1"), Path::new("p2")]);
        assert_eq!(recent.most_recent(), Some(Path::new("p2")));
        assert_eq!(recent.last_opened(), Some(Path::new("p2")));
    }

    #[test]
    fn opening_an_unpinned_repository_moves_it_after_the_pinned_ones() {
        let mut recent = pinned_list();
        recent.record_opened("b".into());
        assert_eq!(
            paths(&recent),
            [
                Path::new("p1"),
                Path::new("p2"),
                Path::new("b"),
                Path::new("a")
            ]
        );
    }

    #[test]
    fn pinned_repositories_do_not_count_toward_the_limit() {
        let mut recent = RecentRepositories::from_entries(["keep".into()], [], None);
        for index in 0..=MAX_RECENT_REPOSITORIES {
            recent.record_opened(format!("repo{index}").into());
        }
        assert_eq!(recent.len(), MAX_RECENT_REPOSITORIES + 1);
        assert!(recent.contains(Path::new("keep")));
        assert!(!recent.contains(Path::new("repo0")));
    }

    #[test]
    fn pinning_moves_to_the_end_of_the_pinned_repositories() {
        let mut recent = pinned_list();
        recent.pin(Path::new("b")).unwrap();
        assert_eq!(
            paths(&recent),
            [
                Path::new("p1"),
                Path::new("p2"),
                Path::new("b"),
                Path::new("a")
            ]
        );
        assert!(recent.is_pinned(Path::new("b")));
        recent.pin(Path::new("b")).unwrap();
        assert_eq!(recent.pinned_count(), 3);
        assert_eq!(
            recent.pin(Path::new("missing")),
            Err(DomainError::RecentRepositoryNotFound)
        );
    }

    #[test]
    fn unpinning_makes_it_the_most_recent_unpinned_one() {
        let mut recent = pinned_list();
        recent.unpin(Path::new("p1")).unwrap();
        assert_eq!(
            paths(&recent),
            [
                Path::new("p2"),
                Path::new("p1"),
                Path::new("a"),
                Path::new("b")
            ]
        );
        recent.unpin(Path::new("a")).unwrap();
        assert_eq!(recent.pinned_count(), 1);
        assert_eq!(
            recent.unpin(Path::new("missing")),
            Err(DomainError::RecentRepositoryNotFound)
        );
    }

    #[test]
    fn unpinning_into_a_full_list_drops_the_least_recent_one() {
        let mut recent = RecentRepositories::from_entries(
            ["pinned".into()],
            (0..MAX_RECENT_REPOSITORIES).map(|index| PathBuf::from(format!("r{index}"))),
            Some(PathBuf::from(format!("r{}", MAX_RECENT_REPOSITORIES - 1))),
        );
        recent.unpin(Path::new("pinned")).unwrap();
        assert_eq!(recent.len(), MAX_RECENT_REPOSITORIES);
        assert_eq!(recent.get(0), Some(Path::new("pinned")));
        assert_eq!(recent.last_opened(), None);
    }

    #[test]
    fn moving_reorders_the_pinned_repositories() {
        let mut recent = pinned_list();
        recent.move_pinned(0, 1).unwrap();
        assert_eq!(paths(&recent)[..2], [Path::new("p2"), Path::new("p1")]);
        assert_eq!(
            recent.move_pinned(0, 2),
            Err(DomainError::RecentRepositoryNotFound)
        );
        assert_eq!(
            recent.move_pinned(2, 0),
            Err(DomainError::RecentRepositoryNotFound)
        );
    }

    #[test]
    fn removing_drops_pinned_or_unpinned_repositories() {
        let mut recent = pinned_list();
        recent.remove(Path::new("p1")).unwrap();
        recent.remove(Path::new("a")).unwrap();
        assert_eq!(paths(&recent), [Path::new("p2"), Path::new("b")]);
        assert_eq!(recent.last_opened(), None);
        assert_eq!(recent.most_recent(), Some(Path::new("b")));
        assert_eq!(
            recent.remove(Path::new("a")),
            Err(DomainError::RecentRepositoryNotFound)
        );
    }

    #[test]
    fn clearing_keeps_the_pinned_repositories() {
        let mut recent = pinned_list();
        recent.clear_unpinned();
        assert_eq!(paths(&recent), [Path::new("p1"), Path::new("p2")]);
        assert_eq!(recent.last_opened(), None);
        assert_eq!(recent.most_recent(), Some(Path::new("p1")));

        let mut recent = pinned_list();
        recent.record_opened("p2".into());
        recent.clear_unpinned();
        assert_eq!(recent.most_recent(), Some(Path::new("p2")));
    }

    #[test]
    fn display_name_is_the_last_component() {
        assert_eq!(
            repository_display_name(&Path::new("code").join("orbit-api")),
            "orbit-api"
        );
        assert_eq!(repository_display_name(Path::new("/")), "/");
    }
}
