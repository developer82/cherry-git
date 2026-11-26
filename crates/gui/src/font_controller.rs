//! Reads the installed fonts in the background for the interface font
//! setting.
//!
//! Thread ownership: [`FontController`] lives on the UI thread and owns the
//! [`FontCatalogState`]; the scan (which reads every installed font file's
//! names, and on Linux runs `fc-match`) runs on the injected worker thread,
//! and its result is stored and reported on the UI thread by a future run
//! with the injected local spawner.

use std::cell::{Cell, Ref, RefCell};
use std::rc::Rc;

use cherry_git_application::ListFonts;

use crate::presenters::FontCatalogState;
use crate::repository_controller::LocalSpawner;
use crate::repository_worker::RepositoryWorker;

/// Called on the UI thread once the installed fonts were read (or could
/// not be).
pub(crate) type CatalogListener = Box<dyn Fn(&FontCatalogState)>;

/// UI-thread handle for the font scan; see the module documentation.
pub(crate) struct FontController {
    list_fonts: ListFonts,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    /// The platform's preferred monospace family, known without a scan.
    preferred_monospace: String,
    catalog: RefCell<FontCatalogState>,
    /// A scan was started; fonts are read once per run.
    started: Cell<bool>,
}

impl FontController {
    pub(crate) fn new(
        list_fonts: ListFonts,
        worker: Rc<RepositoryWorker>,
        spawn: LocalSpawner,
    ) -> Rc<Self> {
        Rc::new(Self {
            preferred_monospace: list_fonts.preferred_monospace(),
            list_fonts,
            worker,
            spawn,
            catalog: RefCell::new(FontCatalogState::Loading),
            started: Cell::new(false),
        })
    }

    /// The platform's preferred monospace family (before the scan confirms
    /// it is installed).
    pub(crate) fn preferred_monospace(&self) -> &str {
        &self.preferred_monospace
    }

    /// What is known about the installed fonts.
    pub(crate) fn catalog(&self) -> Ref<'_, FontCatalogState> {
        self.catalog.borrow()
    }

    /// Reads the installed fonts in the background, then stores the result
    /// and reports it to `on_ready`. Only the first call scans.
    pub(crate) fn start(self: &Rc<Self>, on_ready: CatalogListener) {
        if self.started.replace(true) {
            return;
        }
        let list_fonts = self.list_fonts.clone();
        let result = self.worker.run(move || list_fonts.execute());
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let catalog = match result.await {
                Some(Ok(snapshot)) => FontCatalogState::Ready(snapshot),
                Some(Err(error)) => {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not read the installed fonts"
                    );
                    FontCatalogState::Failed
                }
                None => {
                    tracing::warn!("installed fonts were not read");
                    FontCatalogState::Failed
                }
            };
            *this.catalog.borrow_mut() = catalog;
            on_ready(&this.catalog.borrow());
        }));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use cherry_git_application::{FontCatalog, FontCatalogError, FontCatalogSnapshot};

    use super::*;
    use crate::repository_controller::tests::immediate_spawner;

    /// Fake catalog: fixed families, or a failure when `None`.
    struct FakeCatalog(Option<Vec<String>>);

    impl FontCatalog for FakeCatalog {
        fn installed_families(&self) -> Result<Vec<String>, FontCatalogError> {
            self.0
                .clone()
                .ok_or_else(|| FontCatalogError("unreadable".into()))
        }

        fn default_candidates(&self) -> Vec<String> {
            vec!["Monaco".to_owned(), "Menlo".to_owned()]
        }
    }

    fn controller(families: Option<&[&str]>, spawn: LocalSpawner) -> Rc<FontController> {
        let families = families.map(|names| names.iter().map(|n| (*n).to_owned()).collect());
        FontController::new(
            ListFonts::new(Arc::new(FakeCatalog(families))),
            Rc::new(RepositoryWorker::inline()),
            spawn,
        )
    }

    fn recorder() -> (CatalogListener, Rc<RefCell<Vec<FontCatalogState>>>) {
        let reports = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&reports);
        (
            Box::new(move |catalog| sink.borrow_mut().push(catalog.clone())),
            reports,
        )
    }

    #[test]
    fn is_loading_with_the_preferred_monospace_before_the_scan() {
        let fonts = controller(Some(&["Menlo"]), immediate_spawner());
        assert_eq!(*fonts.catalog(), FontCatalogState::Loading);
        assert_eq!(fonts.preferred_monospace(), "Monaco");
    }

    #[test]
    fn stores_and_reports_the_installed_fonts() {
        let fonts = controller(Some(&["Menlo", "Arial"]), immediate_spawner());
        let (listener, reports) = recorder();
        fonts.start(listener);
        let expected = FontCatalogState::Ready(FontCatalogSnapshot {
            families: vec!["Arial".to_owned(), "Menlo".to_owned()],
            monospace_family: "Menlo".to_owned(),
        });
        assert_eq!(*fonts.catalog(), expected);
        assert_eq!(*reports.borrow(), vec![expected]);
    }

    #[test]
    fn unreadable_fonts_are_reported_as_failed() {
        let fonts = controller(None, immediate_spawner());
        let (listener, reports) = recorder();
        fonts.start(listener);
        assert_eq!(*fonts.catalog(), FontCatalogState::Failed);
        assert_eq!(*reports.borrow(), vec![FontCatalogState::Failed]);
    }

    #[test]
    fn only_the_first_start_scans() {
        let pending = Rc::new(RefCell::new(Vec::new()));
        let queue = Rc::clone(&pending);
        let spawn: LocalSpawner = Rc::new(move |future| queue.borrow_mut().push(future));
        let fonts = controller(Some(&["Monaco"]), spawn);
        let (first, reports) = recorder();
        fonts.start(first);
        let (second, _) = recorder();
        fonts.start(second);
        assert_eq!(pending.borrow().len(), 1);
        assert!(reports.borrow().is_empty());
        let future = pending.borrow_mut().pop().unwrap();
        immediate_spawner()(future);
        assert_eq!(reports.borrow().len(), 1);
    }

    #[test]
    fn a_stopped_worker_is_reported_as_failed() {
        // A finished worker drops new jobs, so they resolve to None.
        let worker = RepositoryWorker::spawn_pool("font-test", 1).unwrap();
        worker.finish();
        let fonts = FontController::new(
            ListFonts::new(Arc::new(FakeCatalog(Some(vec![])))),
            Rc::new(worker),
            immediate_spawner(),
        );
        let (listener, reports) = recorder();
        fonts.start(listener);
        assert_eq!(*reports.borrow(), vec![FontCatalogState::Failed]);
    }
}
