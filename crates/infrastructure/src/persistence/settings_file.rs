//! User settings stored as a versioned TOML file.
//!
//! Schema (version 1):
//!
//! ```toml
//! version = 1
//! theme = "dark"      # "system" | "dark" | "light"
//! language = "he"     # "en-US" | "es" | "zh-CN" | "hi" | "ru" | "he"
//! startup = "welcome" # "welcome" | "latest-repository"
//! author_photos = true  # look up commit authors' photos online
//! status_repository_size = true  # status bar shows the git directory size
//! status_directory_size = true   # status bar shows the working directory size
//! ai_agent = "claude"   # "none" | "claude" | "codex" | "gemini" | "copilot" | "opencode" | "qwen"
//!                       # | "amp" | "crush" | "hermes" | "kimi" | "cline"
//! agent_auto_run = true   # agent chat runs proposed commands without asking
//! keep_terminal_sessions = true  # switching repositories keeps their terminals running
//! agent_notifications = true     # notify when an agent in a terminal tab finishes or needs you
//! font = "Fira Code"      # interface font family; absent or "" = platform default
//! branch_layout = "flat"  # sidebar branches: "flat" | "folders"
//! show_dashboard = true   # sidebar offers the Dashboard screen
//! show_readme = true      # sidebar offers the Readme screen
//! show_files = true       # sidebar offers the Files entry (file tree)
//! idle_train = true       # a train drives up the commit graph when idle
//! auto_fetch = true       # fetch the open repository's remotes on its own
//! auto_fetch_interval = "1m"  # "1m" | "5m" | "15m" | "30m"
//! auto_stage = false     # committing with nothing staged stages every change
//! beta_updates = false   # update checks also offer prerelease (beta) versions
//!
//! [terminal_assist]
//! enabled = true          # recognize the trigger at the shell prompt
//! trigger = "#"           # one visible character, not a letter or digit
//! repo_access = "ask"     # "ask" | "always-read" | "never"
//! redact_secrets = true   # mask likely secrets in terminal output sent
//!
//! [diff]                    # how diff panes show changes
//! full_file = false         # the whole file, not only the changed parts
//! layout = "unified"        # "unified" | "side-by-side"
//!
//! [file_history]            # the file history screen's last choices
//! view = "diff"             # "diff" | "file" | "blame"
//! timeline_range = "all"    # "1m" | "6m" | "1y" | "all"
//!
//! [panels]                  # sizes the user dragged panels to, in logical pixels
//! sidebar_width = 260       # each key absent = automatic (never resized or reset)
//! inspector_width = 420
//! bottom_panel_height = 240 # terminal
//! changes_list_width = 320  # Changes screen file list
//! stacked_agent_share = 520 # Stacked layout: agent's share of the inspector height, in thousandths
//! ```
//!
//! Missing keys take their defaults and unknown values fall back to the
//! default (`"system"` theme, `"en-US"` language, `"none"` AI agent), so hand-edited, older, or
//! newer files still load. `language`, `startup`, and `author_photos` were
//! added without a version bump: they are optional, so files written before
//! they existed load unchanged (`author_photos` defaults to `true`). The
//! `status_repository_size` and `status_directory_size` (both default
//! `true`) and the `[terminal_assist]` table were added the same way; each of its keys is
//! optional, and an invalid trigger falls back to `#`. `agent_auto_run`
//! (default `true`) was added the same way, and so was `font` (absent, empty,
//! or invalid names load as the platform default; the default is not
//! written). `branch_layout` (default and unknown values: `"flat"`) was
//! added the same way, and so were `show_readme` and `idle_train` (both
//! default `true`), and `auto_fetch` (default `true`) and
//! `auto_fetch_interval` (default and unknown values: `"1m"`), and
//! `auto_stage` (default `false`), and `beta_updates` (default `false`),
//! and `keep_terminal_sessions` and `agent_notifications` (both default
//! `true`), and `show_dashboard` and `show_files` (both default `true`).
//! The `[diff]` table was added the same way; each key is optional
//! (`full_file` default `false`; `layout` default and unknown values:
//! `"unified"`), and the table is not written while both are defaults.
//! The `[file_history]` table was added the same way; each key is
//! optional (unknown values load as `"diff"` and `"all"`), and the table is
//! not written while both are defaults.
//! The `[panels]` table was added the same way; each key is optional, and
//! zero, negative, or larger-than-[`cherry_git_domain::MAX_PANEL_SIZE`]
//! sizes, and shares outside 1–999, load as automatic.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use cherry_git_application::{SettingsStore, SettingsStoreError};
use cherry_git_domain::{
    AiAgent, AssistTrigger, AutoFetchInterval, BranchLayout, DiffContext, DiffLayout,
    DiffViewPreference, FileHistoryPreference, FileHistoryView, FontFamilyName, FontPreference,
    Language, PanelSizes, RepoAccess, StartupView, TerminalAssistSettings, ThemePreference,
    TimelineRange, UserSettings,
};
use serde::{Deserialize, Serialize};

use super::atomic_file::write_atomically;

/// Schema version written by this build.
const SCHEMA_VERSION: u32 = 1;

