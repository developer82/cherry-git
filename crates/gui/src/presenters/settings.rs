//! Settings dialog presenter.

use std::collections::BTreeSet;

use cherry_git_domain::{
    AiAgent, AssistTrigger, Language, RepoAccess, StartupView, TerminalAssistSettings,
    ThemePreference, UserSettings,
};

use crate::view_models::{
    AgentAvailability, AgentChoice, FontChoices, LanguageChoice, RepoAccessChoice,
    SettingsCategory, SettingsViewModel, StartupChoice, TerminalAssistChoices, ThemeChoice,
};

/// Builds the (closed) settings dialog for the saved settings.
#[must_use]
pub fn settings_view_model(settings: &UserSettings) -> SettingsViewModel {
    SettingsViewModel {
        open: false,
        category: SettingsCategory::General,
        theme: theme_choice(settings.theme),
        language: language_choice(settings.language),
        startup: startup_choice(settings.startup),
        branch_layout: settings.branch_layout,
        font: FontChoices::default(),
        author_photos: settings.author_photos,
        show_readme: settings.show_readme,
        show_dashboard: settings.show_dashboard,
        show_files: settings.show_files,
        idle_train: settings.idle_train,
        auto_stage: settings.auto_stage,
        keep_terminal_sessions: settings.keep_terminal_sessions,
        agent_notifications: settings.agent_notifications,
        beta_updates: settings.beta_updates,
        show_repository_size: settings.status_repository_size,
        show_directory_size: settings.status_directory_size,
        agent: agent_choice(settings.ai_agent),
        agents: AgentAvailability::default(),
        assist: assist_choices(settings.terminal_assist),
    }
}

/// The Terminal AI section for saved assist settings.
#[must_use]
pub fn assist_choices(settings: TerminalAssistSettings) -> TerminalAssistChoices {
    TerminalAssistChoices {
        enabled: settings.enabled,
        trigger: settings.trigger.character(),
        repo_access: match settings.repo_access {
            RepoAccess::Ask => RepoAccessChoice::Ask,
            RepoAccess::AlwaysRead => RepoAccessChoice::AlwaysRead,
            RepoAccess::Never => RepoAccessChoice::Never,
        },
        redact_secrets: settings.redact_secrets,
    }
}

/// The repository access setting for a choice.
#[must_use]
pub fn repo_access_for_choice(choice: RepoAccessChoice) -> RepoAccess {
    match choice {
        RepoAccessChoice::Ask => RepoAccess::Ask,
        RepoAccessChoice::AlwaysRead => RepoAccess::AlwaysRead,
        RepoAccessChoice::Never => RepoAccess::Never,
    }
}

/// The trigger for text picked in the dialog; `None` when it is not a
/// valid trigger.
#[must_use]
pub fn trigger_for_choice(text: &str) -> Option<AssistTrigger> {
    AssistTrigger::parse(text)
}

/// AI agent choice shown for a saved agent.
#[must_use]
pub fn agent_choice(agent: Option<AiAgent>) -> AgentChoice {
    match agent {
        None => AgentChoice::None,
        Some(AiAgent::Claude) => AgentChoice::Claude,
        Some(AiAgent::Codex) => AgentChoice::Codex,
        Some(AiAgent::Gemini) => AgentChoice::Gemini,
        Some(AiAgent::Copilot) => AgentChoice::Copilot,
        Some(AiAgent::OpenCode) => AgentChoice::OpenCode,
        Some(AiAgent::Qwen) => AgentChoice::Qwen,
        Some(AiAgent::Amp) => AgentChoice::Amp,
        Some(AiAgent::Crush) => AgentChoice::Crush,
        Some(AiAgent::Hermes) => AgentChoice::Hermes,
        Some(AiAgent::Kimi) => AgentChoice::Kimi,
        Some(AiAgent::Cline) => AgentChoice::Cline,
    }
}

/// AI agent to save after the user picks `choice`.
#[must_use]
pub fn agent_for_choice(choice: AgentChoice) -> Option<AiAgent> {
    match choice {
        AgentChoice::None => None,
        AgentChoice::Claude => Some(AiAgent::Claude),
        AgentChoice::Codex => Some(AiAgent::Codex),
        AgentChoice::Gemini => Some(AiAgent::Gemini),
        AgentChoice::Copilot => Some(AiAgent::Copilot),
        AgentChoice::OpenCode => Some(AiAgent::OpenCode),
        AgentChoice::Qwen => Some(AiAgent::Qwen),
        AgentChoice::Amp => Some(AiAgent::Amp),
        AgentChoice::Crush => Some(AiAgent::Crush),
        AgentChoice::Hermes => Some(AiAgent::Hermes),
        AgentChoice::Kimi => Some(AiAgent::Kimi),
        AgentChoice::Cline => Some(AiAgent::Cline),
    }
}

