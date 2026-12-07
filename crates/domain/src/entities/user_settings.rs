//! The [`UserSettings`] entity.

use crate::value_objects::ai_agent::AiAgent;
use crate::value_objects::auto_fetch_interval::AutoFetchInterval;
use crate::value_objects::branch_layout::BranchLayout;
use crate::value_objects::diff_view::DiffViewPreference;
use crate::value_objects::file_history_view::FileHistoryPreference;
use crate::value_objects::font_preference::FontPreference;
use crate::value_objects::language::Language;
use crate::value_objects::panel_sizes::PanelSizes;
use crate::value_objects::startup_view::StartupView;
use crate::value_objects::terminal_assist::TerminalAssistSettings;
use crate::value_objects::theme_preference::ThemePreference;

/// Per-user preferences that persist between application sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserSettings {
    /// Preferred color theme.
    pub theme: ThemePreference,
    /// Language the user interface is displayed in.
    pub language: Language,
    /// What to show when the application starts.
    pub startup: StartupView,
    /// Whether commit authors' profile photos are looked up online (by
    /// email address) and shown instead of initials.
    pub author_photos: bool,
    /// Whether the status bar shows the size of the repository's git
    /// directory (and measures it).
    pub status_repository_size: bool,
    /// Whether the status bar shows the size of the whole working
    /// directory (and measures it).
    pub status_directory_size: bool,
    /// AI agent used for background work on repositories; `None` until the
    /// user picks one (agent work is then off).
    pub ai_agent: Option<AiAgent>,
    /// Terminal AI assist preferences.
    pub terminal_assist: TerminalAssistSettings,
    /// Whether the agent chat runs the commands the agent proposes without
    /// asking (destructive ones still ask) and lets it continue with their
    /// results.
    pub agent_auto_run: bool,
    /// Whether switching repositories keeps the terminal sessions of the
    /// repository left running, to restore them when it opens again (for
    /// the app's run only).
    pub keep_terminal_sessions: bool,
    /// Whether a desktop notification says when an AI agent in a terminal
    /// tab finishes or needs the user (while they are not looking at it).
    pub agent_notifications: bool,
    /// Font the user interface is displayed in.
    pub font: FontPreference,
    /// How the sidebar lists local branches.
    pub branch_layout: BranchLayout,
    /// Whether the sidebar offers the Dashboard screen.
    pub show_dashboard: bool,
    /// Whether the sidebar offers the Readme screen when the open
    /// repository has a README.
    pub show_readme: bool,
    /// Whether the sidebar offers the Files entry (the file tree).
    pub show_files: bool,
    /// Whether a little steam train drives up the commit graph when the
    /// app sits idle in view.
    pub idle_train: bool,
    /// Whether the open repository fetches from its remotes on its own:
    /// every [`Self::auto_fetch_interval`] and when the window is focused.
    pub auto_fetch: bool,
    /// Time between automatic fetches.
    pub auto_fetch_interval: AutoFetchInterval,
    /// Whether committing with nothing staged first stages every change.
    /// When something is staged, only that is committed.
    pub auto_stage: bool,
    /// Whether update checks also offer prerelease (beta) versions.
    pub beta_updates: bool,
    /// Sizes the user dragged the main window's panels to.
    pub panel_sizes: PanelSizes,
    /// How diff panes show changes: only the changed parts or the whole
    /// file, in one column or side by side.
    pub diff_view: DiffViewPreference,
    /// What the file history screen shows for a commit, and how far back
    /// its timeline reaches.
    pub file_history: FileHistoryPreference,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            theme: ThemePreference::default(),
            language: Language::default(),
            startup: StartupView::default(),
            author_photos: true,
            status_repository_size: true,
            status_directory_size: true,
            ai_agent: None,
            terminal_assist: TerminalAssistSettings::default(),
            agent_auto_run: true,
            keep_terminal_sessions: true,
            agent_notifications: true,
            font: FontPreference::Default,
            branch_layout: BranchLayout::default(),
            show_dashboard: true,
            show_readme: true,
            show_files: true,
            idle_train: true,
            auto_fetch: true,
            auto_fetch_interval: AutoFetchInterval::default(),
            auto_stage: false,
            beta_updates: false,
            panel_sizes: PanelSizes::default(),
            diff_view: DiffViewPreference::default(),
            file_history: FileHistoryPreference::default(),
        }
    }
}