/// On-disk representation of [`UserSettings`].
#[derive(Debug, Serialize, Deserialize)]
struct SettingsFile {
    #[serde(default = "current_version")]
    version: u32,
    #[serde(default)]
    theme: ThemeEntry,
    #[serde(default)]
    language: LanguageEntry,
    #[serde(default)]
    startup: StartupEntry,
    #[serde(default = "default_author_photos")]
    author_photos: bool,
    #[serde(default = "default_shown")]
    status_repository_size: bool,
    #[serde(default = "default_shown")]
    status_directory_size: bool,
    #[serde(default)]
    ai_agent: AiAgentEntry,
    #[serde(default = "default_auto_run")]
    agent_auto_run: bool,
    #[serde(default = "default_shown")]
    keep_terminal_sessions: bool,
    #[serde(default = "default_shown")]
    agent_notifications: bool,
    /// Interface font family; empty for the platform default.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    font: String,
    #[serde(default)]
    branch_layout: BranchLayoutEntry,
    #[serde(default = "default_shown")]
    show_dashboard: bool,
    #[serde(default = "default_shown")]
    show_readme: bool,
    #[serde(default = "default_shown")]
    show_files: bool,
    #[serde(default = "default_shown")]
    idle_train: bool,
    #[serde(default = "default_shown")]
    auto_fetch: bool,
    #[serde(default)]
    auto_fetch_interval: AutoFetchIntervalEntry,
    #[serde(default)]
    auto_stage: bool,
    #[serde(default)]
    beta_updates: bool,
    /// A table, so it must come after the plain values.
    #[serde(default)]
    terminal_assist: TerminalAssistEntry,
    /// How diffs are shown; left out while it is the default.
    #[serde(default, skip_serializing_if = "DiffEntry::is_default")]
    diff: DiffEntry,
    /// The file history screen's choices; left out while they are the
    /// defaults.
    #[serde(default, skip_serializing_if = "FileHistoryEntry::is_default")]
    file_history: FileHistoryEntry,
    /// Panel sizes; left out while every panel has its automatic size.
    #[serde(default, skip_serializing_if = "PanelsEntry::is_empty")]
    panels: PanelsEntry,
}

/// On-disk diff view preference.
#[derive(Debug, Default, Serialize, Deserialize)]
struct DiffEntry {
    #[serde(default)]
    full_file: bool,
    #[serde(default)]
    layout: DiffLayoutEntry,
}

impl DiffEntry {
    fn is_default(&self) -> bool {
        !self.full_file && matches!(self.layout, DiffLayoutEntry::Unified)
    }
}

/// On-disk diff layout value.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum DiffLayoutEntry {
    SideBySide,
    /// Also catches unknown values (`#[serde(other)]` must be the last variant).
    #[default]
    #[serde(other)]
    Unified,
}

impl From<DiffViewPreference> for DiffEntry {
    fn from(preference: DiffViewPreference) -> Self {
        Self {
            full_file: preference.context == DiffContext::FullFile,
            layout: match preference.layout {
                DiffLayout::Unified => DiffLayoutEntry::Unified,
                DiffLayout::SideBySide => DiffLayoutEntry::SideBySide,
            },
        }
    }
}

impl From<DiffEntry> for DiffViewPreference {
    fn from(entry: DiffEntry) -> Self {
        Self {
            context: if entry.full_file {
                DiffContext::FullFile
            } else {
                DiffContext::Changes
            },
            layout: match entry.layout {
                DiffLayoutEntry::Unified => DiffLayout::Unified,
                DiffLayoutEntry::SideBySide => DiffLayout::SideBySide,
            },
        }
    }
}

/// On-disk file history screen choices.
#[derive(Debug, Default, Serialize, Deserialize)]
struct FileHistoryEntry {
    #[serde(default)]
    view: FileHistoryViewEntry,
    #[serde(default)]
    timeline_range: TimelineRangeEntry,
}

impl FileHistoryEntry {
    fn is_default(&self) -> bool {
        matches!(self.view, FileHistoryViewEntry::Diff)
            && matches!(self.timeline_range, TimelineRangeEntry::All)
    }
}

/// On-disk file history view value.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum FileHistoryViewEntry {
    File,
    Blame,
    /// Also catches unknown values (`#[serde(other)]` must be the last variant).
    #[default]
    #[serde(other)]
    Diff,
}

/// On-disk timeline range value.
#[derive(Debug, Default, Serialize, Deserialize)]
enum TimelineRangeEntry {
    #[serde(rename = "1m")]
    Month,
    #[serde(rename = "6m")]
    HalfYear,
    #[serde(rename = "1y")]
    Year,
    /// Also catches unknown values (`#[serde(other)]` must be the last variant).
    #[default]
    #[serde(rename = "all", other)]
    All,
}

impl From<FileHistoryPreference> for FileHistoryEntry {
    fn from(preference: FileHistoryPreference) -> Self {
        Self {
            view: match preference.view {
                FileHistoryView::Diff => FileHistoryViewEntry::Diff,
                FileHistoryView::File => FileHistoryViewEntry::File,
                FileHistoryView::Blame => FileHistoryViewEntry::Blame,
            },
            timeline_range: match preference.timeline_range {
                TimelineRange::Month => TimelineRangeEntry::Month,
                TimelineRange::HalfYear => TimelineRangeEntry::HalfYear,
                TimelineRange::Year => TimelineRangeEntry::Year,
                TimelineRange::All => TimelineRangeEntry::All,
            },
        }
    }
}

impl From<FileHistoryEntry> for FileHistoryPreference {
    fn from(entry: FileHistoryEntry) -> Self {
        Self {
            view: match entry.view {
                FileHistoryViewEntry::Diff => FileHistoryView::Diff,
                FileHistoryViewEntry::File => FileHistoryView::File,
                FileHistoryViewEntry::Blame => FileHistoryView::Blame,
            },
            timeline_range: match entry.timeline_range {
                TimelineRangeEntry::Month => TimelineRange::Month,
                TimelineRangeEntry::HalfYear => TimelineRange::HalfYear,
                TimelineRangeEntry::Year => TimelineRange::Year,
                TimelineRangeEntry::All => TimelineRange::All,
            },
        }
    }
}

/// On-disk panel sizes in logical pixels; absent keys are automatic.
/// Signed, so a hand-edited negative size loads as automatic instead of
/// failing the whole file.
#[derive(Debug, Default, Serialize, Deserialize)]
struct PanelsEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sidebar_width: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    inspector_width: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bottom_panel_height: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    changes_list_width: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    stacked_agent_share: Option<i64>,
}

/// A stored panel size as a [`PanelSizes`] size; `None` when out of range.
fn panel_size(stored: Option<i64>) -> Option<u32> {
    stored
        .and_then(|size| u32::try_from(size).ok())
        .and_then(PanelSizes::size)
}