/// Availability once the `installed` agents are known.
#[must_use]
pub fn agent_availability(installed: &BTreeSet<AiAgent>) -> AgentAvailability {
    AgentAvailability {
        loading: false,
        installed: AiAgent::ALL.map(|agent| installed.contains(&agent)),
    }
}

/// Whether the agent of `choice` is installed. `None` (no agent) is always
/// available; nothing else is while the agents are still being looked for.
#[must_use]
pub fn is_agent_available(choice: AgentChoice, availability: &AgentAvailability) -> bool {
    let Some(agent) = agent_for_choice(choice) else {
        return true;
    };
    !availability.loading
        && AiAgent::ALL
            .iter()
            .zip(availability.installed)
            .any(|(candidate, installed)| *candidate == agent && installed)
}

/// Whether the dialog should warn that the selected agent is not installed
/// (known only once the agents have been looked for).
#[must_use]
pub fn is_selected_agent_missing(view_model: &SettingsViewModel) -> bool {
    !view_model.agents.loading && !is_agent_available(view_model.agent, &view_model.agents)
}

/// Startup choice shown for a saved startup view.
#[must_use]
pub fn startup_choice(startup: StartupView) -> StartupChoice {
    match startup {
        StartupView::WelcomeScreen => StartupChoice::WelcomeScreen,
        StartupView::LatestRepository => StartupChoice::LatestRepository,
    }
}

/// Startup view to save after the user picks `choice`.
#[must_use]
pub fn startup_for_choice(choice: StartupChoice) -> StartupView {
    match choice {
        StartupChoice::WelcomeScreen => StartupView::WelcomeScreen,
        StartupChoice::LatestRepository => StartupView::LatestRepository,
    }
}

/// Shows the settings dialog on its General category.
pub fn open_settings(view_model: &mut SettingsViewModel) {
    open_settings_on(view_model, SettingsCategory::General);
}

/// Shows the settings dialog on `category`.
pub fn open_settings_on(view_model: &mut SettingsViewModel, category: SettingsCategory) {
    view_model.open = true;
    view_model.category = category;
}

/// Hides the settings dialog.
pub fn close_settings(view_model: &mut SettingsViewModel) {
    view_model.open = false;
}

/// Theme choice shown for a saved preference.
#[must_use]
pub fn theme_choice(preference: ThemePreference) -> ThemeChoice {
    match preference {
        ThemePreference::System => ThemeChoice::System,
        ThemePreference::Light => ThemeChoice::Light,
        ThemePreference::Dark => ThemeChoice::Dark,
    }
}

/// Preference to save after the user picks `choice`.
#[must_use]
pub fn preference_for_choice(choice: ThemeChoice) -> ThemePreference {
    match choice {
        ThemeChoice::System => ThemePreference::System,
        ThemeChoice::Light => ThemePreference::Light,
        ThemeChoice::Dark => ThemePreference::Dark,
    }
}

/// Language choice shown for a saved language.
#[must_use]
pub fn language_choice(language: Language) -> LanguageChoice {
    match language {
        Language::EnglishUs => LanguageChoice::EnglishUs,
        Language::Spanish => LanguageChoice::Spanish,
        Language::ChineseSimplified => LanguageChoice::ChineseSimplified,
        Language::Hindi => LanguageChoice::Hindi,
        Language::Russian => LanguageChoice::Russian,
        Language::Hebrew => LanguageChoice::Hebrew,
    }
}

