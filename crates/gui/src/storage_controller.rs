//! The settings dialog's Storage section: shows how much space each cache
//! uses and clears caches.
//!
//! Thread ownership: the [`StorageController`] lives on the UI thread;
//! sizes are read and caches cleared on the repository worker thread, and
//! results come back as futures run with the injected local spawner.

use std::cell::RefCell;
use std::rc::Rc;

use cherry_git_application::{ClearCache, LoadCacheUsage};

use crate::bindings::apply_storage;
use crate::presenters::{clear_scope, loading_storage, present_storage, storage_failed};
use crate::repository_controller::LocalSpawner;
use crate::repository_worker::RepositoryWorker;
use crate::ui::MainWindow;
use crate::view_models::{CacheKind, StorageViewModel};

/// Application use cases for the cache. They block on file I/O, so they
/// only run on a worker thread.
#[derive(Clone)]
pub struct StorageServices {
    /// Reads the space each cache category uses.
    pub load_cache_usage: LoadCacheUsage,
    /// Deletes cached data.
    pub clear_cache: ClearCache,
}

/// Called on the UI thread after a cache was cleared.
pub(crate) type ClearedListener = Box<dyn Fn()>;

/// UI-thread handle for the Storage section; see the module documentation.
pub(crate) struct StorageController {
    window: slint::Weak<MainWindow>,
    services: StorageServices,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    view: RefCell<StorageViewModel>,
    on_cleared: ClearedListener,
}

impl StorageController {
    pub(crate) fn new(
        window: slint::Weak<MainWindow>,
        services: StorageServices,
        worker: Rc<RepositoryWorker>,
        spawn: LocalSpawner,
        on_cleared: ClearedListener,
    ) -> Rc<Self> {
        Rc::new(Self {
            window,
            services,
            worker,
            spawn,
            view: RefCell::new(loading_storage()),
            on_cleared,
        })
    }