/// A stored share as a [`PanelSizes`] share; `None` when out of range.
fn panel_share(stored: Option<i64>) -> Option<u16> {
    stored
        .and_then(|share| u16::try_from(share).ok())
        .and_then(PanelSizes::share)
}

impl PanelsEntry {
    fn is_empty(&self) -> bool {
        self.sidebar_width.is_none()
            && self.inspector_width.is_none()
            && self.bottom_panel_height.is_none()
            && self.changes_list_width.is_none()
            && self.stacked_agent_share.is_none()
    }
}

impl From<PanelSizes> for PanelsEntry {
    fn from(sizes: PanelSizes) -> Self {
        Self {
            sidebar_width: sizes.sidebar_width.map(i64::from),
            inspector_width: sizes.inspector_width.map(i64::from),
            bottom_panel_height: sizes.bottom_panel_height.map(i64::from),
            changes_list_width: sizes.changes_list_width.map(i64::from),
            stacked_agent_share: sizes.stacked_agent_share.map(i64::from),
        }
    }
}

impl From<PanelsEntry> for PanelSizes {
    fn from(entry: PanelsEntry) -> Self {
        Self {
            sidebar_width: panel_size(entry.sidebar_width),
            inspector_width: panel_size(entry.inspector_width),
            bottom_panel_height: panel_size(entry.bottom_panel_height),
            changes_list_width: panel_size(entry.changes_list_width),
            stacked_agent_share: panel_share(entry.stacked_agent_share),
        }
    }
}

/// On-disk terminal AI assist settings.
#[derive(Debug, Serialize, Deserialize)]
struct TerminalAssistEntry {
    #[serde(default = "default_assist_enabled")]
    enabled: bool,
    #[serde(default = "default_trigger")]
    trigger: String,
    #[serde(default)]
    repo_access: RepoAccessEntry,
    #[serde(default = "default_redact_secrets")]
    redact_secrets: bool,
}

impl Default for TerminalAssistEntry {
    fn default() -> Self {
        (&TerminalAssistSettings::default()).into()
    }
}

fn default_assist_enabled() -> bool {
    TerminalAssistSettings::default().enabled
}

fn default_trigger() -> String {
    AssistTrigger::DEFAULT.character().to_string()
}

fn default_redact_secrets() -> bool {
    TerminalAssistSettings::default().redact_secrets
}

/// On-disk repository access value.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum RepoAccessEntry {
    AlwaysRead,
    Never,
    /// Also catches unknown values (`#[serde(other)]` must be the last variant).
    #[default]
    #[serde(other)]
    Ask,
}

impl From<&TerminalAssistSettings> for TerminalAssistEntry {
    fn from(settings: &TerminalAssistSettings) -> Self {
        Self {
            enabled: settings.enabled,
            trigger: settings.trigger.character().to_string(),
            repo_access: match settings.repo_access {
                RepoAccess::Ask => RepoAccessEntry::Ask,
                RepoAccess::AlwaysRead => RepoAccessEntry::AlwaysRead,
                RepoAccess::Never => RepoAccessEntry::Never,
            },
            redact_secrets: settings.redact_secrets,
        }
    }
}

impl From<TerminalAssistEntry> for TerminalAssistSettings {
    fn from(entry: TerminalAssistEntry) -> Self {
        Self {
            enabled: entry.enabled,
            trigger: AssistTrigger::parse(&entry.trigger).unwrap_or_default(),
            repo_access: match entry.repo_access {
                RepoAccessEntry::Ask => RepoAccess::Ask,
                RepoAccessEntry::AlwaysRead => RepoAccess::AlwaysRead,
                RepoAccessEntry::Never => RepoAccess::Never,
            },
            redact_secrets: entry.redact_secrets,
        }
    }
}

/// Default of the status bar size switches: shown.
fn default_auto_run() -> bool {
    true
}

fn default_shown() -> bool {
    true
}

fn default_author_photos() -> bool {
    UserSettings::default().author_photos
}

fn current_version() -> u32 {
    SCHEMA_VERSION
}

/// On-disk theme value.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ThemeEntry {
    Dark,
    Light,
    /// Also catches unknown values (`#[serde(other)]` must be the last variant).
    #[default]
    #[serde(other)]
    System,
}

/// On-disk language value (a BCP 47 tag).
#[derive(Debug, Default, Serialize, Deserialize)]
enum LanguageEntry {
    #[serde(rename = "es")]
    Spanish,
    #[serde(rename = "zh-CN")]
    ChineseSimplified,
    #[serde(rename = "hi")]
    Hindi,
    #[serde(rename = "ru")]
    Russian,
    #[serde(rename = "he")]
    Hebrew,
    /// Also catches unknown values (`#[serde(other)]` must be the last variant).
    #[default]
    #[serde(rename = "en-US", other)]
    EnglishUs,
}

/// On-disk startup view value.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum StartupEntry {
    LatestRepository,
    /// Also catches unknown values (`#[serde(other)]` must be the last variant).
    #[default]
    #[serde(other)]
    Welcome,
}

/// On-disk sidebar branch layout value.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum BranchLayoutEntry {
    Folders,
    /// Also catches unknown values (`#[serde(other)]` must be the last variant).
    #[default]
    #[serde(other)]
    Flat,
}

impl From<BranchLayout> for BranchLayoutEntry {
    fn from(layout: BranchLayout) -> Self {
        match layout {
            BranchLayout::Flat => Self::Flat,
            BranchLayout::Folders => Self::Folders,
        }
    }
}

impl From<BranchLayoutEntry> for BranchLayout {
    fn from(entry: BranchLayoutEntry) -> Self {
        match entry {
            BranchLayoutEntry::Flat => Self::Flat,
            BranchLayoutEntry::Folders => Self::Folders,
        }
    }
}