impl UserSettings {
    /// Returns a copy of these settings with `theme` as the theme preference.
    #[must_use]
    pub fn with_theme(mut self, theme: ThemePreference) -> Self {
        self.theme = theme;
        self
    }

    /// Returns a copy of these settings with `language` as the UI language.
    #[must_use]
    pub fn with_language(mut self, language: Language) -> Self {
        self.language = language;
        self
    }

    /// Returns a copy of these settings with `startup` as the startup view.
    #[must_use]
    pub fn with_startup_view(mut self, startup: StartupView) -> Self {
        self.startup = startup;
        self
    }

    /// Returns a copy of these settings with author photos turned on or off.
    #[must_use]
    pub fn with_author_photos(mut self, enabled: bool) -> Self {
        self.author_photos = enabled;
        self
    }

    /// Returns a copy of these settings with the status bar's repository
    /// size shown or hidden.
    #[must_use]
    pub fn with_status_repository_size(mut self, shown: bool) -> Self {
        self.status_repository_size = shown;
        self
    }

    /// Returns a copy of these settings with the status bar's directory
    /// size shown or hidden.
    #[must_use]
    pub fn with_status_directory_size(mut self, shown: bool) -> Self {
        self.status_directory_size = shown;
        self
    }

    /// Returns a copy of these settings with `agent` as the AI agent
    /// (`None` turns agent work off).
    #[must_use]
    pub fn with_ai_agent(mut self, agent: Option<AiAgent>) -> Self {
        self.ai_agent = agent;
        self
    }

    /// Returns a copy of these settings with `assist` as the terminal AI
    /// assist preferences.
    #[must_use]
    pub fn with_terminal_assist(mut self, assist: TerminalAssistSettings) -> Self {
        self.terminal_assist = assist;
        self
    }

    /// Returns a copy of these settings with the agent chat's automatic
    /// command runs turned on or off.
    #[must_use]
    pub fn with_agent_auto_run(mut self, enabled: bool) -> Self {
        self.agent_auto_run = enabled;
        self
    }

    /// Returns a copy of these settings with `font` as the interface font.
    #[must_use]
    pub fn with_font(mut self, font: FontPreference) -> Self {
        self.font = font;
        self
    }

    /// Returns a copy of these settings with `layout` as the sidebar's
    /// branch layout.
    #[must_use]
    pub fn with_branch_layout(mut self, layout: BranchLayout) -> Self {
        self.branch_layout = layout;
        self
    }

    /// Returns a copy of these settings with `diff_view` as how diff panes
    /// show changes.
    #[must_use]
    pub fn with_diff_view(mut self, diff_view: DiffViewPreference) -> Self {
        self.diff_view = diff_view;
        self
    }

    /// Returns a copy of these settings with the sidebar's Readme entry
    /// shown or hidden.
    #[must_use]
    pub fn with_show_readme(mut self, shown: bool) -> Self {
        self.show_readme = shown;
        self
    }

    /// Returns a copy of these settings with the sidebar's Dashboard entry
    /// shown or hidden.
    #[must_use]
    pub fn with_show_dashboard(mut self, shown: bool) -> Self {
        self.show_dashboard = shown;
        self
    }

    /// Returns a copy of these settings with the sidebar's Files entry
    /// shown or hidden.
    #[must_use]
    pub fn with_show_files(mut self, shown: bool) -> Self {
        self.show_files = shown;
        self
    }

