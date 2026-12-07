//! View model for the settings dialog.

use cherry_git_domain::AiAgent;

/// Color theme choice offered in the settings dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeChoice {
    /// Follow the operating system's light/dark appearance.
    #[default]
    System,
    /// Always use the light theme.
    Light,
    /// Always use the dark theme.
    Dark,
}

/// Interface language choice offered in the settings dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LanguageChoice {
    /// English (United States).
    #[default]
    EnglishUs,
    /// Spanish.
    Spanish,
    /// Chinese (Simplified).
    ChineseSimplified,
    /// Hindi.
    Hindi,
    /// Russian.
    Russian,
    /// Hebrew (right to left).
    Hebrew,
}

/// Startup choice offered in the settings dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StartupChoice {
    /// Show the Welcome screen.
    #[default]
    WelcomeScreen,
    /// Reopen the most recently used repository.
    LatestRepository,
}

/// AI agent choice offered in the settings dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentChoice {
    /// No agent: agent work is off.
    #[default]
    None,
    /// Claude Code.
    Claude,
    /// Codex CLI.
    Codex,
    /// Gemini CLI.
    Gemini,
    /// GitHub Copilot CLI.
    Copilot,
    /// OpenCode.
    OpenCode,
    /// Qwen Code.
    Qwen,
    /// Amp.
    Amp,
    /// Crush.
    Crush,
    /// Hermes Agent.
    Hermes,
    /// Kimi CLI.
    Kimi,
    /// Cline CLI.
    Cline,
}

/// Which AI agents can be picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentAvailability {
    /// The installed agents are still being looked for; none can be picked
    /// yet.
    pub loading: bool,
    /// Whether each agent is installed, in the order of
    /// [`AiAgent::ALL`].
    pub installed: [bool; AiAgent::ALL.len()],
}

impl Default for AgentAvailability {
    /// Not yet known.
    fn default() -> Self {
        Self {
            loading: true,
            installed: [false; AiAgent::ALL.len()],
        }
    }
}

/// Repository file access choice for terminal AI assist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RepoAccessChoice {
    /// Ask the first time the agent needs to read files.
    #[default]
    Ask,
    AlwaysRead,
    Never,
}

/// Terminal AI section of the settings dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TerminalAssistChoices {
    /// Assist is on.
    pub enabled: bool,
    /// The trigger character.
    pub trigger: char,
    pub repo_access: RepoAccessChoice,
    /// Secrets are masked in terminal output sent to the agent.
    pub redact_secrets: bool,
}

impl Default for TerminalAssistChoices {
    fn default() -> Self {
        Self {
            enabled: true,
            trigger: '#',
            repo_access: RepoAccessChoice::Ask,
            redact_secrets: true,
        }
    }
}

/// The Font section of the settings dialog. Item 0 of the font list is the
/// platform default; the installed families follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontChoices {
    /// The installed fonts are still being read (only the default is
    /// listed, and the list cannot be opened).
    pub loading: bool,
    /// The installed fonts could not be read (only the default is listed).
    pub failed: bool,
    /// Index of the selected item in the font list.
    pub selected: usize,
}

impl Default for FontChoices {
    fn default() -> Self {
        Self {
            loading: true,
            failed: false,
            selected: 0,
        }
    }
}

/// A category (page) of the settings dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsCategory {
    /// General settings.
    #[default]
    General,
    /// The recent repositories (pinning, ordering, removing).
    History,
}

/// What the settings dialog should display. Presentation state only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SettingsViewModel {
    /// Whether the dialog is shown.
    pub open: bool,
    /// Category the dialog opens on.
    pub category: SettingsCategory,
    /// Selected color theme.
    pub theme: ThemeChoice,
    /// Selected interface language.
    pub language: LanguageChoice,
    /// Selected startup view.
    pub startup: StartupChoice,
    /// How the sidebar lists local branches.
    pub branch_layout: cherry_git_domain::BranchLayout,
    /// Font section.
    pub font: FontChoices,
    /// Whether authors' photos are looked up and shown.
    pub author_photos: bool,
    /// Whether the sidebar offers the Readme screen.
    pub show_readme: bool,
    /// Whether the sidebar offers the Dashboard screen.
    pub show_dashboard: bool,
    /// Whether the sidebar offers the Files entry.
    pub show_files: bool,
    /// Whether the idle train drives up the commit graph.
    pub idle_train: bool,
    /// Whether committing with nothing staged stages every change first.
    pub auto_stage: bool,
    /// Whether switching repositories keeps their terminal sessions.
    pub keep_terminal_sessions: bool,
    /// Whether agent tabs show desktop notifications.
    pub agent_notifications: bool,
    /// Whether update checks also offer prerelease (beta) versions.
    pub beta_updates: bool,
    /// Whether the status bar shows the repository (git directory) size.
    pub show_repository_size: bool,
    /// Whether the status bar shows the working directory size.
    pub show_directory_size: bool,
    /// Selected AI agent.
    pub agent: AgentChoice,
    /// Which AI agents are installed.
    pub agents: AgentAvailability,
    /// Terminal AI section.
    pub assist: TerminalAssistChoices,
}