/// Language to apply and save after the user picks `choice`.
#[must_use]
pub fn language_for_choice(choice: LanguageChoice) -> Language {
    match choice {
        LanguageChoice::EnglishUs => Language::EnglishUs,
        LanguageChoice::Spanish => Language::Spanish,
        LanguageChoice::ChineseSimplified => Language::ChineseSimplified,
        LanguageChoice::Hindi => Language::Hindi,
        LanguageChoice::Russian => Language::Russian,
        LanguageChoice::Hebrew => Language::Hebrew,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_starts_closed_with_saved_theme() {
        let view_model = settings_view_model(
            &UserSettings::default()
                .with_theme(ThemePreference::Dark)
                .with_language(Language::Hebrew)
                .with_startup_view(StartupView::LatestRepository),
        );
        assert!(!view_model.open);
        assert_eq!(view_model.theme, ThemeChoice::Dark);
        assert_eq!(view_model.language, LanguageChoice::Hebrew);
        assert_eq!(view_model.startup, StartupChoice::LatestRepository);
        assert_eq!(
            view_model.branch_layout,
            cherry_git_domain::BranchLayout::Flat
        );
        let folders = settings_view_model(
            &UserSettings::default().with_branch_layout(cherry_git_domain::BranchLayout::Folders),
        );
        assert_eq!(
            folders.branch_layout,
            cherry_git_domain::BranchLayout::Folders
        );
        assert!(view_model.author_photos);
        assert!(view_model.show_readme);
        assert!(!settings_view_model(&UserSettings::default().with_show_readme(false)).show_readme);
        assert!(view_model.show_dashboard);
        assert!(
            !settings_view_model(&UserSettings::default().with_show_dashboard(false))
                .show_dashboard
        );
        assert!(view_model.show_files);
        assert!(!settings_view_model(&UserSettings::default().with_show_files(false)).show_files);
        assert!(view_model.idle_train);
        assert!(!settings_view_model(&UserSettings::default().with_idle_train(false)).idle_train);
        assert!(!view_model.auto_stage);
        assert!(settings_view_model(&UserSettings::default().with_auto_stage(true)).auto_stage);
        assert!(view_model.keep_terminal_sessions);
        assert!(
            !settings_view_model(&UserSettings::default().with_keep_terminal_sessions(false))
                .keep_terminal_sessions
        );
        assert!(view_model.agent_notifications);
        assert!(
            !settings_view_model(&UserSettings::default().with_agent_notifications(false))
                .agent_notifications
        );
        assert!(!view_model.beta_updates);
        assert!(settings_view_model(&UserSettings::default().with_beta_updates(true)).beta_updates);
        let off = settings_view_model(&UserSettings::default().with_author_photos(false));
        assert!(!off.author_photos);
        assert!(view_model.show_repository_size && view_model.show_directory_size);
        let hidden = settings_view_model(
            &UserSettings::default()
                .with_status_repository_size(false)
                .with_status_directory_size(false),
        );
        assert!(!hidden.show_repository_size && !hidden.show_directory_size);
    }

    #[test]
    fn dialog_starts_with_saved_agent_and_unknown_availability() {
        let view_model =
            settings_view_model(&UserSettings::default().with_ai_agent(Some(AiAgent::Gemini)));
        assert_eq!(view_model.agent, AgentChoice::Gemini);
        assert!(view_model.agents.loading);
        assert!(!is_selected_agent_missing(&view_model));
        let none = settings_view_model(&UserSettings::default());
        assert_eq!(none.agent, AgentChoice::None);
    }

    #[test]
    fn agent_choices_map_to_matching_agents_both_ways() {
        let pairs = [
            (AgentChoice::None, None),
            (AgentChoice::Claude, Some(AiAgent::Claude)),
            (AgentChoice::Codex, Some(AiAgent::Codex)),
            (AgentChoice::Gemini, Some(AiAgent::Gemini)),
            (AgentChoice::Copilot, Some(AiAgent::Copilot)),
            (AgentChoice::OpenCode, Some(AiAgent::OpenCode)),
            (AgentChoice::Qwen, Some(AiAgent::Qwen)),
            (AgentChoice::Amp, Some(AiAgent::Amp)),
            (AgentChoice::Crush, Some(AiAgent::Crush)),
            (AgentChoice::Hermes, Some(AiAgent::Hermes)),
            (AgentChoice::Kimi, Some(AiAgent::Kimi)),
            (AgentChoice::Cline, Some(AiAgent::Cline)),
        ];
        for (choice, agent) in pairs {
            assert_eq!(agent_for_choice(choice), agent);
            assert_eq!(agent_choice(agent), choice);
        }
    }

    #[test]
    fn availability_lists_installed_agents_in_display_order() {
        let availability =
            agent_availability(&[AiAgent::Codex, AiAgent::Qwen, AiAgent::Cline].into());
        assert!(!availability.loading);
        assert_eq!(
            availability.installed,
            [
                false, true, false, false, false, true, false, false, false, false, true
            ]
        );
    }

    #[test]
    fn only_installed_agents_or_none_can_be_selected() {
        let availability = agent_availability(&[AiAgent::Claude].into());
        assert!(is_agent_available(AgentChoice::None, &availability));
        assert!(is_agent_available(AgentChoice::Claude, &availability));
        assert!(!is_agent_available(AgentChoice::Codex, &availability));
        let loading = AgentAvailability::default();
        assert!(is_agent_available(AgentChoice::None, &loading));
        assert!(!is_agent_available(AgentChoice::Claude, &loading));
    }

    #[test]
    fn saved_agent_is_reported_missing_once_known_to_be_uninstalled() {
        let mut view_model =
            settings_view_model(&UserSettings::default().with_ai_agent(Some(AiAgent::Copilot)));
        view_model.agents = agent_availability(&[AiAgent::Claude].into());
        assert!(is_selected_agent_missing(&view_model));
        view_model.agents = agent_availability(&[AiAgent::Copilot].into());
        assert!(!is_selected_agent_missing(&view_model));
        view_model.agent = AgentChoice::None;
        view_model.agents = agent_availability(&BTreeSet::new());
        assert!(!is_selected_agent_missing(&view_model));
    }

    #[test]
    fn opening_on_a_category_selects_it_and_plain_opening_starts_on_general() {
        let mut view_model = settings_view_model(&UserSettings::default());
        open_settings_on(&mut view_model, SettingsCategory::History);
        assert!(view_model.open);
        assert_eq!(view_model.category, SettingsCategory::History);
        close_settings(&mut view_model);
        open_settings(&mut view_model);
        assert_eq!(view_model.category, SettingsCategory::General);
    }

    #[test]
    fn open_and_close_change_only_visibility() {
        let mut view_model = settings_view_model(
            &UserSettings::default()
                .with_theme(ThemePreference::Light)
                .with_language(Language::Hebrew),
        );
        open_settings(&mut view_model);
        assert!(view_model.open);
        assert_eq!(view_model.theme, ThemeChoice::Light);
        assert_eq!(view_model.language, LanguageChoice::Hebrew);
        close_settings(&mut view_model);
        assert!(!view_model.open);
        assert_eq!(view_model.theme, ThemeChoice::Light);
        assert_eq!(view_model.language, LanguageChoice::Hebrew);
    }

    #[test]
    fn choices_map_to_matching_preferences_both_ways() {
        let pairs = [
            (ThemeChoice::System, ThemePreference::System),
            (ThemeChoice::Light, ThemePreference::Light),
            (ThemeChoice::Dark, ThemePreference::Dark),
        ];
        for (choice, preference) in pairs {
            assert_eq!(preference_for_choice(choice), preference);
            assert_eq!(theme_choice(preference), choice);
        }
    }

    #[test]
    fn language_choices_map_to_matching_languages_both_ways() {
        let pairs = [
            (LanguageChoice::EnglishUs, Language::EnglishUs),
            (LanguageChoice::Spanish, Language::Spanish),
            (
                LanguageChoice::ChineseSimplified,
                Language::ChineseSimplified,
            ),
            (LanguageChoice::Hindi, Language::Hindi),
            (LanguageChoice::Russian, Language::Russian),
            (LanguageChoice::Hebrew, Language::Hebrew),
        ];
        for (choice, language) in pairs {
            assert_eq!(language_for_choice(choice), language);
            assert_eq!(language_choice(language), choice);
        }
    }

    #[test]
    fn startup_choices_map_to_matching_views_both_ways() {
        let pairs = [
            (StartupChoice::WelcomeScreen, StartupView::WelcomeScreen),
            (
                StartupChoice::LatestRepository,
                StartupView::LatestRepository,
            ),
        ];
        for (choice, startup) in pairs {
            assert_eq!(startup_for_choice(choice), startup);
            assert_eq!(startup_choice(startup), choice);
        }
    }

    #[test]
    fn assist_choices_follow_the_saved_settings() {
        assert_eq!(
            settings_view_model(&UserSettings::default()).assist,
            TerminalAssistChoices::default()
        );
        for (access, choice) in [
            (RepoAccess::Ask, RepoAccessChoice::Ask),
            (RepoAccess::AlwaysRead, RepoAccessChoice::AlwaysRead),
            (RepoAccess::Never, RepoAccessChoice::Never),
        ] {
            let settings = TerminalAssistSettings {
                enabled: false,
                trigger: AssistTrigger::new('?').unwrap(),
                repo_access: access,
                redact_secrets: false,
            };
            let choices = assist_choices(settings);
            assert_eq!(choices.repo_access, choice);
            assert_eq!(repo_access_for_choice(choice), access);
            assert_eq!(choices.trigger, '?');
            assert!(!choices.enabled && !choices.redact_secrets);
        }
    }

    #[test]
    fn only_valid_triggers_are_accepted() {
        assert_eq!(
            trigger_for_choice("@").map(AssistTrigger::character),
            Some('@')
        );
        assert_eq!(trigger_for_choice("a"), None);
        assert_eq!(trigger_for_choice(""), None);
    }
}
