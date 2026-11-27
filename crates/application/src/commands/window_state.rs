//! Remembers the main window's geometry while the app runs and saves it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use cherry_git_domain::{WindowGeometry, WindowObservation};

use crate::errors::ApplicationError;
use crate::ports::window_state_store::WindowStateStore;

/// Follows the main window's size, position, and maximized state, and saves
/// them to a [`WindowStateStore`] so the next session starts the same way.
pub struct RememberWindowState {
    store: Arc<dyn WindowStateStore>,
    state: Mutex<Remembered>,
}

/// The geometry followed so far and the geometry last saved (or loaded).
#[derive(Debug, Default)]
struct Remembered {
    current: Option<WindowGeometry>,
    saved: Option<WindowGeometry>,
}

impl RememberWindowState {
    /// Creates the command with an injected store. `saved` is the geometry
    /// loaded at startup, so an unchanged window is not written again.
    #[must_use]
    pub fn new(store: Arc<dyn WindowStateStore>, saved: Option<WindowGeometry>) -> Self {
        Self {
            store,
            state: Mutex::new(Remembered {
                current: saved,
                saved,
            }),
        }
    }

    /// The geometry followed so far.
    #[must_use]
    pub fn current(&self) -> Option<WindowGeometry> {
        self.lock().current
    }

    /// Sets the geometry the window starts with.
    pub fn start_from(&self, geometry: WindowGeometry) {
        self.lock().current = Some(geometry);
    }

    /// Follows a change of the window (see [`WindowGeometry::remember`]).
    pub fn observe(&self, observed: &WindowObservation) {
        let mut state = self.lock();
        state.current = WindowGeometry::remember(state.current, observed);
    }

    /// Saves the followed geometry if it changed since the last save.
    /// Returns whether anything was written.
    ///
    /// Blocks on I/O.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::WindowStateNotSaved`] if the store fails.
    pub fn save(&self) -> Result<bool, ApplicationError> {
        let geometry = {
            let state = self.lock();
            match state.current {
                Some(current) if state.saved != Some(current) => current,
                _ => return Ok(false),
            }
        };
        // The lock is released while writing.
        self.store
            .save(&geometry)
            .map_err(ApplicationError::WindowStateNotSaved)?;
        self.lock().saved = Some(geometry);
        Ok(true)
    }

    /// The state; a panic while holding the lock cannot leave it invalid.
    fn lock(&self) -> MutexGuard<'_, Remembered> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use cherry_git_domain::ScreenPoint;

    use super::*;
    use crate::ports::window_state_store::WindowStateStoreError;

    /// Hand-written fake recording saves, or failing them.
    #[derive(Default)]
    struct FakeStore {
        saved: Mutex<Vec<WindowGeometry>>,
        fail: bool,
    }

    impl WindowStateStore for FakeStore {
        fn load(&self) -> Result<Option<WindowGeometry>, WindowStateStoreError> {
            unreachable!("the command never loads")
        }

        fn save(&self, geometry: &WindowGeometry) -> Result<(), WindowStateStoreError> {
            if self.fail {
                return Err(Box::new(io::Error::other("disk full")));
            }
            self.saved.lock().unwrap().push(*geometry);
            Ok(())
        }
    }

    fn geometry(x: i32, width: u32) -> WindowGeometry {
        WindowGeometry {
            position: Some(ScreenPoint { x, y: 0 }),
            width,
            height: 600,
            maximized: false,
        }
    }

    fn observed(x: i32, width: u32, maximized: bool) -> WindowObservation {
        WindowObservation {
            position: Some(ScreenPoint { x, y: 0 }),
            width,
            height: 600,
            maximized,
            minimized: false,
            fullscreen: false,
        }
    }

    #[test]
    fn nothing_is_saved_until_the_window_changes() {
        let store = Arc::new(FakeStore::default());
        let command = RememberWindowState::new(Arc::clone(&store) as _, Some(geometry(0, 900)));
        assert_eq!(command.current(), Some(geometry(0, 900)));
        assert!(!command.save().unwrap());
        let empty = RememberWindowState::new(Arc::clone(&store) as _, None);
        assert!(!empty.save().unwrap());
        assert!(store.saved.lock().unwrap().is_empty());
    }

    #[test]
    fn changes_are_saved_once() {
        let store = Arc::new(FakeStore::default());
        let command = RememberWindowState::new(Arc::clone(&store) as _, Some(geometry(0, 900)));
        command.observe(&observed(50, 1000, false));
        assert!(command.save().unwrap());
        assert!(!command.save().unwrap(), "unchanged since the last save");
        assert_eq!(*store.saved.lock().unwrap(), vec![geometry(50, 1000)]);
    }

    #[test]
    fn maximizing_keeps_the_starting_geometry() {
        let store = Arc::new(FakeStore::default());
        let command = RememberWindowState::new(Arc::clone(&store) as _, None);
        command.start_from(geometry(10, 1200));
        command.observe(&observed(0, 2560, true));
        command.save().unwrap();
        assert_eq!(
            *store.saved.lock().unwrap(),
            vec![WindowGeometry {
                maximized: true,
                ..geometry(10, 1200)
            }]
        );
    }

    #[test]
    fn failed_saves_are_reported_and_retried() {
        let store = Arc::new(FakeStore {
            fail: true,
            ..FakeStore::default()
        });
        let command = RememberWindowState::new(store as _, None);
        command.start_from(geometry(0, 900));
        assert!(matches!(
            command.save(),
            Err(ApplicationError::WindowStateNotSaved(_))
        ));
        assert!(command.save().is_err(), "still unsaved");
    }
}
