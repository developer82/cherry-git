//! Detects installed AI agents by looking for their command-line programs.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::PathBuf;

use cherry_git_application::{AgentDetector, AgentLaunch};
use cherry_git_domain::AiAgent;

use crate::platform;

mod assistant;
pub mod reports;
mod stream;

pub use assistant::CliTerminalAssistant;
pub use reports::{AgentReportEnvironment, AgentReportServer};

/// How to start an agent interactively in a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InteractiveAgent {
    /// The agent's program.
    pub program: PathBuf,
    /// Its arguments.
    pub arguments: Vec<String>,
    /// Environment variables to add.
    pub variables: Vec<(&'static str, OsString)>,
}

/// How to start `launch.agent` interactively, searching `directories` for
/// its program; it reports progress through `reports` when given. `None`
/// when the agent is not installed.
pub(crate) fn interactive_agent(
    launch: &AgentLaunch,
    directories: &[PathBuf],
    reports: Option<&AgentReportEnvironment>,
) -> Option<InteractiveAgent> {
    let program = platform::find_executable(directories, program_name(launch.agent))?;
    let mut arguments: Vec<String> = Vec::new();
    if launch.resume
        && let Some(resume) = launch.agent.resume_arguments()
    {
        arguments.extend(resume.iter().map(|argument| (*argument).to_owned()));
    }
    let mut variables = Vec::new();
    if let Some(reports) = reports {
        arguments.extend(reports.hook_arguments(launch.agent));
        variables.extend(reports.variables(launch.report_id));
    }
    // Agents built on Node.js need `node` on the PATH, which apps started
    // from the desktop do not have.
    if let Ok(path) = std::env::join_paths(directories) {
        variables.push(("PATH", path));
    }
    Some(InteractiveAgent {
        program,
        arguments,
        variables,
    })
}

/// Name of the command-line program each agent installs.
#[must_use]
pub fn program_name(agent: AiAgent) -> &'static str {
    match agent {
        AiAgent::Claude => "claude",
        AiAgent::Codex => "codex",
        AiAgent::Gemini => "gemini",
        AiAgent::Copilot => "copilot",
        AiAgent::OpenCode => "opencode",
        AiAgent::Qwen => "qwen",
        AiAgent::Amp => "amp",
        AiAgent::Crush => "crush",
        AiAgent::Hermes => "hermes",
        AiAgent::Kimi => "kimi",
        AiAgent::Cline => "cline",
    }
}

/// Where [`CliAgentDetector`] looks for programs.
#[derive(Debug, Clone)]
enum SearchDirectories {
    /// [`platform::program_search_directories`], read on each detection.
    System,
    /// A fixed list (tests).
    Fixed(Vec<PathBuf>),
}

/// Finds installed agents by searching for their programs (see
/// [`program_name`]) in the user's program directories.
#[derive(Debug, Clone)]
pub struct CliAgentDetector {
    directories: SearchDirectories,
}

impl Default for CliAgentDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl CliAgentDetector {
    /// Searches the `PATH`, the login shell's `PATH`, and common install
    /// directories (see [`platform::program_search_directories`]).
    #[must_use]
    pub fn new() -> Self {
        Self {
            directories: SearchDirectories::System,
        }
    }

    /// Searches only `directories`.
    #[must_use]
    pub fn with_directories(directories: Vec<PathBuf>) -> Self {
        Self {
            directories: SearchDirectories::Fixed(directories),
        }
    }
}

