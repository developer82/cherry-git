//! Per-user file locations.

use std::path::{Path, PathBuf};

use cherry_git_shared::constants::APP_ID;

/// File name of the user settings file inside the configuration directory.
pub const SETTINGS_FILE_NAME: &str = "settings.toml";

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

/// Settings file location within a given configuration directory.
fn settings_file_in(config_dir: &Path) -> PathBuf {
    config_dir.join(APP_ID).join(SETTINGS_FILE_NAME)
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
    fn settings_file_path_ends_with_app_folder_and_file_name() {
        // A config dir exists on all supported desktop OSes for real users.
        if let Some(path) = settings_file_path() {
            assert!(path.ends_with(Path::new(APP_ID).join(SETTINGS_FILE_NAME)));
        }
    }
}
