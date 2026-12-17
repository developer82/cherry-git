//! Per-user file locations, disk usage of file trees, and watching
//! repositories for changes.

mod disk_usage;
mod file_entries;
mod ignored_paths;
mod repository_files;
mod watcher;

pub use disk_usage::FsRepositoryDiskUsage;
pub(crate) use disk_usage::{WalkError, tree_size};
pub use file_entries::FsFileEntries;
pub use repository_files::FsRepositoryFiles;
pub use watcher::NotifyRepositoryWatcher;

use std::path::{Path, PathBuf};

use cherry_git_shared::constants::APP_ID;

/// File name of the user settings file inside the configuration directory.
pub const SETTINGS_FILE_NAME: &str = "settings.toml";

/// File name of the recent repositories list inside the configuration
/// directory.
pub const RECENT_REPOSITORIES_FILE_NAME: &str = "recent_repositories.toml";

/// File name of the commit bookmarks inside the application data
/// directory.
pub const BOOKMARKS_FILE_NAME: &str = "bookmarks.toml";

/// File name of the main window's size and position inside the
/// configuration directory.
pub const WINDOW_STATE_FILE_NAME: &str = "window_state.toml";

/// Path of the user settings file, or `None` if the OS reports no
/// configuration directory (for example, no home directory is set).
///
/// - macOS: `~/Library/Application Support/cherry-git/settings.toml`
/// - Linux: `$XDG_CONFIG_HOME/cherry-git/settings.toml` (or `~/.config/...`)
/// - Windows: `%APPDATA%\cherry-git\settings.toml`
#[must_use]
pub fn settings_file_path() -> Option<PathBuf> {
    dirs::config_dir().map(|config| settings_file_in(&config))
}

/// Path of the recent repositories file (next to the settings file), or
/// `None` if the OS reports no configuration directory.
#[must_use]
pub fn recent_repositories_file_path() -> Option<PathBuf> {
    dirs::config_dir().map(|config| app_file_in(&config, RECENT_REPOSITORIES_FILE_NAME))
}

/// Path of the main window's size and position file (next to the settings
/// file), or `None` if the OS reports no configuration directory.
#[must_use]
pub fn window_state_file_path() -> Option<PathBuf> {
    dirs::config_dir().map(|config| app_file_in(&config, WINDOW_STATE_FILE_NAME))
}

/// The application's cache directory (author photos and other disposable
/// data), or `None` if the OS reports no cache directory. Holds only
/// re-creatable data: the user can delete it from the settings.
///
/// - macOS: `~/Library/Caches/cherry-git`
/// - Linux: `$XDG_CACHE_HOME/cherry-git` (or `~/.cache/cherry-git`)
/// - Windows: `%LOCALAPPDATA%\cherry-git`
#[must_use]
pub fn cache_dir_path() -> Option<PathBuf> {
    dirs::cache_dir().map(|cache| cache.join(APP_ID))
}

/// Folder of the saved agent conversations (one file per repository), or
/// `None` if the OS reports no data directory. They are user data, not
/// cache: clearing the cache keeps them.
///
/// - macOS: `~/Library/Application Support/cherry-git/chats`
/// - Linux: `$XDG_DATA_HOME/cherry-git/chats` (or `~/.local/share/...`)
/// - Windows: `%APPDATA%\cherry-git\chats`
#[must_use]
pub fn chats_dir_path() -> Option<PathBuf> {
    dirs::data_dir().map(|data| data.join(APP_ID).join("chats"))
}

/// Path of the commit bookmarks file in the per-user data directory, or
/// `None` if the OS reports none.
///
/// - macOS: `~/Library/Application Support/cherry-git/bookmarks.toml`
/// - Linux: `$XDG_DATA_HOME/cherry-git/bookmarks.toml` (or
///   `~/.local/share/...`)
/// - Windows: `%APPDATA%\cherry-git\bookmarks.toml`
#[must_use]
pub fn bookmarks_file_path() -> Option<PathBuf> {
    dirs::data_dir().map(|data| data.join(APP_ID).join(BOOKMARKS_FILE_NAME))
}

/// Settings file location within a given configuration directory.
fn settings_file_in(config_dir: &Path) -> PathBuf {
    app_file_in(config_dir, SETTINGS_FILE_NAME)
}

/// Location of the app's file `name` within a configuration directory.
fn app_file_in(config_dir: &Path, name: &str) -> PathBuf {
    config_dir.join(APP_ID).join(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_file_lives_in_app_folder_of_config_dir() {
        let config = Path::new("config-root");
        assert_eq!(
            settings_file_in(config),
            config.join("cherry-git").join("settings.toml")
        );
    }

    #[test]
    fn recent_repositories_file_sits_next_to_settings() {
        if let (Some(recent), Some(settings)) =
            (recent_repositories_file_path(), settings_file_path())
        {
            assert_eq!(recent.parent(), settings.parent());
            assert!(recent.ends_with(RECENT_REPOSITORIES_FILE_NAME));
        }
    }

    #[test]
    fn bookmarks_file_is_in_the_app_data_folder() {
        if let Some(path) = bookmarks_file_path() {
            assert!(path.ends_with(Path::new(APP_ID).join(BOOKMARKS_FILE_NAME)));
        }
    }

    #[test]
    fn window_state_file_sits_next_to_settings() {
        if let (Some(window), Some(settings)) = (window_state_file_path(), settings_file_path()) {
            assert_eq!(window.parent(), settings.parent());
            assert!(window.ends_with(WINDOW_STATE_FILE_NAME));
        }
    }

    #[test]
    fn cache_dir_is_the_app_folder_of_the_os_cache_dir() {
        if let Some(path) = cache_dir_path() {
            assert!(path.ends_with(APP_ID));
            assert_ne!(
                Some(path.as_path()),
                settings_file_path().as_deref().and_then(Path::parent)
            );
        }
    }

    #[test]
    fn settings_file_path_ends_with_app_folder_and_file_name() {
        // A config dir exists on all supported desktop OSes for real users.
        if let Some(path) = settings_file_path() {
            assert!(path.ends_with(Path::new(APP_ID).join(SETTINGS_FILE_NAME)));
        }
    }
}
