//! Looks for the installed AI agents in the background.
//!
//! Thread ownership: [`AgentDetection`] lives on the UI thread; detection
//! (which may start the user's login shell) runs on a dedicated worker
//! thread so it never delays repository work, and its result is delivered
//! on the UI thread by a future run with the injected local spawner.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;

use cherry_git_application::DetectInstalledAgents;
use cherry_git_domain::AiAgent;

use crate::repository_controller::LocalSpawner;
use crate::repository_worker::RepositoryWorker;

/// Called on the UI thread with the installed agents.
pub(crate) type DetectedListener = Box<dyn Fn(&BTreeSet<AiAgent>)>;

/// UI-thread handle for agent detection; see the module documentation.
pub(crate) struct AgentDetection {
    detect: DetectInstalledAgents,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    /// A detection is in progress; further requests are ignored until it
    /// ends.
    running: Cell<bool>,
    on_detected: DetectedListener,
}

impl AgentDetection {
    pub(crate) fn new(
        detect: DetectInstalledAgents,
        worker: Rc<RepositoryWorker>,
        spawn: LocalSpawner,
        on_detected: DetectedListener,
    ) -> Rc<Self> {
        Rc::new(Self {
            detect,
            worker,
            spawn,
            running: Cell::new(false),
            on_detected,
        })
    }

    /// Looks for the installed agents in the background and reports them to
    /// the listener. Does nothing while a detection is already running.
    pub(crate) fn refresh(self: &Rc<Self>) {
        if self.running.replace(true) {
            return;
        }
        let detect = self.detect.clone();
        let result = self.worker.run(move || detect.execute());
        let this = Rc::clone(self);
        (self.spawn)(Box::pin(async move {
            let result = result.await;
            this.running.set(false);
            match result {
                Some(installed) => (this.on_detected)(&installed),
                None => tracing::warn!("AI agent detection did not run"),
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::sync::Arc;

    use cherry_git_application::AgentDetector;

    use super::*;
    use crate::repository_controller::tests::immediate_spawner;

    struct FixedDetector(BTreeSet<AiAgent>);

    impl AgentDetector for FixedDetector {
        fn installed_agents(&self) -> BTreeSet<AiAgent> {
            self.0.clone()
        }
    }

    /// Every report the listener received, oldest first.
    type Reports = Rc<RefCell<Vec<BTreeSet<AiAgent>>>>;

    fn detection(installed: &[AiAgent], spawn: LocalSpawner) -> (Rc<AgentDetection>, Reports) {
        let reports = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&reports);
        let detection = AgentDetection::new(
            DetectInstalledAgents::new(Arc::new(FixedDetector(
                installed.iter().copied().collect(),
            ))),
            Rc::new(RepositoryWorker::inline()),
            spawn,
            Box::new(move |installed| sink.borrow_mut().push(installed.clone())),
        );
        (detection, reports)
    }

    #[test]
    fn reports_the_installed_agents_each_time() {
        let (detection, reports) = detection(&[AiAgent::Claude], immediate_spawner());
        detection.refresh();
        detection.refresh();
        assert_eq!(
            *reports.borrow(),
            vec![BTreeSet::from([AiAgent::Claude]); 2]
        );
    }

    #[test]
    fn requests_while_running_are_ignored() {
        // Keeps the futures instead of running them.
        let pending = Rc::new(RefCell::new(Vec::new()));
        let queue = Rc::clone(&pending);
        let spawn: LocalSpawner = Rc::new(move |future| queue.borrow_mut().push(future));
        let (detection, reports) = detection(&[AiAgent::Qwen], spawn);
        detection.refresh();
        detection.refresh();
        assert_eq!(pending.borrow().len(), 1);
        assert!(reports.borrow().is_empty());

        let future = pending.borrow_mut().pop().unwrap();
        immediate_spawner()(future);
        assert_eq!(*reports.borrow(), vec![BTreeSet::from([AiAgent::Qwen])]);
        detection.refresh();
        assert_eq!(pending.borrow().len(), 1, "a new detection starts");
    }
}
