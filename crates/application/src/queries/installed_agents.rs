//! Query listing the AI agents installed on this computer.

use std::collections::BTreeSet;
use std::sync::Arc;

use cherry_git_domain::AiAgent;

use crate::ports::agent_detector::AgentDetector;

/// Finds which AI agents are installed.
///
/// Blocks on filesystem and process I/O; run it off the UI thread.
#[derive(Clone)]
pub struct DetectInstalledAgents {
    detector: Arc<dyn AgentDetector>,
}

impl DetectInstalledAgents {
    /// Creates the query with an injected detector.
    #[must_use]
    pub fn new(detector: Arc<dyn AgentDetector>) -> Self {
        Self { detector }
    }

    /// Executes the query.
    #[must_use]
    pub fn execute(&self) -> BTreeSet<AiAgent> {
        self.detector.installed_agents()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedDetector(BTreeSet<AiAgent>);

    impl AgentDetector for FixedDetector {
        fn installed_agents(&self) -> BTreeSet<AiAgent> {
            self.0.clone()
        }
    }

    #[test]
    fn reports_the_detected_agents() {
        let installed: BTreeSet<_> = [AiAgent::Claude, AiAgent::Qwen].into();
        let query = DetectInstalledAgents::new(Arc::new(FixedDetector(installed.clone())));
        assert_eq!(query.execute(), installed);
    }

    #[test]
    fn reports_none_when_nothing_is_installed() {
        let query = DetectInstalledAgents::new(Arc::new(FixedDetector(BTreeSet::new())));
        assert!(query.execute().is_empty());
    }
}