    /// Returns a copy of these settings with `preference` as the file
    /// history screen's choices.
    #[must_use]
    pub fn with_file_history(mut self, preference: FileHistoryPreference) -> Self {
        self.file_history = preference;
        self
    }

    /// Returns a copy of these settings with the idle train on or off.
    #[must_use]
    pub fn with_idle_train(mut self, enabled: bool) -> Self {
        self.idle_train = enabled;
        self
    }

    /// Returns a copy of these settings with keeping terminal sessions
    /// across repository switches on or off.
    #[must_use]
    pub fn with_keep_terminal_sessions(mut self, enabled: bool) -> Self {
        self.keep_terminal_sessions = enabled;
        self
    }

    /// Returns a copy of these settings with agent notifications on or off.
    #[must_use]
    pub fn with_agent_notifications(mut self, enabled: bool) -> Self {
        self.agent_notifications = enabled;
        self
    }

    /// Returns a copy of these settings with auto staging on or off.
    #[must_use]
    pub fn with_auto_stage(mut self, enabled: bool) -> Self {
        self.auto_stage = enabled;
        self
    }

    /// Returns a copy of these settings with beta updates on or off.
    #[must_use]
    pub fn with_beta_updates(mut self, enabled: bool) -> Self {
        self.beta_updates = enabled;
        self
    }

    /// Returns a copy of these settings with automatic fetching on or off.
    #[must_use]
    pub fn with_auto_fetch(mut self, enabled: bool) -> Self {
        self.auto_fetch = enabled;
        self
    }

    /// Returns a copy of these settings with `interval` between automatic
    /// fetches.
    #[must_use]
    pub fn with_auto_fetch_interval(mut self, interval: AutoFetchInterval) -> Self {
        self.auto_fetch_interval = interval;
        self
    }

