//! Infrastructure layer: concrete implementations of application ports.
//!
//! Platform-specific code belongs under a `platform` module with
//! `#[cfg(target_os = ...)]` submodules (see AGENTS.md §6).

pub mod about;
pub mod agents;
pub mod askpass;
pub mod avatars;
pub mod cache;
pub mod clipboard;
pub mod dialogs;
pub mod filesystem;
pub mod folder_opener;
pub mod fonts;
pub mod git;
pub mod highlighting;
pub mod identity;
pub mod images;
pub mod logging;
pub mod networking;
pub mod notifications;
pub mod persistence;
pub mod platform;
pub mod shell_commands;
pub mod terminal;
pub mod updates;
pub mod url_opener;
pub mod webview;

pub use about::{BundledLicenseCatalog, BundledReleaseNotes, FileLogLocation, SystemInfoAdapter};
pub use agents::{CliAgentDetector, CliTerminalAssistant};
pub use askpass::{AskpassEnvironment, AskpassServer};
pub use avatars::avatar_providers;
pub use cache::{AppCacheDirectory, FileAvatarCache};
pub use clipboard::SystemClipboard;
pub use dialogs::{RfdFolderPicker, RfdImagePicker, RfdSaveFilePicker};
pub use filesystem::{
    FsFileEntries, FsRepositoryDiskUsage, FsRepositoryFiles, NotifyRepositoryWatcher,
};
pub use folder_opener::SystemFolderOpener;
pub use fonts::SystemFontCatalog;
pub use git::GitCli;
pub use highlighting::SyntectHighlighter;
pub use identity::{SystemLocalClock, SystemUserIdentity, SystemWallClock};
pub use images::ImageIconImages;
pub use logging::RotatingLogFile;
pub use networking::UreqHttpClient;
pub use notifications::DesktopNotifier;
pub use persistence::{
    InMemoryBookmarkStore, InMemoryChatStore, InMemoryRecentRepositoriesStore,
    InMemorySettingsStore, InMemoryWindowStateStore, JsonChatStore, TomlBookmarkStore,
    TomlPendingUpdateStore, TomlRecentRepositoriesStore, TomlSettingsStore, TomlWindowStateStore,
};
pub use shell_commands::ShellCommandRunner;
pub use terminal::PtyTerminalLauncher;
pub use updates::{GitHubReleaseFeed, HttpUpdateDownloader, SystemUpdateInstaller};
pub use url_opener::SystemUrlOpener;
pub use webview::WebviewSurface;
