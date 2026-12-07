//! Settings dialog view model ⇄ Slint properties.

use std::rc::Rc;

use cherry_git_domain::BranchLayout;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::presenters::is_selected_agent_missing;
use crate::ui::{
    AgentChoice as SlintAgentChoice, BranchLayoutChoice as SlintBranchLayoutChoice, DropdownItem,
    FontTexts, LanguageChoice as SlintLanguageChoice, MainWindow,
    RepoAccessChoice as SlintRepoAccessChoice, StartupChoice as SlintStartupChoice, Theme,
    ThemeChoice as SlintThemeChoice,
};
use crate::view_models::{
    AgentChoice, LanguageChoice, RepoAccessChoice, SettingsCategory, SettingsViewModel,
    StartupChoice, ThemeChoice,
};

fn repo_access_to_slint(choice: RepoAccessChoice) -> SlintRepoAccessChoice {
    match choice {
        RepoAccessChoice::Ask => SlintRepoAccessChoice::Ask,
        RepoAccessChoice::AlwaysRead => SlintRepoAccessChoice::AlwaysRead,
        RepoAccessChoice::Never => SlintRepoAccessChoice::Never,
    }
}

/// Converts a file access choice picked in the UI into the view-model type.
pub(crate) fn repo_access_from_slint(choice: SlintRepoAccessChoice) -> RepoAccessChoice {
    match choice {
        SlintRepoAccessChoice::Ask => RepoAccessChoice::Ask,
        SlintRepoAccessChoice::AlwaysRead => RepoAccessChoice::AlwaysRead,
        SlintRepoAccessChoice::Never => RepoAccessChoice::Never,
    }
}

fn agent_choice_to_slint(choice: AgentChoice) -> SlintAgentChoice {
    match choice {
        AgentChoice::None => SlintAgentChoice::None,
        AgentChoice::Claude => SlintAgentChoice::Claude,
        AgentChoice::Codex => SlintAgentChoice::Codex,
        AgentChoice::Gemini => SlintAgentChoice::Gemini,
        AgentChoice::Copilot => SlintAgentChoice::Copilot,
        AgentChoice::OpenCode => SlintAgentChoice::Opencode,
        AgentChoice::Qwen => SlintAgentChoice::Qwen,
        AgentChoice::Amp => SlintAgentChoice::Amp,
        AgentChoice::Crush => SlintAgentChoice::Crush,
        AgentChoice::Hermes => SlintAgentChoice::Hermes,
        AgentChoice::Kimi => SlintAgentChoice::Kimi,
        AgentChoice::Cline => SlintAgentChoice::Cline,
    }
}

/// Converts an AI agent picked in the UI into the view-model type.
pub(crate) fn agent_choice_from_slint(choice: SlintAgentChoice) -> AgentChoice {
    match choice {
        SlintAgentChoice::None => AgentChoice::None,
        SlintAgentChoice::Claude => AgentChoice::Claude,
        SlintAgentChoice::Codex => AgentChoice::Codex,
        SlintAgentChoice::Gemini => AgentChoice::Gemini,
        SlintAgentChoice::Copilot => AgentChoice::Copilot,
        SlintAgentChoice::Opencode => AgentChoice::OpenCode,
        SlintAgentChoice::Qwen => AgentChoice::Qwen,
        SlintAgentChoice::Amp => AgentChoice::Amp,
        SlintAgentChoice::Crush => AgentChoice::Crush,
        SlintAgentChoice::Hermes => AgentChoice::Hermes,
        SlintAgentChoice::Kimi => AgentChoice::Kimi,
        SlintAgentChoice::Cline => AgentChoice::Cline,
    }
}

fn startup_choice_to_slint(choice: StartupChoice) -> SlintStartupChoice {
    match choice {
        StartupChoice::WelcomeScreen => SlintStartupChoice::WelcomeScreen,
        StartupChoice::LatestRepository => SlintStartupChoice::LatestRepository,
    }
}

/// Converts a startup view picked in the UI into the view-model type.
pub(crate) fn startup_choice_from_slint(choice: SlintStartupChoice) -> StartupChoice {
    match choice {
        SlintStartupChoice::WelcomeScreen => StartupChoice::WelcomeScreen,
        SlintStartupChoice::LatestRepository => StartupChoice::LatestRepository,
    }
}