    /// Returns a copy of these settings with `sizes` as the panel sizes.
    #[must_use]
    pub fn with_panel_sizes(mut self, sizes: PanelSizes) -> Self {
        self.panel_sizes = sizes;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_follow_the_system_theme() {
        assert_eq!(UserSettings::default().theme, ThemePreference::System);
    }

    #[test]
    fn default_settings_use_english_us() {
        assert_eq!(UserSettings::default().language, Language::EnglishUs);
    }

    #[test]
    fn default_settings_start_on_the_welcome_screen() {
        assert_eq!(UserSettings::default().startup, StartupView::WelcomeScreen);
    }

    #[test]
    fn default_settings_fetch_automatically_every_minute() {
        let settings = UserSettings::default();
        assert!(settings.auto_fetch);
        assert_eq!(settings.auto_fetch_interval, AutoFetchInterval::OneMinute);
    }

    #[test]
    fn auto_fetch_builders_replace_only_their_choice() {
        let settings = UserSettings::default()
            .with_idle_train(false)
            .with_auto_fetch(false)
            .with_auto_fetch_interval(AutoFetchInterval::FifteenMinutes);
        assert!(!settings.auto_fetch);
        assert_eq!(
            settings.auto_fetch_interval,
            AutoFetchInterval::FifteenMinutes
        );
        assert!(!settings.idle_train);
    }

    #[test]
    fn with_panel_sizes_replaces_only_the_panel_sizes() {
        let sizes = PanelSizes {
            sidebar_width: Some(300),
            ..PanelSizes::default()
        };
        let settings = UserSettings::default()
            .with_auto_stage(true)
            .with_panel_sizes(sizes);
        assert_eq!(settings.panel_sizes, sizes);
        assert!(settings.auto_stage);
        assert_eq!(UserSettings::default().panel_sizes, PanelSizes::default());
    }

    #[test]
    fn default_settings_show_author_photos() {
        assert!(UserSettings::default().author_photos);
    }

    #[test]
    fn with_author_photos_replaces_only_the_author_photos_choice() {
        let settings = UserSettings::default()
            .with_theme(ThemePreference::Dark)
            .with_author_photos(false);
        assert!(!settings.author_photos);
        assert_eq!(settings.theme, ThemePreference::Dark);
    }

    #[test]
    fn default_settings_show_both_status_bar_sizes() {
        let settings = UserSettings::default();
        assert!(settings.status_repository_size);
        assert!(settings.status_directory_size);
    }

    #[test]
    fn status_bar_size_choices_are_independent() {
        let settings = UserSettings::default().with_status_repository_size(false);
        assert!(!settings.status_repository_size);
        assert!(settings.status_directory_size);
        let settings = settings
            .with_status_directory_size(false)
            .with_status_repository_size(true);
        assert!(settings.status_repository_size);
        assert!(!settings.status_directory_size);
        assert!(settings.author_photos);
    }

    #[test]
    fn readme_entry_is_shown_by_default_and_can_be_hidden() {
        assert!(UserSettings::default().show_readme);
        let settings = UserSettings::default()
            .with_author_photos(false)
            .with_show_readme(false);
        assert!(!settings.show_readme);
        assert!(!settings.author_photos);
        assert!(settings.with_show_readme(true).show_readme);
    }

    #[test]
    fn dashboard_and_files_entries_are_shown_by_default_and_can_be_hidden() {
        let defaults = UserSettings::default();
        assert!(defaults.show_dashboard);
        assert!(defaults.show_files);
        let settings = defaults.with_show_dashboard(false).with_show_files(false);
        assert!(!settings.show_dashboard);
        assert!(!settings.show_files);
        assert!(settings.show_readme);
        let settings = settings.with_show_dashboard(true);
        assert!(settings.show_dashboard);
        assert!(!settings.show_files);
        assert!(settings.with_show_files(true).show_files);
    }

    #[test]
    fn beta_updates_are_off_by_default_and_can_be_turned_on() {
        assert!(!UserSettings::default().beta_updates);
        let settings = UserSettings::default().with_beta_updates(true);
        assert!(settings.beta_updates);
        assert!(!settings.with_beta_updates(false).beta_updates);
    }

    #[test]
    fn auto_stage_is_off_by_default_and_can_be_turned_on() {
        assert!(!UserSettings::default().auto_stage);
        let settings = UserSettings::default().with_auto_stage(true);
        assert!(settings.auto_stage);
        assert!(!settings.with_auto_stage(false).auto_stage);
    }

    #[test]
    fn idle_train_is_on_by_default_and_can_be_turned_off() {
        assert!(UserSettings::default().idle_train);
        let settings = UserSettings::default().with_idle_train(false);
        assert!(!settings.idle_train);
        assert!(settings.show_readme);
        assert!(settings.with_idle_train(true).idle_train);
    }

    #[test]
    fn agent_notifications_are_on_by_default_and_can_be_turned_off() {
        assert!(UserSettings::default().agent_notifications);
        let settings = UserSettings::default().with_agent_notifications(false);
        assert!(!settings.agent_notifications);
        assert!(settings.keep_terminal_sessions);
        assert!(settings.with_agent_notifications(true).agent_notifications);
    }

    #[test]
    fn keep_terminal_sessions_is_on_by_default_and_can_be_turned_off() {
        assert!(UserSettings::default().keep_terminal_sessions);
        let settings = UserSettings::default().with_keep_terminal_sessions(false);
        assert!(!settings.keep_terminal_sessions);
        assert!(settings.idle_train);
        assert!(
            settings
                .with_keep_terminal_sessions(true)
                .keep_terminal_sessions
        );
    }

    #[test]
    fn default_settings_have_no_ai_agent() {
        assert_eq!(UserSettings::default().ai_agent, None);
    }

    #[test]
    fn with_ai_agent_replaces_only_the_ai_agent() {
        let settings = UserSettings::default()
            .with_language(Language::Hindi)
            .with_ai_agent(Some(AiAgent::Codex));
        assert_eq!(settings.ai_agent, Some(AiAgent::Codex));
        assert_eq!(settings.language, Language::Hindi);
        assert_eq!(settings.with_ai_agent(None).ai_agent, None);
    }

    #[test]
    fn agent_auto_run_is_on_by_default_and_can_be_turned_off() {
        assert!(UserSettings::default().agent_auto_run);
        let settings = UserSettings::default().with_agent_auto_run(false);
        assert!(!settings.agent_auto_run);
        assert_eq!(settings.terminal_assist, TerminalAssistSettings::default());
    }

    #[test]
    fn with_terminal_assist_replaces_only_the_assist_settings() {
        use crate::value_objects::terminal_assist::RepoAccess;
        let assist = TerminalAssistSettings {
            enabled: false,
            repo_access: RepoAccess::Never,
            ..TerminalAssistSettings::default()
        };
        let settings = UserSettings::default()
            .with_ai_agent(Some(AiAgent::Claude))
            .with_terminal_assist(assist);
        assert_eq!(settings.terminal_assist, assist);
        assert_eq!(settings.ai_agent, Some(AiAgent::Claude));
        assert_eq!(
            UserSettings::default().terminal_assist,
            TerminalAssistSettings::default()
        );
    }

    #[test]
    fn with_theme_replaces_the_theme() {
        let settings = UserSettings::default().with_theme(ThemePreference::Dark);
        assert_eq!(settings.theme, ThemePreference::Dark);
    }

    #[test]
    fn with_language_replaces_only_the_language() {
        let settings = UserSettings::default()
            .with_theme(ThemePreference::Light)
            .with_language(Language::Hebrew);
        assert_eq!(settings.language, Language::Hebrew);
        assert_eq!(settings.theme, ThemePreference::Light);
    }

    #[test]
    fn with_startup_view_replaces_only_the_startup_view() {
        let settings = UserSettings::default()
            .with_language(Language::Russian)
            .with_startup_view(StartupView::LatestRepository);
        assert_eq!(settings.startup, StartupView::LatestRepository);
        assert_eq!(settings.language, Language::Russian);
    }

    #[test]
    fn default_settings_use_the_default_font() {
        assert_eq!(UserSettings::default().font, FontPreference::Default);
    }

    #[test]
    fn with_font_replaces_only_the_font() {
        use crate::value_objects::font_preference::FontFamilyName;
        let font = FontPreference::Family(FontFamilyName::parse("Fira Code").unwrap());
        let settings = UserSettings::default()
            .with_theme(ThemePreference::Dark)
            .with_font(font.clone());
        assert_eq!(settings.font, font);
        assert_eq!(settings.theme, ThemePreference::Dark);
    }

    #[test]
    fn default_settings_list_branches_flat() {
        assert_eq!(UserSettings::default().branch_layout, BranchLayout::Flat);
    }

    #[test]
    fn with_branch_layout_replaces_only_the_branch_layout() {
        let settings = UserSettings::default()
            .with_theme(ThemePreference::Dark)
            .with_branch_layout(BranchLayout::Folders);
        assert_eq!(settings.branch_layout, BranchLayout::Folders);
        assert_eq!(settings.theme, ThemePreference::Dark);
    }

    #[test]
    fn with_diff_view_replaces_only_the_diff_view() {
        use crate::value_objects::diff_view::{DiffContext, DiffLayout};
        let preference = DiffViewPreference {
            context: DiffContext::FullFile,
            layout: DiffLayout::SideBySide,
        };
        let settings = UserSettings::default()
            .with_theme(ThemePreference::Dark)
            .with_diff_view(preference);
        assert_eq!(settings.diff_view, preference);
        assert_eq!(settings.theme, ThemePreference::Dark);
        assert_eq!(
            UserSettings::default().diff_view,
            DiffViewPreference::default()
        );
    }
}