/// On-disk automatic fetch interval.
#[derive(Debug, Default, Serialize, Deserialize)]
enum AutoFetchIntervalEntry {
    #[serde(rename = "5m")]
    FiveMinutes,
    #[serde(rename = "15m")]
    FifteenMinutes,
    #[serde(rename = "30m")]
    ThirtyMinutes,
    /// Also catches unknown values (`#[serde(other)]` must be the last variant).
    #[default]
    #[serde(rename = "1m", other)]
    OneMinute,
}

impl From<AutoFetchInterval> for AutoFetchIntervalEntry {
    fn from(interval: AutoFetchInterval) -> Self {
        match interval {
            AutoFetchInterval::OneMinute => Self::OneMinute,
            AutoFetchInterval::FiveMinutes => Self::FiveMinutes,
            AutoFetchInterval::FifteenMinutes => Self::FifteenMinutes,
            AutoFetchInterval::ThirtyMinutes => Self::ThirtyMinutes,
        }
    }
}

impl From<AutoFetchIntervalEntry> for AutoFetchInterval {
    fn from(entry: AutoFetchIntervalEntry) -> Self {
        match entry {
            AutoFetchIntervalEntry::OneMinute => Self::OneMinute,
            AutoFetchIntervalEntry::FiveMinutes => Self::FiveMinutes,
            AutoFetchIntervalEntry::FifteenMinutes => Self::FifteenMinutes,
            AutoFetchIntervalEntry::ThirtyMinutes => Self::ThirtyMinutes,
        }
    }
}

/// On-disk AI agent value.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum AiAgentEntry {
    Claude,
    Codex,
    Gemini,
    Copilot,
    OpenCode,
    Qwen,
    Amp,
    Crush,
    Hermes,
    Kimi,
    Cline,
    /// No agent; also catches unknown values (`#[serde(other)]` must be the
    /// last variant).
    #[default]
    #[serde(other)]
    None,
}

impl From<Option<AiAgent>> for AiAgentEntry {
    fn from(agent: Option<AiAgent>) -> Self {
        match agent {
            None => Self::None,
            Some(AiAgent::Claude) => Self::Claude,
            Some(AiAgent::Codex) => Self::Codex,
            Some(AiAgent::Gemini) => Self::Gemini,
            Some(AiAgent::Copilot) => Self::Copilot,
            Some(AiAgent::OpenCode) => Self::OpenCode,
            Some(AiAgent::Qwen) => Self::Qwen,
            Some(AiAgent::Amp) => Self::Amp,
            Some(AiAgent::Crush) => Self::Crush,
            Some(AiAgent::Hermes) => Self::Hermes,
            Some(AiAgent::Kimi) => Self::Kimi,
            Some(AiAgent::Cline) => Self::Cline,
        }
    }
}

impl From<AiAgentEntry> for Option<AiAgent> {
    fn from(entry: AiAgentEntry) -> Self {
        match entry {
            AiAgentEntry::None => None,
            AiAgentEntry::Claude => Some(AiAgent::Claude),
            AiAgentEntry::Codex => Some(AiAgent::Codex),
            AiAgentEntry::Gemini => Some(AiAgent::Gemini),
            AiAgentEntry::Copilot => Some(AiAgent::Copilot),
            AiAgentEntry::OpenCode => Some(AiAgent::OpenCode),
            AiAgentEntry::Qwen => Some(AiAgent::Qwen),
            AiAgentEntry::Amp => Some(AiAgent::Amp),
            AiAgentEntry::Crush => Some(AiAgent::Crush),
            AiAgentEntry::Hermes => Some(AiAgent::Hermes),
            AiAgentEntry::Kimi => Some(AiAgent::Kimi),
            AiAgentEntry::Cline => Some(AiAgent::Cline),
        }
    }
}

impl From<StartupView> for StartupEntry {
    fn from(startup: StartupView) -> Self {
        match startup {
            StartupView::WelcomeScreen => Self::Welcome,
            StartupView::LatestRepository => Self::LatestRepository,
        }
    }
}

impl From<StartupEntry> for StartupView {
    fn from(entry: StartupEntry) -> Self {
        match entry {
            StartupEntry::Welcome => Self::WelcomeScreen,
            StartupEntry::LatestRepository => Self::LatestRepository,
        }
    }
}

impl From<Language> for LanguageEntry {
    fn from(language: Language) -> Self {
        match language {
            Language::EnglishUs => Self::EnglishUs,
            Language::Spanish => Self::Spanish,
            Language::ChineseSimplified => Self::ChineseSimplified,
            Language::Hindi => Self::Hindi,
            Language::Russian => Self::Russian,
            Language::Hebrew => Self::Hebrew,
        }
    }
}

impl From<LanguageEntry> for Language {
    fn from(entry: LanguageEntry) -> Self {
        match entry {
            LanguageEntry::EnglishUs => Self::EnglishUs,
            LanguageEntry::Spanish => Self::Spanish,
            LanguageEntry::ChineseSimplified => Self::ChineseSimplified,
            LanguageEntry::Hindi => Self::Hindi,
            LanguageEntry::Russian => Self::Russian,
            LanguageEntry::Hebrew => Self::Hebrew,
        }
    }
}

impl From<&UserSettings> for SettingsFile {
    fn from(settings: &UserSettings) -> Self {
        let theme = match settings.theme {
            ThemePreference::System => ThemeEntry::System,
            ThemePreference::Dark => ThemeEntry::Dark,
            ThemePreference::Light => ThemeEntry::Light,
        };
        Self {
            version: SCHEMA_VERSION,
            theme,
            language: settings.language.into(),
            startup: settings.startup.into(),
            author_photos: settings.author_photos,
            status_repository_size: settings.status_repository_size,
            status_directory_size: settings.status_directory_size,
            ai_agent: settings.ai_agent.into(),
            agent_auto_run: settings.agent_auto_run,
            keep_terminal_sessions: settings.keep_terminal_sessions,
            agent_notifications: settings.agent_notifications,
            font: settings
                .font
                .family()
                .map(|family| family.as_str().to_owned())
                .unwrap_or_default(),
            branch_layout: settings.branch_layout.into(),
            show_dashboard: settings.show_dashboard,
            show_readme: settings.show_readme,
            show_files: settings.show_files,
            idle_train: settings.idle_train,
            auto_fetch: settings.auto_fetch,
            auto_fetch_interval: settings.auto_fetch_interval.into(),
            auto_stage: settings.auto_stage,
            beta_updates: settings.beta_updates,
            terminal_assist: (&settings.terminal_assist).into(),
            diff: settings.diff_view.into(),
            file_history: settings.file_history.into(),
            panels: settings.panel_sizes.into(),
        }
    }
}

