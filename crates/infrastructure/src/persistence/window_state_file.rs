//! The main window's geometry stored as a versioned TOML file.
//!
//! Schema (version 1). `x` and `y` are the window frame's top-left corner in
//! physical desktop pixels and are left out where the platform does not
//! report window positions (Wayland); `width` and `height` are the content
//! size in logical pixels, when not maximized:
//!
//! ```toml
//! version = 1
//!
//! [window]
//! x = 192
//! y = 108
//! width = 1536
//! height = 864
//! maximized = false
//! ```
//!
//! A missing, malformed, or zero-sized entry loads as "nothing saved", so
//! the window falls back to its default placement.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use cherry_git_application::{WindowStateStore, WindowStateStoreError};
use cherry_git_domain::{ScreenPoint, WindowGeometry};
use serde::{Deserialize, Serialize};

use super::atomic_file::write_atomically;

/// Schema version written by this build.
const SCHEMA_VERSION: u32 = 1;

/// On-disk representation of the window state.
#[derive(Debug, Serialize, Deserialize)]
struct WindowStateFile {
    #[serde(default = "current_version")]
    version: u32,
    #[serde(default)]
    window: Option<WindowEntry>,
}

fn current_version() -> u32 {
    SCHEMA_VERSION
}

#[derive(Debug, Serialize, Deserialize)]
struct WindowEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    x: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    y: Option<i32>,
    width: u32,
    height: u32,
    #[serde(default)]
    maximized: bool,
}

impl From<&WindowGeometry> for WindowStateFile {
    fn from(geometry: &WindowGeometry) -> Self {
        Self {
            version: SCHEMA_VERSION,
            window: Some(WindowEntry {
                x: geometry.position.map(|position| position.x),
                y: geometry.position.map(|position| position.y),
                width: geometry.width,
                height: geometry.height,
                maximized: geometry.maximized,
            }),
        }
    }
}

impl WindowStateFile {
    /// The saved geometry, if usable. A position needs both coordinates.
    fn geometry(self) -> Option<WindowGeometry> {
        let entry = self.window?;
        let position = match (entry.x, entry.y) {
            (Some(x), Some(y)) => Some(ScreenPoint { x, y }),
            _ => None,
        };
        Some(WindowGeometry {
            position,
            width: entry.width,
            height: entry.height,
            maximized: entry.maximized,
        })
        .filter(WindowGeometry::is_usable)
    }
}

/// Stores the window geometry in a TOML file, replacing it atomically on
/// save.
#[derive(Debug, Clone)]
pub struct TomlWindowStateStore {
    path: PathBuf,
}

impl TomlWindowStateStore {
    /// Creates a store backed by the file at `path`. The file and its parent
    /// directories are created on the first save.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Path of the file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl WindowStateStore for TomlWindowStateStore {
    fn load(&self) -> Result<Option<WindowGeometry>, WindowStateStoreError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(Box::new(error)),
        };
        match toml::from_str::<WindowStateFile>(&text) {
            Ok(file) => Ok(file.geometry()),
            Err(error) => {
                // Not worth failing over: the window opens at its default
                // place and the file is replaced on exit.
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "window state file is malformed; using the default window placement"
                );
                Ok(None)
            }
        }
    }

    fn save(&self, geometry: &WindowGeometry) -> Result<(), WindowStateStoreError> {
        let text = toml::to_string(&WindowStateFile::from(geometry))?;
        Ok(write_atomically(&self.path, text.as_bytes())?)
    }
}

/// Keeps the window geometry in memory for the current session only.
///
/// Fallback for systems without a per-user configuration directory.
#[derive(Debug, Default)]
pub struct InMemoryWindowStateStore {
    geometry: Mutex<Option<WindowGeometry>>,
}

impl WindowStateStore for InMemoryWindowStateStore {
    fn load(&self) -> Result<Option<WindowGeometry>, WindowStateStoreError> {
        Ok(*self
            .geometry
            .lock()
            .map_err(|_| "window state lock poisoned")?)
    }

    fn save(&self, geometry: &WindowGeometry) -> Result<(), WindowStateStoreError> {
        *self
            .geometry
            .lock()
            .map_err(|_| "window state lock poisoned")? = Some(*geometry);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    fn geometry(position: Option<(i32, i32)>, maximized: bool) -> WindowGeometry {
        WindowGeometry {
            position: position.map(|(x, y)| ScreenPoint { x, y }),
            width: 1536,
            height: 864,
            maximized,
        }
    }

    fn load_text(text: &str) -> Option<WindowGeometry> {
        let dir = TempDir::new().unwrap();
        let store = TomlWindowStateStore::new(dir.path().join("window_state.toml"));
        fs::write(store.path(), text).unwrap();
        store.load().unwrap()
    }

    #[test]
    fn missing_file_loads_as_nothing_saved() {
        let dir = TempDir::new().unwrap();
        let store = TomlWindowStateStore::new(dir.path().join("window_state.toml"));
        assert_eq!(store.load().unwrap(), None);
    }

    #[test]
    fn geometry_round_trips() {
        let dir = TempDir::new().unwrap();
        let store =
            TomlWindowStateStore::new(dir.path().join("cherry-git").join("window_state.toml"));
        for saved in [
            geometry(Some((-1700, 40)), false),
            geometry(Some((0, 0)), true),
            geometry(None, false),
        ] {
            store.save(&saved).unwrap();
            assert_eq!(store.load().unwrap(), Some(saved));
        }
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("version = 1"), "{text}");
        assert!(text.contains("[window]"), "{text}");
        assert!(!text.contains("x ="), "no position on Wayland: {text}");
    }

    #[test]
    fn malformed_or_incomplete_files_load_as_nothing_saved() {
        assert_eq!(load_text("[window"), None);
        assert_eq!(load_text("version = 1\n"), None);
        assert_eq!(load_text("[window]\nwidth = 0\nheight = 600\n"), None);
        assert_eq!(load_text("[window]\nwidth = -5\nheight = 600\n"), None);
    }

    #[test]
    fn a_position_needs_both_coordinates() {
        assert_eq!(
            load_text("[window]\nx = 5\nwidth = 1536\nheight = 864\n"),
            Some(geometry(None, false))
        );
    }

    #[test]
    fn unreadable_path_is_an_error() {
        let dir = TempDir::new().unwrap();
        assert!(TomlWindowStateStore::new(dir.path()).load().is_err());
    }

    #[test]
    fn failed_save_is_an_error() {
        let dir = TempDir::new().unwrap();
        let target = dir.path().join("window_state.toml");
        fs::create_dir_all(target.join("occupied")).unwrap();
        assert!(
            TomlWindowStateStore::new(&target)
                .save(&geometry(None, false))
                .is_err()
        );
    }

    #[test]
    fn in_memory_store_keeps_last_saved_geometry() {
        let store = InMemoryWindowStateStore::default();
        assert_eq!(store.load().unwrap(), None);
        store.save(&geometry(Some((1, 2)), true)).unwrap();
        assert_eq!(store.load().unwrap(), Some(geometry(Some((1, 2)), true)));
    }
}
