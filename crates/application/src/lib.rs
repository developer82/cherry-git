//! Application layer: use cases, queries, and ports.
//!
//! Ports are traits describing capabilities the application needs.
//! Concrete implementations live in `cherry-git-infrastructure` and are
//! injected by the composition root (`cherry-git` app crate).

pub mod commands;
pub mod errors;
pub mod ports;
pub mod queries;
pub mod state;

#[cfg(test)]
mod test_support;

pub use commands::about::{CopySystemReport, LogFolderError, OpenLogFolder, OpenProjectLink};
pub use commands::agent_chat::{
    ChatHistory, ChatSession, MAX_COMMAND_OUTPUT_CHARS, RunAgentCommand,
};
pub use commands::ask_side_agent::{
    AskSideAgent, SIDE_AGENT_TIMEOUT, SideAgentOutcome, SideAgentRequest,
};
pub use commands::ask_terminal_assist::{
    ASSIST_TIMEOUT, AskTerminalAssist, AssistOutcome, AssistRequest, MAX_OUTPUT_LINES,
};
pub use commands::bookmarks::ManageBookmarks;
pub use commands::branch_operations::{
    CreateBranch, DeleteBranch, DeleteRemoteBranch, Merge, Rebase, RemoteBranchRef,
};
pub use commands::branch_profiles::{BranchProfileChange, ChangeBranchProfiles, NewBranchProfile};
pub use commands::clear_cache::{CacheScope, ClearCache};
pub use commands::clone_repository::CloneRepository;
pub use commands::commit_operations::{
    ArchiveCommit, CherryPick, CreatePatch, CreateTag, CreateWorktree, PushTag, PushTagOutcome,
    RemoveWorktree, ResetBranch, RevertCommit, archive_file_name, patch_file_name,
    worktree_folder_name,
};
pub use commands::conflicts::{AbortOperation, FinishConflicts, Resolution, ResolveConflict};
pub use commands::description_links::{ChangeDescriptionLinks, DescriptionLinkChange};
pub use commands::draft_commit_message::{
    DRAFT_TIMEOUT, DraftCommitMessage, DraftError, DraftOutcome, DraftRequest,
};
pub use commands::file_entries::{FileEntryError, ManageFileEntries, PasteMode, PasteSource};
pub use commands::initialize_repository::InitializeRepository;
pub use commands::manage_recent_repositories::{ManageRecentRepositories, RecentChange};
pub use commands::open_folder::OpenFolder;
pub use commands::open_link::OpenLink;
pub use commands::open_repository::{DEFAULT_HISTORY_LIMIT, OpenRepository, OpenedRepository};
pub use commands::open_terminal::OpenTerminal;
pub use commands::remote_operations::AddRemote;
pub use commands::repository_icon::{RemoveRepositoryIcon, SetRepositoryIcon};
pub use commands::repository_settings::{
    EnableSharedSettings, SetEditorProperty, SetSharedGitSetting, SetSharedSettingsApplied,
    SharedSettingsPorts,
};
pub use commands::save_file::SaveFile;
pub use commands::save_settings::SaveSettings;
pub use commands::stash::{ApplyStash, DropStash, PopStash, StashChanges};
pub use commands::switch_branch::{SwitchBranch, SwitchOutcome};
pub use commands::sync::{BackgroundFetch, Fetch, Pull, PullOutcome, Push, PushOutcome};
pub use commands::tag_folders::{ChangeTagFolders, TagFolderChange};
pub use commands::updates::{CheckForUpdates, DownloadUpdate, InstallUpdate, LoadPendingUpdate};
pub use commands::window_state::RememberWindowState;
pub use commands::working_copy::{ApplyHunk, ChangeFiles, CommitChanges, Committed, FileAction};
pub use errors::{ApplicationError, ChangesProblem};
pub use ports::about::{LicenseCatalog, LogLocation, ReleaseNotesSource, SystemInfoProvider};
pub use ports::agent_detector::AgentDetector;
pub use ports::app_cache::{AppCache, AppCacheError, CacheCategory, CacheUsage};
pub use ports::avatar_cache::{AvatarCache, AvatarCacheError, CachedAvatar, CachedAvatarEntry};
pub use ports::avatar_provider::{AvatarLookup, AvatarProvider, AvatarRequest};
pub use ports::bookmark_store::{BookmarkStore, BookmarkStoreError};
pub use ports::branch_checkout::BranchCheckout;
pub use ports::cancellation::CancellationToken;
pub use ports::chat_store::{
    ChatSessionId, ChatSessionSummary, ChatStore, ChatStoreError, SavedChat, SavedSession,
};
pub use ports::clipboard::{Clipboard, ClipboardError};
pub use ports::code_surface::{
    CaptureListener, CodeConflicts, CodeContent, CodeDiff, CodeDocument, CodeMedia, CodeSurface,
    CodeSurfaceCommand, CodeSurfaceEvent, CodeSurfaceListener, EditCommand, MediaRole, MediaSide,
    SurfaceBlameLine, SurfaceBounds, SurfaceConflict, SurfaceHunk, SurfaceImage, SurfaceShortcut,
    SurfaceTheme,
};
pub use ports::command_runner::{CommandExit, CommandRunError, CommandRunner};
pub use ports::conflict_resolution::ConflictResolution;
pub use ports::credential_prompt::{CredentialKind, CredentialPrompt, CredentialRequest};
pub use ports::diff_sides::{DiffSides, FileVersions};
pub use ports::disk_usage::{DiskUsageError, RepositoryDiskUsage};
pub use ports::file_entries::FileEntries;
pub use ports::file_history::FileHistorySource;
pub use ports::file_picker::{ImageFilePicker, PickFileFuture};
pub use ports::folder_opener::{FolderOpenError, FolderOpener};
pub use ports::folder_picker::{FolderPicker, PickFolderFuture};
pub use ports::font_catalog::{FontCatalog, FontCatalogError};
pub use ports::git_activity::{GitActivityObserver, GitCommandRecord};
pub use ports::git_repository::{GitError, GitRepository};
pub use ports::icon_images::{IconImageError, IconImages, SourceImage};
pub use ports::local_clock::LocalClock;
pub use ports::recent_repositories_store::{RecentRepositoriesStore, RecentRepositoriesStoreError};
pub use ports::remote_locator::RemoteLocator;
pub use ports::remote_sync::{PullConfig, PushConfig, PushDestination, RemoteSync};
pub use ports::repository_cloner::RepositoryCloner;
pub use ports::repository_config::{ConfigEntry, ConfigScope, RepositoryConfig, ScopedEntry};
pub use ports::repository_files::{RepositoryFileError, RepositoryFiles};
pub use ports::repository_initializer::RepositoryInitializer;
pub use ports::repository_insights::RepositoryInsightsSource;
pub use ports::repository_listing::RepositoryListing;
pub use ports::repository_operations::{BranchDeletion, IntegrationResult, RepositoryOperations};
pub use ports::repository_watcher::{
    RepositoryWatcher, WatchError, WatchEvent, WatchGuard, WatchSink,
};
pub use ports::save_file_picker::{PickSaveFuture, SaveFilePicker, SaveFilter};
pub use ports::settings_store::{SettingsStore, SettingsStoreError};
pub use ports::syntax_highlighter::SyntaxHighlighter;
pub use ports::system_notifier::{NotificationClickListener, SystemNotification, SystemNotifier};
pub use ports::terminal::{
    AgentLaunch, TerminalActivity, TerminalChangeListener, TerminalError, TerminalLaunch,
    TerminalLauncher, TerminalProgram, TerminalSession,
};
pub use ports::terminal_assistant::{
    AgentActivity, AgentError, AgentQuestion, AgentSandbox, TerminalAssistant, ToolAccess,
};
pub use ports::updates::{
    DownloadProgress, PendingUpdateStore, ReleaseFeed, UpdateDownloader, UpdateError,
    UpdateInstaller,
};
pub use ports::url_opener::{UrlOpenError, UrlOpener};
pub use ports::user_identity::UserIdentity;
pub use ports::wall_clock::WallClock;
pub use ports::window_activity::WindowActivity;
pub use ports::window_state_store::{WindowStateStore, WindowStateStoreError};
pub use ports::working_copy::{CommitOptions, WorkingCopy};
pub use queries::about::{
    AboutInfo, LicenseOverview, LoadAboutInfo, LoadLicenses, LoadReleaseNotes,
};
pub use queries::branch_profiles::{BranchProfilesSnapshot, LoadBranchProfiles};
pub use queries::cache_usage::LoadCacheUsage;
pub use queries::change_details::{LoadChangeDetails, LoadFileDiff};
pub use queries::conflicts::{ConflictFileContent, LoadConflictFile, LoadConflicts};
pub use queries::description_links::{DescriptionLinksSnapshot, LoadDescriptionLinks};
pub use queries::diff_texts::{
    DiffTexts, DiffTextsError, DiffVersions, LoadDiffTexts, MediaVersion, MediaVersions,
};
pub use queries::file_history::{
    COMPARE_DEADLINE, CompareFile, FILE_HISTORY_PAGE, FileHistoryError, LoadFileBlame,
    LoadFileHistory, ReadFileVersion, ResolvePreviousRevision,
};
pub use queries::file_tree::LoadFileTree;
pub use queries::greeting::{CurrentDayPeriod, LoadUserDisplayName};
pub use queries::head_file::{HeadFile, HeadFileError};
pub use queries::insights::{
    BuildDashboard, INSIGHT_COMMIT_LIMIT, LoadCodeOwnership, LoadInsightData, OWNERSHIP_FILE_LIMIT,
};
pub use queries::installed_agents::DetectInstalledAgents;
pub use queries::list_fonts::{FontCatalogSnapshot, ListFonts};
pub use queries::load_settings::LoadSettings;
pub use queries::open_file::{FileEditError, OpenFile};
pub use queries::prepare_branch_deletion::PrepareBranchDeletion;
pub use queries::prepare_branch_switch::{PrepareBranchSwitch, SwitchCheck};
pub use queries::prepare_push::{PreparePush, PushTargets};
pub use queries::readme::{FindReadme, LoadReadme};
pub use queries::recent_repositories::{
    LoadRecentBranches, LoadRecentRepositories, LoadRecentRepositoryDetails,
    RecentRepositoryDetails,
};
pub use queries::remote_file_url::{LocateRemoteFile, RemoteFileTarget, RemoteFileUrlError};
pub use queries::repository_icon::{LoadRepositoryIcon, PrepareIconSource};
pub use queries::repository_settings::{
    EditorPropertyState, GitSettingState, LoadEditorRules, LoadRepositorySettings, LoadTagFolders,
    RepositorySettingsSnapshot, SharedFiles, TagFoldersSnapshot, UnreviewedKey,
};
pub use queries::repository_size::{LoadRepositorySize, RepositorySize, SizeMetrics};
pub use queries::resolve_avatar::ResolveAvatar;
pub use queries::window_state::LoadWindowState;
pub use queries::working_copy::LoadWorkingCopy;
pub use state::agent_hooks::{
    AgentHookFeed, AgentHookListener, AgentReport, MAX_PENDING_AGENT_REPORTS,
};
pub use state::git_activity::{
    DEFAULT_GIT_ACTIVITY_CAPACITY, GitActivityFeed, GitActivityListener,
};
pub use state::update_phase::UpdatePhase;