impl AgentDetector for CliAgentDetector {
    fn installed_agents(&self) -> BTreeSet<AiAgent> {
        let directories = match &self.directories {
            SearchDirectories::System => platform::program_search_directories(),
            SearchDirectories::Fixed(directories) => directories.clone(),
        };
        let installed: BTreeSet<AiAgent> = AiAgent::ALL
            .into_iter()
            .filter(|agent| platform::find_executable(&directories, program_name(*agent)).is_some())
            .collect();
        tracing::debug!(?installed, "detected AI agents");
        installed
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// Installs an empty, executable program called `name` in `directory`.
    fn install(directory: &Path, name: &str) {
        let file_name = if cfg!(windows) {
            format!("{name}.cmd")
        } else {
            name.to_owned()
        };
        let path = directory.join(file_name);
        std::fs::write(&path, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }

    fn agent_launch(agent: AiAgent, resume: bool) -> AgentLaunch {
        AgentLaunch {
            agent,
            resume,
            report_id: 9,
        }
    }

    #[test]
    fn interactive_agents_run_their_program_with_the_search_path() {
        let directory = tempfile::tempdir().unwrap();
        install(directory.path(), "gemini");
        let directories = vec![directory.path().to_owned()];
        let agent =
            interactive_agent(&agent_launch(AiAgent::Gemini, true), &directories, None).unwrap();
        assert!(agent.program.starts_with(directory.path()));
        // Gemini cannot resume.
        assert!(agent.arguments.is_empty());
        assert_eq!(
            agent.variables,
            vec![("PATH", std::env::join_paths(&directories).unwrap())]
        );
        assert_eq!(
            interactive_agent(&agent_launch(AiAgent::Claude, false), &directories, None),
            None
        );
    }

    #[test]
    fn interactive_agents_resume_and_report_when_asked() {
        let directory = tempfile::tempdir().unwrap();
        install(directory.path(), "claude");
        let directories = vec![directory.path().to_owned()];
        let reports = AgentReportEnvironment {
            program: PathBuf::from("/cherry"),
            endpoint: "127.0.0.1:1".to_owned(),
            token: "t".to_owned(),
        };
        let agent = interactive_agent(
            &agent_launch(AiAgent::Claude, true),
            &directories,
            Some(&reports),
        )
        .unwrap();
        assert_eq!(agent.arguments[0], "--continue");
        assert_eq!(agent.arguments[1], "--settings");
        assert_eq!(agent.arguments.len(), 3);
        assert!(
            agent
                .variables
                .contains(&(reports::SESSION_VARIABLE, OsString::from("9")))
        );
        let fresh = interactive_agent(
            &agent_launch(AiAgent::Claude, false),
            &directories,
            Some(&reports),
        )
        .unwrap();
        assert_eq!(fresh.arguments[0], "--settings");
    }

    #[test]
    fn every_agent_has_a_distinct_program() {
        let names: BTreeSet<_> = AiAgent::ALL.into_iter().map(program_name).collect();
        assert_eq!(names.len(), AiAgent::ALL.len());
        assert_eq!(program_name(AiAgent::Claude), "claude");
        assert_eq!(program_name(AiAgent::OpenCode), "opencode");
    }

    #[test]
    fn finds_agents_installed_in_any_directory() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        install(first.path(), "claude");
        install(second.path(), "gemini");
        install(second.path(), "not-an-agent");
        let detector =
            CliAgentDetector::with_directories(vec![first.path().into(), second.path().into()]);
        assert_eq!(
            detector.installed_agents(),
            [AiAgent::Claude, AiAgent::Gemini].into()
        );
    }

    #[test]
    fn nothing_is_installed_in_empty_or_missing_directories() {
        let empty = tempfile::tempdir().unwrap();
        let detector = CliAgentDetector::with_directories(vec![
            empty.path().into(),
            empty.path().join("missing"),
        ]);
        assert!(detector.installed_agents().is_empty());
        assert!(
            CliAgentDetector::with_directories(Vec::new())
                .installed_agents()
                .is_empty()
        );
    }

    #[cfg(unix)]
    #[test]
    fn files_that_cannot_be_run_do_not_count() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("codex"), b"").unwrap();
        std::fs::create_dir(dir.path().join("qwen")).unwrap();
        let detector = CliAgentDetector::with_directories(vec![dir.path().into()]);
        assert!(detector.installed_agents().is_empty());
    }

    #[test]
    fn system_detection_runs() {
        // Which agents exist depends on the machine; detection must simply
        // complete and report only supported agents.
        let installed = CliAgentDetector::new().installed_agents();
        assert!(installed.iter().all(|agent| AiAgent::ALL.contains(agent)));
    }
}