fn branch_layout_to_slint(layout: BranchLayout) -> SlintBranchLayoutChoice {
    match layout {
        BranchLayout::Flat => SlintBranchLayoutChoice::Flat,
        BranchLayout::Folders => SlintBranchLayoutChoice::Folders,
    }
}

/// Converts a branch layout picked in the UI into the domain type.
pub(crate) fn branch_layout_from_slint(choice: SlintBranchLayoutChoice) -> BranchLayout {
    match choice {
        SlintBranchLayoutChoice::Flat => BranchLayout::Flat,
        SlintBranchLayoutChoice::Folders => BranchLayout::Folders,
    }
}

fn theme_choice_to_slint(choice: ThemeChoice) -> SlintThemeChoice {
    match choice {
        ThemeChoice::System => SlintThemeChoice::System,
        ThemeChoice::Light => SlintThemeChoice::Light,
        ThemeChoice::Dark => SlintThemeChoice::Dark,
    }
}

/// Converts a theme picked in the UI into the view-model type.
pub(crate) fn theme_choice_from_slint(choice: SlintThemeChoice) -> ThemeChoice {
    match choice {
        SlintThemeChoice::System => ThemeChoice::System,
        SlintThemeChoice::Light => ThemeChoice::Light,
        SlintThemeChoice::Dark => ThemeChoice::Dark,
    }
}

fn language_choice_to_slint(choice: LanguageChoice) -> SlintLanguageChoice {
    match choice {
        LanguageChoice::EnglishUs => SlintLanguageChoice::EnglishUs,
        LanguageChoice::Spanish => SlintLanguageChoice::Spanish,
        LanguageChoice::ChineseSimplified => SlintLanguageChoice::ChineseSimplified,
        LanguageChoice::Hindi => SlintLanguageChoice::Hindi,
        LanguageChoice::Russian => SlintLanguageChoice::Russian,
        LanguageChoice::Hebrew => SlintLanguageChoice::Hebrew,
    }
}

/// Converts a language picked in the UI into the view-model type.
pub(crate) fn language_choice_from_slint(choice: SlintLanguageChoice) -> LanguageChoice {
    match choice {
        SlintLanguageChoice::EnglishUs => LanguageChoice::EnglishUs,
        SlintLanguageChoice::Spanish => LanguageChoice::Spanish,
        SlintLanguageChoice::ChineseSimplified => LanguageChoice::ChineseSimplified,
        SlintLanguageChoice::Hindi => LanguageChoice::Hindi,
        SlintLanguageChoice::Russian => LanguageChoice::Russian,
        SlintLanguageChoice::Hebrew => LanguageChoice::Hebrew,
    }
}

/// Applies a view model to the window. Must be called on the Slint event loop thread.
pub(crate) fn apply_settings(window: &MainWindow, view_model: &SettingsViewModel) {
    window.set_settings_open(view_model.open);
    window.set_settings_category(match view_model.category {
        SettingsCategory::General => 0,
        SettingsCategory::History => 5,
    });
    window.set_theme_choice(theme_choice_to_slint(view_model.theme));
    window.set_language_choice(language_choice_to_slint(view_model.language));
    window.set_startup_choice(startup_choice_to_slint(view_model.startup));
    window.set_branch_layout_choice(branch_layout_to_slint(view_model.branch_layout));
    window.set_fonts_loading(view_model.font.loading);
    window.set_fonts_failed(view_model.font.failed);
    window.set_font_index(i32::try_from(view_model.font.selected).unwrap_or(0));
    window.set_author_photos(view_model.author_photos);
    window.set_show_readme(view_model.show_readme);
    window.set_show_dashboard(view_model.show_dashboard);
    window.set_show_files(view_model.show_files);
    window.set_idle_train(view_model.idle_train);
    window.set_auto_stage(view_model.auto_stage);
    window.set_keep_terminal_sessions(view_model.keep_terminal_sessions);
    window.set_agent_notifications(view_model.agent_notifications);
    window.set_beta_updates(view_model.beta_updates);
    window.set_show_repository_size(view_model.show_repository_size);
    window.set_show_directory_size(view_model.show_directory_size);
    window.set_agent_choice(agent_choice_to_slint(view_model.agent));
    window.set_agents_loading(view_model.agents.loading);
    window.set_agent_missing(is_selected_agent_missing(view_model));
    window.set_agents_installed(ModelRc::from(Rc::new(VecModel::from(
        view_model.agents.installed.to_vec(),
    ))));
    window.set_assist_enabled(view_model.assist.enabled);
    window.set_assist_trigger(view_model.assist.trigger.to_string().into());
    window.set_assist_repo_access(repo_access_to_slint(view_model.assist.repo_access));
    window.set_assist_redact(view_model.assist.redact_secrets);
}