impl From<SettingsFile> for UserSettings {
    fn from(file: SettingsFile) -> Self {
        let theme = match file.theme {
            ThemeEntry::System => ThemePreference::System,
            ThemeEntry::Dark => ThemePreference::Dark,
            ThemeEntry::Light => ThemePreference::Light,
        };
        Self {
            theme,
            language: file.language.into(),
            startup: file.startup.into(),
            author_photos: file.author_photos,
            status_repository_size: file.status_repository_size,
            status_directory_size: file.status_directory_size,
            ai_agent: file.ai_agent.into(),
            terminal_assist: file.terminal_assist.into(),
            agent_auto_run: file.agent_auto_run,
            keep_terminal_sessions: file.keep_terminal_sessions,
            agent_notifications: file.agent_notifications,
            font: FontFamilyName::parse(&file.font)
                .map_or(FontPreference::Default, FontPreference::Family),
            branch_layout: file.branch_layout.into(),
            show_dashboard: file.show_dashboard,
            show_readme: file.show_readme,
            show_files: file.show_files,
            idle_train: file.idle_train,
            auto_fetch: file.auto_fetch,
            auto_fetch_interval: file.auto_fetch_interval.into(),
            auto_stage: file.auto_stage,
            beta_updates: file.beta_updates,
            panel_sizes: file.panels.into(),
            diff_view: file.diff.into(),
            file_history: file.file_history.into(),
        }
    }
}

/// Stores settings in a TOML file, replacing it atomically on save.
#[derive(Debug, Clone)]
pub struct TomlSettingsStore {
    path: PathBuf,
}

impl TomlSettingsStore {
    /// Creates a store backed by the file at `path`. The file and its parent
    /// directories are created on the first save.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Path of the settings file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Temporary file written before being renamed over the settings file.
    #[cfg(test)]
    fn temp_path(&self) -> PathBuf {
        super::atomic_file::temp_path_for(&self.path)
    }
}

impl SettingsStore for TomlSettingsStore {
    fn load(&self) -> Result<Option<UserSettings>, SettingsStoreError> {
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(Box::new(error)),
        };
        let file: SettingsFile = toml::from_str(&text)?;
        Ok(Some(file.into()))
    }

    fn save(&self, settings: &UserSettings) -> Result<(), SettingsStoreError> {
        let text = toml::to_string(&SettingsFile::from(settings))?;
        Ok(write_atomically(&self.path, text.as_bytes())?)
    }
}

/// Keeps settings in memory for the current session only.
///
/// Fallback for systems without a per-user configuration directory.
#[derive(Debug, Default)]
pub struct InMemorySettingsStore {
    settings: Mutex<Option<UserSettings>>,
}

impl SettingsStore for InMemorySettingsStore {
    fn load(&self) -> Result<Option<UserSettings>, SettingsStoreError> {
        Ok(self
            .settings
            .lock()
            .map_err(|_| "settings lock poisoned")?
            .clone())
    }

    fn save(&self, settings: &UserSettings) -> Result<(), SettingsStoreError> {
        *self.settings.lock().map_err(|_| "settings lock poisoned")? = Some(settings.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use cherry_git_application::{LoadSettings, SaveSettings};
    use tempfile::TempDir;

    use super::*;

    fn store_in(dir: &TempDir) -> TomlSettingsStore {
        TomlSettingsStore::new(dir.path().join("cherry-git").join("settings.toml"))
    }

    fn settings(theme: ThemePreference) -> UserSettings {
        UserSettings::default().with_theme(theme)
    }

    fn load_text(text: &str) -> Result<Option<UserSettings>, SettingsStoreError> {
        let dir = TempDir::new().unwrap();
        let store = TomlSettingsStore::new(dir.path().join("settings.toml"));
        fs::write(store.path(), text).unwrap();
        store.load()
    }

    #[test]
    fn diff_view_round_trips_and_the_default_is_not_written() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        store.save(&UserSettings::default()).unwrap();
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(!text.contains("[diff]"), "{text}");

        let settings = UserSettings::default().with_diff_view(DiffViewPreference {
            context: DiffContext::FullFile,
            layout: DiffLayout::SideBySide,
        });
        store.save(&settings).unwrap();
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("[diff]"), "{text}");
        assert!(text.contains("layout = \"side-by-side\""), "{text}");
        assert_eq!(store.load().unwrap(), Some(settings));
    }

    #[test]
    fn file_history_choices_round_trip_and_the_default_is_not_written() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        store.save(&UserSettings::default()).unwrap();
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(!text.contains("[file_history]"), "{text}");

