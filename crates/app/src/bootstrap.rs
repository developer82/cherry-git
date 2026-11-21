//! Service construction and logging initialization.

use std::path::PathBuf;
use std::sync::Arc;

use cherry_git_application::{GetGreeting, LoadSettings, SaveSettings, SettingsStore};
use cherry_git_domain::UserSettings;
use cherry_git_gui::{ActivationSource, WindowFrame};
use cherry_git_infrastructure::filesystem::settings_file_path;
use cherry_git_infrastructure::platform::{self, WindowFrameSupport};
use cherry_git_infrastructure::{InMemorySettingsStore, StaticGreetingSource, TomlSettingsStore};
use tracing_subscriber::EnvFilter;

/// Environment variable controlling the log filter (e.g. `debug`, `cherry_git=trace`).
pub const LOG_ENV_VAR: &str = "CHERRY_GIT_LOG";

/// Log filter used when [`LOG_ENV_VAR`] is unset or invalid.
pub const DEFAULT_LOG_FILTER: &str = "info";

/// Greeting shown on the home screen.
const DEFAULT_GREETING: &str = "Hello World!";

/// Application services shared with the GUI.
pub struct Services {
    /// Query for the home-screen greeting.
    pub get_greeting: GetGreeting,
    /// Query for the user's saved settings.
    pub load_settings: LoadSettings,
    /// Command saving the user's settings.
    pub save_settings: SaveSettings,
}

/// Constructs concrete adapters and application services.
#[must_use]
pub fn build_services() -> Services {
    let greeting_source = Arc::new(StaticGreetingSource::new(DEFAULT_GREETING));
    let settings_store = settings_store(settings_file_path());
    Services {
        get_greeting: GetGreeting::new(greeting_source),
        load_settings: LoadSettings::new(Arc::clone(&settings_store)),
        save_settings: SaveSettings::new(settings_store),
    }
}

/// Settings stored in the file at `path`, or kept in memory for this
/// session when the OS provides no configuration directory.
#[must_use]
pub fn settings_store(path: Option<PathBuf>) -> Arc<dyn SettingsStore> {
    match path {
        Some(path) => {
            tracing::debug!(path = %path.display(), "settings file");
            Arc::new(TomlSettingsStore::new(path))
        }
        None => {
            tracing::warn!("no configuration directory; settings will not persist");
            Arc::new(InMemorySettingsStore::default())
        }
    }
}

/// Loads the user's saved settings, falling back to defaults (and logging a
/// warning) if they cannot be read, so a bad settings file never blocks startup.
#[must_use]
pub fn initial_settings(load_settings: &LoadSettings) -> UserSettings {
    load_settings.execute().unwrap_or_else(|error| {
        tracing::warn!(
            error = &error as &dyn std::error::Error,
            "using default settings"
        );
        UserSettings::default()
    })
}

/// Maps what the OS supports for window frames to the GUI frame mode.
#[must_use]
pub fn window_frame(support: WindowFrameSupport) -> WindowFrame {
    match support {
        WindowFrameSupport::NativeOverlay { title_bar_height } => WindowFrame::NativeOverlay {
            native_title_bar_height: title_bar_height,
        },
        WindowFrameSupport::Frameless { app_rounds_corners } => WindowFrame::Frameless {
            round_corners: app_rounds_corners,
        },
    }
}

/// Selects the windowing backend with OS-specific window adjustments and
/// returns the frame mode for the GUI. Call once, before creating windows.
///
/// # Errors
///
/// Returns [`slint::PlatformError`] if the windowing backend cannot start.
pub fn install_window_backend() -> Result<WindowFrame, slint::PlatformError> {
    platform::install_window_backend().map(window_frame)
}

/// Window activation events from the windowing backend, for the GUI.
#[must_use]
pub fn window_activation_source() -> ActivationSource {
    Box::new(platform::observe_window_activation)
}

/// Builds the log filter from an optional directive string, falling back to
/// [`DEFAULT_LOG_FILTER`] when absent or invalid.
#[must_use]
pub fn log_filter(directives: Option<&str>) -> EnvFilter {
    directives
        .and_then(|value| EnvFilter::try_new(value).ok())
        .unwrap_or_else(|| EnvFilter::new(DEFAULT_LOG_FILTER))
}

/// Initializes structured logging to stderr. Call once at startup.
///
/// If a global subscriber is already installed, this is a no-op.
pub fn init_logging() {
    let directives = std::env::var(LOG_ENV_VAR).ok();
    let _ = tracing_subscriber::fmt()
        .with_env_filter(log_filter(directives.as_deref()))
        .with_writer(std::io::stderr)
        .try_init();
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::ThemePreference;

    use super::*;

    #[test]
    fn services_provide_hello_world_greeting() {
        let services = build_services();
        let greeting = services.get_greeting.execute().unwrap();
        assert_eq!(greeting.as_str(), "Hello World!");
    }

    #[test]
    fn settings_persist_to_file_between_store_instances() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("settings.toml");
        let saved = UserSettings::default().with_theme(ThemePreference::Dark);
        SaveSettings::new(settings_store(Some(path.clone())))
            .execute(&saved)
            .unwrap();
        let reloaded = LoadSettings::new(settings_store(Some(path)));
        assert_eq!(initial_settings(&reloaded), saved);
    }

    #[test]
    fn settings_without_config_dir_last_for_the_session() {
        let store = settings_store(None);
        let saved = UserSettings::default().with_theme(ThemePreference::Light);
        SaveSettings::new(Arc::clone(&store))
            .execute(&saved)
            .unwrap();
        assert_eq!(initial_settings(&LoadSettings::new(store)), saved);
    }

    #[test]
    fn unreadable_settings_fall_back_to_defaults() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "theme = [broken").unwrap();
        let load = LoadSettings::new(settings_store(Some(path)));
        assert_eq!(initial_settings(&load), UserSettings::default());
    }

    #[test]
    fn native_overlay_support_maps_to_native_overlay_frame() {
        assert_eq!(
            window_frame(WindowFrameSupport::NativeOverlay {
                title_bar_height: 28.0
            }),
            WindowFrame::NativeOverlay {
                native_title_bar_height: 28.0
            }
        );
    }

    #[test]
    fn frameless_support_maps_corner_rounding() {
        for app_rounds_corners in [true, false] {
            assert_eq!(
                window_frame(WindowFrameSupport::Frameless { app_rounds_corners }),
                WindowFrame::Frameless {
                    round_corners: app_rounds_corners
                }
            );
        }
    }

    #[test]
    fn log_filter_uses_valid_directives() {
        assert_eq!(log_filter(Some("debug")).to_string(), "debug");
    }

    #[test]
    fn log_filter_falls_back_when_missing() {
        assert_eq!(log_filter(None).to_string(), DEFAULT_LOG_FILTER);
    }

    #[test]
    fn log_filter_falls_back_when_invalid() {
        assert_eq!(log_filter(Some("=[")).to_string(), DEFAULT_LOG_FILTER);
    }

    #[test]
    fn init_logging_is_idempotent() {
        init_logging();
        init_logging();
    }
}
