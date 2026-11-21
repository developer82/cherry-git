//! The [`RecentRepositories`] entity.

use std::path::{Path, PathBuf};

/// Maximum number of repositories remembered in the recent list.
pub const MAX_RECENT_REPOSITORIES: usize = 10;

/// Repositories the user opened, most recently used first, without
/// duplicates and at most [`MAX_RECENT_REPOSITORIES`] long.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecentRepositories {
    paths: Vec<PathBuf>,
}

impl RecentRepositories {
    /// Builds the list from paths ordered most recently used first.
    /// Duplicates keep their first (most recent) position, and paths beyond
    /// [`MAX_RECENT_REPOSITORIES`] are dropped.
    #[must_use]
    pub fn from_paths(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        let mut recent = Self::default();
        for path in paths {
            if recent.paths.len() == MAX_RECENT_REPOSITORIES {
                break;
            }
            if !recent.contains(&path) {
                recent.paths.push(path);
            }
        }
        recent
    }

    /// Records that `path` was just opened: it moves to the front, and the
    /// least recently used entry is dropped when the list is full.
    pub fn record_opened(&mut self, path: PathBuf) {
        self.paths.retain(|existing| *existing != path);
        self.paths.insert(0, path);
        self.paths.truncate(MAX_RECENT_REPOSITORIES);
    }

    /// The most recently used repository, if any.
    #[must_use]
    pub fn most_recent(&self) -> Option<&Path> {
        self.paths.first().map(PathBuf::as_path)
    }

    /// Whether `path` is in the list.
    #[must_use]
    pub fn contains(&self, path: &Path) -> bool {
        self.paths.iter().any(|existing| existing == path)
    }

    /// The repositories, most recently used first.
    pub fn iter(&self) -> impl Iterator<Item = &Path> {
        self.paths.iter().map(PathBuf::as_path)
    }

    /// The repository at `index` (0 is the most recent).
    #[must_use]
    pub fn get(&self, index: usize) -> Option<&Path> {
        self.paths.get(index).map(PathBuf::as_path)
    }

    /// Number of repositories in the list.
    #[must_use]
    pub fn len(&self) -> usize {
        self.paths.len()
    }

    /// Whether the list is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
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

    #[test]
    fn display_name_is_the_last_component() {
        assert_eq!(
            repository_display_name(&Path::new("code").join("orbit-api")),
            "orbit-api"
        );
        assert_eq!(repository_display_name(Path::new("/")), "/");
    }
}