        for (view, range, written) in [
            (FileHistoryView::Blame, TimelineRange::HalfYear, "\"6m\""),
            (FileHistoryView::File, TimelineRange::Month, "\"1m\""),
            (FileHistoryView::Diff, TimelineRange::Year, "\"1y\""),
        ] {
            let settings = UserSettings::default().with_file_history(FileHistoryPreference {
                view,
                timeline_range: range,
            });
            store.save(&settings).unwrap();
            let text = fs::read_to_string(store.path()).unwrap();
            assert!(text.contains("[file_history]"), "{text}");
            assert!(text.contains(written), "{text}");
            assert_eq!(store.load().unwrap(), Some(settings));
        }
    }

    #[test]
    fn unknown_file_history_choices_load_as_defaults() {
        let loaded =
            load_text("version = 1\n[file_history]\nview = \"zoom\"\ntimeline_range = \"10y\"\n")
                .unwrap()
                .unwrap()
                .file_history;
        assert_eq!(loaded, FileHistoryPreference::default());
    }

    #[test]
    fn unknown_diff_layout_loads_as_unified() {
        let loaded = load_text("version = 1\n[diff]\nfull_file = true\nlayout = \"triple\"\n")
            .unwrap()
            .unwrap()
            .diff_view;
        assert_eq!(
            loaded,
            DiffViewPreference {
                context: DiffContext::FullFile,
                layout: DiffLayout::Unified,
            }
        );
    }

    #[test]
    fn panel_sizes_round_trip_and_automatic_sizes_are_not_written() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        store.save(&UserSettings::default()).unwrap();
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(!text.contains("[panels]"), "{text}");

        let sizes = PanelSizes {
            sidebar_width: Some(310),
            inspector_width: None,
            bottom_panel_height: Some(280),
            changes_list_width: Some(360),
            stacked_agent_share: Some(400),
        };
        let settings = UserSettings::default().with_panel_sizes(sizes);
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap(), Some(settings));
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("[panels]"), "{text}");
        assert!(!text.contains("inspector_width"), "{text}");
    }

    #[test]
    fn invalid_panel_sizes_load_as_automatic() {
        let loaded = load_text(
            "version = 1\n[panels]\nsidebar_width = -5\ninspector_width = 0\n\
             bottom_panel_height = 99999999\nchanges_list_width = 300\n\
             stacked_agent_share = 1000\n",
        )
        .unwrap()
        .unwrap()
        .panel_sizes;
        assert_eq!(
            loaded,
            PanelSizes {
                changes_list_width: Some(300),
                ..PanelSizes::default()
            }
        );
        assert_eq!(
            load_text("version = 1\n").unwrap().unwrap().panel_sizes,
            PanelSizes::default()
        );
    }

    #[test]
    fn terminal_assist_settings_round_trip() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        for repo_access in [RepoAccess::Ask, RepoAccess::AlwaysRead, RepoAccess::Never] {
            let assist = TerminalAssistSettings {
                enabled: false,
                trigger: AssistTrigger::new('?').unwrap(),
                repo_access,
                redact_secrets: false,
            };
            let settings = UserSettings::default()
                .with_ai_agent(Some(AiAgent::Claude))
                .with_terminal_assist(assist);
            store.save(&settings).unwrap();
            assert_eq!(store.load().unwrap(), Some(settings));
        }
    }

    #[test]
    fn terminal_assist_settings_default_when_missing_or_invalid() {
        let defaults = TerminalAssistSettings::default();
        assert_eq!(
            load_text("version = 1\n").unwrap().unwrap().terminal_assist,
            defaults
        );
        let loaded = load_text(
            "version = 1\n[terminal_assist]\ntrigger = \"ab\"\nrepo_access = \"sometimes\"\n",
        )
        .unwrap()
        .unwrap()
        .terminal_assist;
        assert_eq!(loaded, defaults);
        let partial = load_text("[terminal_assist]\nredact_secrets = false\n")
            .unwrap()
            .unwrap()
            .terminal_assist;
        assert!(!partial.redact_secrets);
        assert!(partial.enabled);
    }

    #[test]
    fn font_round_trips_and_the_default_is_not_written() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let font = FontPreference::Family(FontFamilyName::parse("Fira Code").unwrap());
        let picked = UserSettings::default().with_font(font.clone());
        store.save(&picked).unwrap();
        assert!(
            fs::read_to_string(store.path())
                .unwrap()
                .contains("font = \"Fira Code\"")
        );
        assert_eq!(store.load().unwrap().unwrap().font, font);

        store.save(&UserSettings::default()).unwrap();
        assert!(!fs::read_to_string(store.path()).unwrap().contains("font"));
        assert_eq!(store.load().unwrap().unwrap().font, FontPreference::Default);
    }

    #[test]
    fn missing_empty_or_invalid_font_loads_as_the_default() {
        for text in [
            "version = 1\n",
            "font = \"\"\n",
            "font = \"  \"\n",
            "font = \"a\\u0007b\"\n",
        ] {
            assert_eq!(
                load_text(text).unwrap().unwrap().font,
                FontPreference::Default,
                "{text}"
            );
        }
    }

    #[test]
    fn agent_auto_run_round_trips_and_defaults_to_on() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        store
            .save(&UserSettings::default().with_agent_auto_run(false))
            .unwrap();
        assert!(!store.load().unwrap().unwrap().agent_auto_run);
        assert!(load_text("version = 1\n").unwrap().unwrap().agent_auto_run);
    }

    #[test]
    fn branch_layout_round_trips_and_defaults_to_flat() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let folders = UserSettings::default().with_branch_layout(BranchLayout::Folders);
        store.save(&folders).unwrap();
        assert!(
            fs::read_to_string(store.path())
                .unwrap()
                .contains("branch_layout = \"folders\"")
        );
        assert_eq!(store.load().unwrap(), Some(folders));
        let older = load_text("version = 1\n").unwrap().unwrap();
        assert_eq!(older.branch_layout, BranchLayout::Flat);
        let unknown = load_text("version = 1\nbranch_layout = \"tree\"\n")
            .unwrap()
            .unwrap();
        assert_eq!(unknown.branch_layout, BranchLayout::Flat);
    }

    #[test]
    fn idle_train_choice_round_trips_and_defaults_to_on() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let off = UserSettings::default().with_idle_train(false);
        store.save(&off).unwrap();
        assert!(
            fs::read_to_string(store.path())
                .unwrap()
                .contains("idle_train = false")
        );
        assert_eq!(store.load().unwrap(), Some(off));
        assert!(load_text("version = 1\n").unwrap().unwrap().idle_train);
    }

    #[test]
    fn keep_terminal_sessions_choice_round_trips_and_defaults_to_on() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let off = UserSettings::default().with_keep_terminal_sessions(false);
        store.save(&off).unwrap();
        assert!(
            fs::read_to_string(store.path())
                .unwrap()
                .contains("keep_terminal_sessions = false")
        );
        assert_eq!(store.load().unwrap(), Some(off));
        assert!(
            load_text("version = 1\n")
                .unwrap()
                .unwrap()
                .keep_terminal_sessions
        );
    }

    #[test]
    fn agent_notifications_choice_round_trips_and_defaults_to_on() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let off = UserSettings::default().with_agent_notifications(false);
        store.save(&off).unwrap();
        assert!(
            fs::read_to_string(store.path())
                .unwrap()
                .contains("agent_notifications = false")
        );
        assert_eq!(store.load().unwrap(), Some(off));
        assert!(
            load_text("version = 1\n")
                .unwrap()
                .unwrap()
                .agent_notifications
        );
    }

    #[test]
    fn beta_updates_choice_round_trips_and_defaults_to_off() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let on = UserSettings::default().with_beta_updates(true);
        store.save(&on).unwrap();
        assert!(
            fs::read_to_string(store.path())
                .unwrap()
                .contains("beta_updates = true")
        );
        assert_eq!(store.load().unwrap(), Some(on));
        assert!(!load_text("version = 1\n").unwrap().unwrap().beta_updates);
    }

    #[test]
    fn auto_stage_choice_round_trips_and_defaults_to_off() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let on = UserSettings::default().with_auto_stage(true);
        store.save(&on).unwrap();
        assert!(
            fs::read_to_string(store.path())
                .unwrap()
                .contains("auto_stage = true")
        );
        assert_eq!(store.load().unwrap(), Some(on));
        assert!(!load_text("version = 1\n").unwrap().unwrap().auto_stage);
    }

    #[test]
    fn auto_fetch_choices_round_trip_and_default_to_every_minute() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let off = UserSettings::default()
            .with_auto_fetch(false)
            .with_auto_fetch_interval(AutoFetchInterval::FifteenMinutes);
        store.save(&off).unwrap();
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("auto_fetch = false"), "{text}");
        assert!(text.contains("auto_fetch_interval = \"15m\""), "{text}");
        assert_eq!(store.load().unwrap(), Some(off));
        for interval in AutoFetchInterval::ALL {
            let settings = UserSettings::default().with_auto_fetch_interval(interval);
            store.save(&settings).unwrap();
            assert_eq!(store.load().unwrap(), Some(settings));
        }
        let older = load_text("version = 1\n").unwrap().unwrap();
        assert!(older.auto_fetch);
        assert_eq!(older.auto_fetch_interval, AutoFetchInterval::OneMinute);
        let unknown = load_text("version = 1\nauto_fetch_interval = \"2h\"\n")
            .unwrap()
            .unwrap();
        assert_eq!(unknown.auto_fetch_interval, AutoFetchInterval::OneMinute);
    }

    #[test]
    fn readme_choice_round_trips_and_defaults_to_shown() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let hidden = UserSettings::default().with_show_readme(false);
        store.save(&hidden).unwrap();
        assert!(
            fs::read_to_string(store.path())
                .unwrap()
                .contains("show_readme = false")
        );
        assert_eq!(store.load().unwrap(), Some(hidden));
        assert!(load_text("version = 1\n").unwrap().unwrap().show_readme);
    }

    #[test]
    fn dashboard_and_files_choices_round_trip_and_default_to_shown() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let hidden = UserSettings::default()
            .with_show_dashboard(false)
            .with_show_files(false);
        store.save(&hidden).unwrap();
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("show_dashboard = false"));
        assert!(text.contains("show_files = false"));
        assert_eq!(store.load().unwrap(), Some(hidden));
        let defaults = load_text("version = 1\n").unwrap().unwrap();
        assert!(defaults.show_dashboard);
        assert!(defaults.show_files);
    }

    #[test]
    fn author_photos_choice_round_trips_and_defaults_to_on() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let off = UserSettings::default().with_author_photos(false);
        store.save(&off).unwrap();
        assert!(
            fs::read_to_string(store.path())
                .unwrap()
                .contains("author_photos = false")
        );
        assert_eq!(store.load().unwrap(), Some(off));
        let older = load_text("version = 1\ntheme = \"dark\"\n")
            .unwrap()
            .unwrap();
        assert!(older.author_photos);
    }

    #[test]
    fn status_bar_size_choices_round_trip_and_default_to_shown() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        let hidden = UserSettings::default()
            .with_status_repository_size(false)
            .with_status_directory_size(false);
        store.save(&hidden).unwrap();
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("status_repository_size = false"));
        assert!(text.contains("status_directory_size = false"));
        assert_eq!(store.load().unwrap(), Some(hidden));
        let older = load_text("version = 1\ntheme = \"dark\"\n")
            .unwrap()
            .unwrap();
        assert!(older.status_repository_size);
        assert!(older.status_directory_size);
    }

    #[test]
    fn every_ai_agent_choice_round_trips_in_lowercase() {
        let choices = std::iter::once(None).chain(AiAgent::ALL.into_iter().map(Some));
        for agent in choices {
            let dir = TempDir::new().unwrap();
            let store = store_in(&dir);
            let saved = UserSettings::default().with_ai_agent(agent);
            store.save(&saved).unwrap();
            assert_eq!(store.load().unwrap(), Some(saved));
        }
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        store
            .save(&UserSettings::default().with_ai_agent(Some(AiAgent::OpenCode)))
            .unwrap();
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("ai_agent = \"opencode\""), "{text}");
    }

    #[test]
    fn missing_or_unknown_ai_agent_loads_as_none() {
        let older = load_text("version = 1\ntheme = \"dark\"\n").unwrap();
        assert_eq!(older.map(|s| s.ai_agent), Some(None));
        let unknown = load_text("ai_agent = \"hal9000\"\n").unwrap();
        assert_eq!(unknown.map(|s| s.ai_agent), Some(None));
    }

    #[test]
    fn missing_file_loads_as_nothing_saved() {
        let dir = TempDir::new().unwrap();
        assert_eq!(store_in(&dir).load().unwrap(), None);
    }

    #[test]
    fn every_theme_round_trips_and_creates_parent_dirs() {
        for theme in [
            ThemePreference::System,
            ThemePreference::Dark,
            ThemePreference::Light,
        ] {
            let dir = TempDir::new().unwrap();
            let store = store_in(&dir);
            store.save(&settings(theme)).unwrap();
            assert_eq!(store.load().unwrap(), Some(settings(theme)));
        }
    }

    #[test]
    fn every_language_round_trips() {
        for language in Language::ALL {
            let dir = TempDir::new().unwrap();
            let store = store_in(&dir);
            let saved = settings(ThemePreference::Dark).with_language(language);
            store.save(&saved).unwrap();
            assert_eq!(store.load().unwrap(), Some(saved));
        }
    }

    #[test]
    fn writes_language_as_its_bcp47_code() {
        for language in Language::ALL {
            let dir = TempDir::new().unwrap();
            let store = store_in(&dir);
            store
                .save(&UserSettings::default().with_language(language))
                .unwrap();
            let text = fs::read_to_string(store.path()).unwrap();
            let expected = format!("language = \"{}\"", language.code());
            assert!(text.contains(&expected), "{text}");
        }
    }

    #[test]
    fn unknown_language_falls_back_to_english_us() {
        assert_eq!(
            load_text("version = 1\ntheme = \"dark\"\nlanguage = \"fr\"\n").unwrap(),
            Some(settings(ThemePreference::Dark))
        );
    }

    #[test]
    fn files_without_language_load_as_english_us() {
        let loaded = load_text("version = 1\ntheme = \"light\"\n").unwrap();
        assert_eq!(loaded.map(|s| s.language), Some(Language::EnglishUs));
    }

    #[test]
    fn every_startup_view_round_trips() {
        for startup in [StartupView::WelcomeScreen, StartupView::LatestRepository] {
            let dir = TempDir::new().unwrap();
            let store = store_in(&dir);
            let saved = UserSettings::default().with_startup_view(startup);
            store.save(&saved).unwrap();
            assert_eq!(store.load().unwrap(), Some(saved));
        }
    }

    #[test]
    fn startup_view_is_written_in_kebab_case_and_unknown_values_fall_back() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        store
            .save(&UserSettings::default().with_startup_view(StartupView::LatestRepository))
            .unwrap();
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("startup = \"latest-repository\""), "{text}");
        let loaded = load_text("startup = \"splash\"\n").unwrap();
        assert_eq!(loaded.map(|s| s.startup), Some(StartupView::WelcomeScreen));
    }

    #[test]
    fn writes_versioned_human_readable_file() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        store.save(&settings(ThemePreference::Dark)).unwrap();
        let text = fs::read_to_string(store.path()).unwrap();
        assert!(text.contains("version = 1"), "{text}");
        assert!(text.contains("theme = \"dark\""), "{text}");
    }

    #[test]
    fn save_replaces_previous_settings_without_leaving_temp_file() {
        let dir = TempDir::new().unwrap();
        let store = store_in(&dir);
        store.save(&settings(ThemePreference::Dark)).unwrap();
        store.save(&settings(ThemePreference::Light)).unwrap();
        assert_eq!(
            store.load().unwrap(),
            Some(settings(ThemePreference::Light))
        );
        assert!(!store.temp_path().exists());
    }

    #[test]
    fn malformed_file_is_an_error() {
        assert!(load_text("theme = [unclosed").is_err());
    }

    #[test]
    fn unknown_theme_falls_back_to_system() {
        assert_eq!(
            load_text("version = 1\ntheme = \"sepia\"\n").unwrap(),
            Some(settings(ThemePreference::System))
        );
    }

    #[test]
    fn missing_keys_take_defaults() {
        assert_eq!(load_text("").unwrap(), Some(UserSettings::default()));
        assert_eq!(
            load_text("theme = \"light\"\n").unwrap(),
            Some(settings(ThemePreference::Light))
        );
    }

    #[test]
    fn unreadable_path_is_an_error() {
        // A directory at the file's path cannot be read as text.
        let dir = TempDir::new().unwrap();
        assert!(TomlSettingsStore::new(dir.path()).load().is_err());
    }

    #[test]
    fn failed_save_reports_error_and_cleans_up() {
        // The target path is an existing non-empty directory, so the rename fails.
        let dir = TempDir::new().unwrap();
        let target = dir.path().join("settings.toml");
        fs::create_dir_all(target.join("occupied")).unwrap();
        let store = TomlSettingsStore::new(&target);
        assert!(store.save(&settings(ThemePreference::Dark)).is_err());
        assert!(!store.temp_path().exists());
    }

    #[test]
    fn in_memory_store_keeps_last_saved_settings() {
        let store = InMemorySettingsStore::default();
        assert_eq!(store.load().unwrap(), None);
        store.save(&settings(ThemePreference::Light)).unwrap();
        assert_eq!(
            store.load().unwrap(),
            Some(settings(ThemePreference::Light))
        );
    }

    #[test]
    fn integrates_with_settings_use_cases() {
        let dir = TempDir::new().unwrap();
        let store: Arc<dyn SettingsStore> = Arc::new(store_in(&dir));
        let load = LoadSettings::new(Arc::clone(&store));
        assert_eq!(load.execute().unwrap(), UserSettings::default());
        SaveSettings::new(store)
            .execute(&settings(ThemePreference::Dark))
            .unwrap();
        assert_eq!(load.execute().unwrap(), settings(ThemePreference::Dark));
    }
}
