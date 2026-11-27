//! Query for the main window's remembered geometry.

use std::sync::Arc;

use cherry_git_domain::WindowGeometry;

use crate::errors::ApplicationError;
use crate::ports::window_state_store::WindowStateStore;

/// Loads the saved [`WindowGeometry`].
#[derive(Clone)]
pub struct LoadWindowState {
    store: Arc<dyn WindowStateStore>,
}

impl LoadWindowState {
    /// Creates the query with an injected store.
    #[must_use]
    pub fn new(store: Arc<dyn WindowStateStore>) -> Self {
        Self { store }
    }

    /// Executes the query: `None` when no geometry has been saved.
    ///
    /// # Errors
    ///
    /// [`ApplicationError::WindowStateUnavailable`] if saved geometry
    /// exists but cannot be read.
    pub fn execute(&self) -> Result<Option<WindowGeometry>, ApplicationError> {
        self.store
            .load()
            .map_err(ApplicationError::WindowStateUnavailable)
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use cherry_git_domain::ScreenPoint;

    use super::*;
    use crate::ports::window_state_store::WindowStateStoreError;

    struct FixedStore(Option<WindowGeometry>, bool);

    impl WindowStateStore for FixedStore {
        fn load(&self) -> Result<Option<WindowGeometry>, WindowStateStoreError> {
            if self.1 {
                Err(Box::new(io::Error::other("unreadable")))
            } else {
                Ok(self.0)
            }
        }

        fn save(&self, _geometry: &WindowGeometry) -> Result<(), WindowStateStoreError> {
            unreachable!("queries never save")
        }
    }

    #[test]
    fn returns_the_saved_geometry() {
        let geometry = WindowGeometry {
            position: Some(ScreenPoint { x: 1, y: 2 }),
            width: 900,
            height: 600,
            maximized: true,
        };
        let query = LoadWindowState::new(Arc::new(FixedStore(Some(geometry), false)));
        assert_eq!(query.execute().unwrap(), Some(geometry));
        let empty = LoadWindowState::new(Arc::new(FixedStore(None, false)));
        assert_eq!(empty.execute().unwrap(), None);
    }

    #[test]
    fn store_failures_are_reported() {
        let query = LoadWindowState::new(Arc::new(FixedStore(None, true)));
        assert!(matches!(
            query.execute(),
            Err(ApplicationError::WindowStateUnavailable(_))
        ));
    }
}