/// Shows the font list: the translated system font item, then `families`.
/// Call again after the interface language changes (the first item's label
/// is translated). Must be called on the Slint event loop thread.
pub(crate) fn apply_font_list(window: &MainWindow, families: &[String]) {
    let default_label = window.global::<FontTexts>().invoke_system_label();
    let items: Vec<DropdownItem> = std::iter::once(default_label)
        .chain(families.iter().map(|family| family.as_str().into()))
        .map(|label| DropdownItem {
            label,
            enabled: true,
        })
        .collect();
    window.set_font_items(ModelRc::from(Rc::new(VecModel::from(items))));
}

/// Displays code-like text (terminal, diffs, hashes, paths) in the
/// monospace font `family`. Must be called on the Slint event loop thread.
pub(crate) fn apply_mono_font_family(window: &MainWindow, family: &str) {
    let theme = window.global::<Theme>();
    if theme.get_font_family_mono() != family {
        theme.set_font_family_mono(family.into());
    }
}

/// Displays the whole window in the font `family` (empty for the system's
/// interface font). Must be called on the Slint event loop thread.
pub(crate) fn apply_font_family(window: &MainWindow, family: &str) {
    let theme = window.global::<Theme>();
    if theme.get_font_family_ui() != family {
        theme.set_font_family_ui(family.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_choice_round_trips_through_slint() {
        for choice in [ThemeChoice::System, ThemeChoice::Light, ThemeChoice::Dark] {
            assert_eq!(
                theme_choice_from_slint(theme_choice_to_slint(choice)),
                choice
            );
        }
    }

    #[test]
    fn agent_choice_round_trips_through_slint() {
        for choice in [
            AgentChoice::None,
            AgentChoice::Claude,
            AgentChoice::Codex,
            AgentChoice::Gemini,
            AgentChoice::Copilot,
            AgentChoice::OpenCode,
            AgentChoice::Qwen,
            AgentChoice::Amp,
            AgentChoice::Crush,
            AgentChoice::Hermes,
            AgentChoice::Kimi,
            AgentChoice::Cline,
        ] {
            assert_eq!(
                agent_choice_from_slint(agent_choice_to_slint(choice)),
                choice
            );
        }
    }

    #[test]
    fn branch_layout_round_trips_through_slint() {
        for layout in [BranchLayout::Flat, BranchLayout::Folders] {
            assert_eq!(
                branch_layout_from_slint(branch_layout_to_slint(layout)),
                layout
            );
        }
    }

    #[test]
    fn startup_choice_round_trips_through_slint() {
        for choice in [
            StartupChoice::WelcomeScreen,
            StartupChoice::LatestRepository,
        ] {
            assert_eq!(
                startup_choice_from_slint(startup_choice_to_slint(choice)),
                choice
            );
        }
    }

    #[test]
    fn language_choice_round_trips_through_slint() {
        for choice in [
            LanguageChoice::EnglishUs,
            LanguageChoice::Spanish,
            LanguageChoice::ChineseSimplified,
            LanguageChoice::Hindi,
            LanguageChoice::Russian,
            LanguageChoice::Hebrew,
        ] {
            assert_eq!(
                language_choice_from_slint(language_choice_to_slint(choice)),
                choice
            );
        }
    }

    #[test]
    fn repo_access_round_trips_through_slint() {
        for choice in [
            RepoAccessChoice::Ask,
            RepoAccessChoice::AlwaysRead,
            RepoAccessChoice::Never,
        ] {
            assert_eq!(repo_access_from_slint(repo_access_to_slint(choice)), choice);
        }
    }
}
