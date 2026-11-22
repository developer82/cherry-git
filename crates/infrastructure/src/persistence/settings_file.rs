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
//! ai_agent = "claude"   # "none" | "claude" | "codex" | "gemini" | "copilot" | "opencode" | "qwen"
//!                       # | "amp" | "crush" | "hermes" | "kimi" | "cline"
//! ```
//!
//! Missing keys take their defaults and unknown values fall back to the
//! default (`"system"` theme, `"en-US"` language, `"none"` AI agent), so hand-edited, older, or
//! newer files still load. `language`, `startup`, and `author_photos` were
//! added without a version bump: they are optional, so files written before
//! they existed load unchanged (`author_photos` defaults to `true`).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use cherry_git_application::{SettingsStore, SettingsStoreError};
use cherry_git_domain::{AiAgent, Language, StartupView, ThemePreference, UserSettings};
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
    #[serde(default)]
    ai_agent: AiAgentEntry,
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
            ai_agent: settings.ai_agent.into(),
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
            ai_agent: file.ai_agent.into(),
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
        Ok(*self.settings.lock().map_err(|_| "settings lock poisoned")?)
    }

    fn save(&self, settings: &UserSettings) -> Result<(), SettingsStoreError> {
        *self.settings.lock().map_err(|_| "settings lock poisoned")? = Some(*settings);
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