    /// Reads the cache sizes in the background, showing them as loading
    /// meanwhile.
    pub(crate) fn refresh(self: &Rc<Self>) {
        self.update(|view| {
            let busy = view.busy;
            *view = loading_storage();
            view.busy = busy;
        });
        let load = self.services.load_cache_usage.clone();
        let result = self.worker.run(move || load.execute());
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await;
            this.update(|view| {
                let busy = view.busy;
                match result {
                    Some(Ok(usage)) => *view = present_storage(&usage),
                    Some(Err(error)) => {
                        tracing::warn!(
                            error = &error as &dyn std::error::Error,
                            "could not read cache sizes"
                        );
                        storage_failed(view);
                    }
                    None => storage_failed(view),
                }
                view.busy = busy;
            });
        }));
    }

    /// Clears `kind`, or every cache when `None`, in the background; then
    /// notifies the listener and shows the new sizes.
    pub(crate) fn clear(self: &Rc<Self>, kind: Option<CacheKind>) {
        if self.view.borrow().busy {
            return;
        }
        self.update(|view| view.busy = true);
        let clear = self.services.clear_cache.clone();
        let scope = clear_scope(kind);
        let result = self.worker.run(move || clear.execute(scope));
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            match result.await {
                Some(Ok(())) => tracing::info!(?scope, "cache cleared"),
                Some(Err(error)) => tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "could not clear the cache"
                ),
                None => tracing::warn!("cache clearing did not run"),
            }
            this.update(|view| view.busy = false);
            (this.on_cleared)();
            this.refresh();
        }));
    }

    fn update(&self, change: impl FnOnce(&mut StorageViewModel)) {
        let mut view = self.view.borrow_mut();
        change(&mut view);
        if let Some(window) = self.window.upgrade() {
            apply_storage(&window, &view);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::{Arc, Mutex};

    use cherry_git_application::{AppCache, AppCacheError, CacheCategory};
    use slint::Model;

    use super::*;
    use crate::repository_controller::tests::immediate_spawner;
    use crate::ui::SizeUnit as SlintSizeUnit;

    /// Fake cache with a settable size, recording clears.
    #[derive(Default)]
    struct FakeCache {
        bytes: Mutex<u64>,
        fail: bool,
        cleared: Mutex<Vec<Option<CacheCategory>>>,
    }

    impl AppCache for FakeCache {
        fn size(&self, _: CacheCategory) -> Result<u64, AppCacheError> {
            if self.fail {
                return Err("denied".into());
            }
            Ok(*self.bytes.lock().unwrap())
        }

        fn clear(&self, category: CacheCategory) -> Result<(), AppCacheError> {
            self.cleared.lock().unwrap().push(Some(category));
            *self.bytes.lock().unwrap() = 0;
            Ok(())
        }

        fn clear_all(&self) -> Result<(), AppCacheError> {
            if self.fail {
                return Err("denied".into());
            }
            self.cleared.lock().unwrap().push(None);
            *self.bytes.lock().unwrap() = 0;
            Ok(())
        }
    }

    fn window() -> MainWindow {
        i_slint_backend_testing::init_no_event_loop();
        MainWindow::new().unwrap()
    }

    fn controller(
        window: &MainWindow,
        cache: &Arc<FakeCache>,
        cleared: &Rc<Cell<u32>>,
    ) -> Rc<StorageController> {
        let counter = Rc::clone(cleared);
        StorageController::new(
            slint::ComponentHandle::as_weak(window),
            StorageServices {
                load_cache_usage: LoadCacheUsage::new(Arc::clone(cache) as _),
                clear_cache: ClearCache::new(Arc::clone(cache) as _),
            },
            Rc::new(RepositoryWorker::inline()),
            immediate_spawner(),
            Box::new(move || counter.set(counter.get() + 1)),
        )
    }

    #[test]
    fn refresh_shows_each_cache_size() {
        let window = window();
        let cache = Arc::new(FakeCache::default());
        *cache.bytes.lock().unwrap() = 3 * 1024 * 1024;
        let storage = controller(&window, &cache, &Rc::default());
        storage.refresh();
        assert!(!window.get_storage_loading());
        assert!(!window.get_storage_failed());
        let row = window.get_cache_usage().row_data(0).unwrap();
        assert_eq!(row.size, "3.0");
        assert_eq!(row.unit, SlintSizeUnit::Megabytes);
    }

    #[test]
    fn unreadable_sizes_are_reported() {
        let window = window();
        let cache = Arc::new(FakeCache {
            fail: true,
            ..FakeCache::default()
        });
        let storage = controller(&window, &cache, &Rc::default());
        storage.refresh();
        assert!(window.get_storage_failed());
        assert_eq!(window.get_cache_usage().row_count(), 1);
    }

    #[test]
    fn clearing_notifies_and_refreshes_the_sizes() {
        let window = window();
        let cache = Arc::new(FakeCache::default());
        *cache.bytes.lock().unwrap() = 4096;
        let cleared = Rc::new(Cell::new(0));
        let storage = controller(&window, &cache, &cleared);
        storage.clear(Some(CacheKind::AuthorPhotos));
        storage.clear(None);
        assert_eq!(
            *cache.cleared.lock().unwrap(),
            [Some(CacheCategory::AuthorPhotos), None]
        );
        assert_eq!(cleared.get(), 2);
        assert!(!window.get_storage_busy());
        assert_eq!(window.get_cache_usage().row_data(0).unwrap().size, "0");
    }

    #[test]
    fn failed_clears_still_notify_and_refresh() {
        let window = window();
        let cache = Arc::new(FakeCache {
            fail: true,
            ..FakeCache::default()
        });
        let cleared = Rc::new(Cell::new(0));
        let storage = controller(&window, &cache, &cleared);
        storage.clear(None);
        assert_eq!(cleared.get(), 1);
        assert!(!window.get_storage_busy());
        assert!(window.get_storage_failed());
    }

    #[test]
    fn clears_are_ignored_while_one_runs() {
        let window = window();
        let cache = Arc::new(FakeCache::default());
        let storage = controller(&window, &cache, &Rc::default());
        storage.view.borrow_mut().busy = true;
        storage.clear(None);
        assert!(cache.cleared.lock().unwrap().is_empty());
    }
}
