//! Service construction and logging initialization.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use cherry_git_application::AgentHookFeed;
use cherry_git_application::{
    AbortOperation, AddRemote, ApplyStash, AskSideAgent, AskTerminalAssist, BackgroundFetch,
    BranchCheckout, BuildDashboard, ChatHistory, ChatStore, ClearCache, Clipboard,
    ConflictResolution, CreateBranch, CurrentDayPeriod, DetectInstalledAgents, DropStash, Fetch,
    FinishConflicts, GitActivityFeed, GitRepository, ListFonts, LoadCacheUsage, LoadChangeDetails,
    LoadCodeOwnership, LoadConflictFile, LoadConflicts, LoadFileDiff, LoadInsightData,
    LoadRecentBranches, LoadRecentRepositories, LoadRecentRepositoryDetails, LoadRepositorySize,
    LoadSettings, LoadUserDisplayName, LoadWindowState, ManageRecentRepositories, Merge,
    OpenRepository, OpenTerminal, PopStash, PrepareBranchSwitch, Pull, Push, Rebase,
    RecentRepositoriesStore, RememberWindowState, RemoteSync, RepositoryOperations, ResolveAvatar,
    ResolveConflict, RunAgentCommand, SaveSettings, SettingsStore, StashChanges, SwitchBranch,
    WallClock, WindowStateStore,
};
use cherry_git_application::{
    ApplyHunk, ChangeFiles, CommitChanges, DraftCommitMessage, FileEntries, FolderOpener,
    LoadWorkingCopy, LocateRemoteFile, ManageFileEntries, RemoteLocator, RepositoryWatcher,
    TerminalAssistant, WorkingCopy,
};
use cherry_git_application::{
    ArchiveCommit, BookmarkStore, CherryPick, CloneRepository, CreatePatch, CreateTag,
    CreateWorktree, DeleteBranch, DeleteRemoteBranch, ManageBookmarks, PrepareBranchDeletion,
    PreparePush, PushTag, RemoveWorktree, ResetBranch, RevertCommit,
};
use cherry_git_application::{
    ChangeBranchProfiles, ChangeDescriptionLinks, ChangeTagFolders, EnableSharedSettings,
    IconImages, LoadBranchProfiles, LoadDescriptionLinks, LoadEditorRules, LoadRepositoryIcon,
    LoadRepositorySettings, LoadTagFolders, PrepareIconSource, RemoveRepositoryIcon,
    RepositoryConfig, RepositoryFiles, SetEditorProperty, SetRepositoryIcon, SetSharedGitSetting,
    SetSharedSettingsApplied, SharedSettingsPorts,
};
use cherry_git_application::{
    CheckForUpdates, DownloadUpdate, InstallUpdate, LoadPendingUpdate, PendingUpdateStore,
    UpdateDownloader, UpdateInstaller,
};
use cherry_git_application::{CodeSurface, LoadDiffTexts};
use cherry_git_application::{
    CompareFile, FileHistorySource, LoadFileBlame, LoadFileHistory, ReadFileVersion,
};
use cherry_git_application::{
    CopySystemReport, LoadAboutInfo, LoadLicenses, LoadReleaseNotes, LogLocation, OpenLogFolder,
    OpenProjectLink,
};
use cherry_git_application::{FindReadme, LoadReadme, OpenFolder, OpenLink, UrlOpener};
use cherry_git_application::{
    HeadFile, LoadFileTree, OpenFile, RepositoryListing, SaveFile, SyntaxHighlighter,
};
use cherry_git_application::{InitializeRepository, RepositoryInitializer};
use cherry_git_domain::{
    AppMetadata, AppVersion, BuildInfo, Display, ProjectLinks, RecentRepositories, ShellKind,
    UserSettings, initial_window_geometry,
};
use cherry_git_gui::{
    AboutServices, ActivationSource, ChangesServices, ConflictServices, DashboardServices,
    FileEditorServices, FileViewServices, FilesServices, GreetingServices, GuiCredentialPrompt,
    GuiServices, MenuBarPlacement, NotificationServices, OperationServices, PlacementListener,
    PlacementSource, ReadmeServices, RecentHistoryServices, RepoIconServices, RepoSettingsServices,
    RepositoryServices, SideAgentServices, StorageServices, TerminalServices, UpdateServices,
    WindowFrame,
};
use cherry_git_gui::{CodeServices, CodeSurfaceSource};
use cherry_git_infrastructure::WebviewSurface;
use cherry_git_infrastructure::agents::{AgentReportEnvironment, AgentReportServer};
use cherry_git_infrastructure::filesystem::{
    bookmarks_file_path, cache_dir_path, chats_dir_path, recent_repositories_file_path,
    settings_file_path, window_state_file_path,
};
use cherry_git_infrastructure::platform::{
    self, DisplayRequests, WindowEvents, WindowFrameSupport,
};
use cherry_git_infrastructure::{
    AppCacheDirectory, AskpassEnvironment, AskpassServer, CliAgentDetector, CliTerminalAssistant,
    FsFileEntries, FsRepositoryDiskUsage, FsRepositoryFiles, GitCli, ImageIconImages,
    InMemoryBookmarkStore, InMemoryChatStore, InMemoryRecentRepositoriesStore,
    InMemorySettingsStore, InMemoryWindowStateStore, JsonChatStore, NotifyRepositoryWatcher,
    PtyTerminalLauncher, RfdFolderPicker, RfdImagePicker, RfdSaveFilePicker, ShellCommandRunner,
    SyntectHighlighter, SystemClipboard, SystemFolderOpener, SystemFontCatalog, SystemLocalClock,
    SystemUrlOpener, SystemUserIdentity, SystemWallClock, TomlBookmarkStore,
    TomlRecentRepositoriesStore, TomlSettingsStore, TomlWindowStateStore, UreqHttpClient,
    avatar_providers,
};
use cherry_git_infrastructure::{
    BundledLicenseCatalog, BundledReleaseNotes, FileLogLocation, RotatingLogFile, SystemInfoAdapter,
};
use cherry_git_infrastructure::{
    GitHubReleaseFeed, HttpUpdateDownloader, SystemUpdateInstaller, TomlPendingUpdateStore,
};
use cherry_git_shared::constants::{
    APP_ID, APP_NAME, COPYRIGHT_HOLDER, COPYRIGHT_YEAR, RELEASES_REPOSITORY, WEBSITE_URL,
};
use tracing_subscriber::EnvFilter;

/// Environment variable controlling the log filter (e.g. `debug`, `cherry_git=trace`).
pub const LOG_ENV_VAR: &str = "CHERRY_GIT_LOG";

/// Log filter used when [`LOG_ENV_VAR`] is unset or invalid.
pub const DEFAULT_LOG_FILTER: &str = "info";

/// Application services shared with the GUI.
pub struct Services {
    /// Query for the user's saved settings.
    pub load_settings: LoadSettings,
    /// Command saving the user's settings.
    pub save_settings: SaveSettings,
    /// Query for the recently used repositories.
    pub load_recent_repositories: LoadRecentRepositories,
    /// Repository use cases.
    pub repositories: RepositoryServices,
    /// Clones repositories.
    pub clone_repository: CloneRepository,
    /// Welcome screen greeting queries.
    pub greeting: GreetingServices,
    /// Author photo lookups.
    pub resolve_avatar: ResolveAvatar,
    /// Cache size and clearing use cases.
    pub storage: StorageServices,
    /// Measures the open repository's sizes for the status bar.
    pub load_repository_size: LoadRepositorySize,
    /// Reads both versions of changed files for the embedded code editor.
    pub diff_texts: LoadDiffTexts,
    /// The clipboard of the embedded code editor.
    pub clipboard: Arc<dyn Clipboard>,
    /// Terminal sessions, clipboard, and the Git output feed.
    pub terminal: TerminalServices,
    /// Finds the installed AI agents.
    pub detect_agents: DetectInstalledAgents,
    /// Lists the installed fonts for the interface font setting.
    pub list_fonts: ListFonts,
    /// The toolbar's repository operations.
    pub operations: OperationServices,
    /// Conflict resolution and finishing operations.
    pub conflicts: ConflictServices,
    /// The Changes screen: staging, discarding, and committing.
    pub changes: ChangesServices,
    /// Notices files changed outside the app.
    pub watcher: Arc<dyn RepositoryWatcher>,
    /// The agent chat.
    pub side_agent: SideAgentServices,
    /// Repository settings and tag folders.
    pub repo_settings: RepoSettingsServices,
    /// The repository icon.
    pub repo_icon: RepoIconServices,
    /// The Settings dialog's History page.
    pub recent_history: RecentHistoryServices,
    /// The Dashboard screen's insights.
    pub dashboard: DashboardServices,
    /// The Readme screen.
    pub readme: ReadmeServices,
    /// The sidebar's file tree and the quick editor.
    pub files: FilesServices,
    /// Shows the repository folder in the system file manager.
    pub open_folder: OpenFolder,
    /// The in-app credential prompt (answered in the window).
    pub credential_prompt: Arc<GuiCredentialPrompt>,
    /// Checks for, downloads, and installs application updates.
    pub updates: UpdateServices,
    /// The About dialog's details and actions.
    pub about: AboutServices,
    /// Serves credential prompts to git's askpass helper; must stay alive
    /// while the window is open. `None` if it could not start (git then
    /// relies on credential helpers and ssh-agent only).
    pub askpass: Option<AskpassServer>,
    /// Receives progress reports of agents running in terminal tabs; must
    /// stay alive while the window is open. `None` if it could not start
    /// (agent states are then guessed from their terminals).
    pub agent_reports: Option<AgentReportServer>,
}

impl Services {
    /// The services the GUI needs, with the native folder and image
    /// choosers. Call on the UI thread.
    #[must_use]
    pub fn into_gui_services(self) -> GuiServices {
        GuiServices {
            save_settings: self.save_settings,
            repositories: self.repositories,
            folder_picker: Rc::new(RfdFolderPicker),
            clone_repository: self.clone_repository,
            greeting: self.greeting,
            resolve_avatar: self.resolve_avatar,
            storage: self.storage,
            load_repository_size: self.load_repository_size,
            terminal: self.terminal,
            detect_agents: self.detect_agents,
            list_fonts: self.list_fonts,
            operations: self.operations,
            conflicts: self.conflicts,
            changes: self.changes,
            watcher: self.watcher,
            credential_prompt: self.credential_prompt,
            side_agent: self.side_agent,
            repo_settings: self.repo_settings,
            repo_icon: self.repo_icon,
            recent_history: self.recent_history,
            image_picker: Rc::new(RfdImagePicker),
            save_picker: Rc::new(RfdSaveFilePicker),
            dashboard: self.dashboard,
            readme: self.readme,
            files: self.files,
            open_folder: self.open_folder,
            updates: self.updates,
            about: self.about,
            code: CodeServices {
                create: code_surface_source(self.clipboard),
                texts: self.diff_texts,
            },
            notifications: NotificationServices {
                notifier: Arc::new(cherry_git_infrastructure::DesktopNotifier::new()),
                bring_to_front: Box::new(platform::bring_window_to_front),
            },
        }
    }
}

/// Constructs concrete adapters and application services; `log_folder`
/// is where logs are written (see [`init_logging`]).
#[must_use]
pub fn build_services(log_folder: Option<PathBuf>) -> Services {
    let settings_store = settings_store(settings_file_path());
    let recent_store = recent_repositories_store(recent_repositories_file_path());
    let git_activity = Arc::new(GitActivityFeed::default());
    let credential_prompt = GuiCredentialPrompt::new();
    let (askpass, askpass_environment) = start_askpass(&credential_prompt);
    let agent_feed = Arc::new(AgentHookFeed::new());
    let (agent_reports, agent_report_environment) = start_agent_reports(&agent_feed);
    let git_cli = || {
        let git = GitCli::new().with_activity(Arc::clone(&git_activity) as _);
        match &askpass_environment {
            Some(environment) => git.with_askpass(environment.clone()),
            None => git,
        }
    };
    let git: Arc<dyn GitRepository> = Arc::new(git_cli());
    let checkout: Arc<dyn BranchCheckout> = Arc::new(git_cli());
    let cache = app_cache_directory(cache_dir_path());
    let shell_integration = cache.root().join(SHELL_INTEGRATION_DIR);
    let updates = update_services(&cache.root().join(UPDATES_DIR), update_repository());
    let clipboard: Arc<dyn Clipboard> = Arc::new(SystemClipboard::new());
    Services {
        load_settings: LoadSettings::new(Arc::clone(&settings_store)),
        save_settings: SaveSettings::new(settings_store),
        load_recent_repositories: LoadRecentRepositories::new(Arc::clone(&recent_store)),
        repositories: repository_services(
            git,
            checkout,
            Arc::new(git_cli()),
            Arc::clone(&recent_store),
            Arc::clone(&clipboard),
        ),
        clone_repository: CloneRepository::new(Arc::new(git_cli())),
        greeting: greeting_services(git_cli()),
        resolve_avatar: resolve_avatar(&cache),
        storage: storage_services(cache),
        load_repository_size: LoadRepositorySize::new(Arc::new(FsRepositoryDiskUsage)),
        side_agent: side_agent_services(
            Arc::new(git_cli()),
            Arc::clone(&clipboard),
            askpass_environment.clone(),
            chats_dir_path(),
        ),
        diff_texts: LoadDiffTexts::new(
            Arc::new(git_cli()),
            Arc::new(git_cli()),
            Arc::new(FsRepositoryFiles::new()),
        ),
        clipboard: Arc::clone(&clipboard),
        terminal: terminal_services(
            Arc::clone(&git_activity),
            Arc::clone(&clipboard),
            shell_integration,
            AgentReports {
                feed: agent_feed,
                environment: agent_report_environment,
            },
        ),
        detect_agents: DetectInstalledAgents::new(Arc::new(CliAgentDetector::new())),
        list_fonts: ListFonts::new(Arc::new(SystemFontCatalog::new())),
        operations: operation_services(
            Arc::new(git_cli()),
            Arc::new(git_cli()),
            bookmark_store(bookmarks_file_path()),
        ),
        conflicts: conflict_services(Arc::new(git_cli()), Arc::new(git_cli())),
        changes: changes_services(
            Arc::new(git_cli()),
            Arc::clone(&clipboard),
            Arc::new(CliTerminalAssistant::new()),
        ),
        watcher: Arc::new(NotifyRepositoryWatcher::new()),
        repo_settings: repo_settings_services(
            Arc::new(git_cli()),
            Arc::new(FsRepositoryFiles::new()),
        ),
        repo_icon: repo_icon_services(
            Arc::new(git_cli()),
            Arc::new(FsRepositoryFiles::new()),
            Arc::new(ImageIconImages::new()),
        ),
        // Not reported to the Git output view: one command per recent
        // repository each time the page is shown.
        recent_history: recent_history_services(Arc::new(GitCli::new()), recent_store),
        // Not reported to the Git output view: the dashboard runs many
        // read-only commands (one blame per file for code ownership).
        dashboard: dashboard_services(Arc::new(GitCli::new())),
        readme: readme_services(
            Arc::new(FsRepositoryFiles::new()),
            Arc::new(SystemUrlOpener::new()),
        ),
        files: files_services(
            &Arc::new(git_cli()),
            Arc::new(FsRepositoryFiles::new()),
            Arc::new(FsFileEntries::new()),
            Arc::new(SyntectHighlighter::new()),
            Arc::clone(&clipboard),
            Arc::new(SystemFolderOpener::new()),
            Arc::new(SystemUrlOpener::new()),
        ),
        open_folder: OpenFolder::new(Arc::new(SystemFolderOpener::new())),
        updates,
        about: about_services(log_folder, Arc::clone(&clipboard)),
        credential_prompt,
        askpass,
        agent_reports,
    }
}

/// The Dashboard screen's insights, read through `source`.
#[must_use]
pub fn dashboard_services(
    source: Arc<dyn cherry_git_application::RepositoryInsightsSource>,
) -> DashboardServices {
    DashboardServices {
        load: LoadInsightData::new(Arc::clone(&source)),
        build: BuildDashboard::new(Arc::new(SystemWallClock), Arc::new(SystemLocalClock)),
        ownership: LoadCodeOwnership::new(source),
    }
}

/// The Readme screen backed by `files` and `opener` (web links).
#[must_use]
pub fn readme_services(
    files: Arc<dyn RepositoryFiles>,
    opener: Arc<dyn UrlOpener>,
) -> ReadmeServices {
    ReadmeServices {
        find: FindReadme::new(Arc::clone(&files)),
        load: LoadReadme::new(files),
        open_link: OpenLink::new(opener),
    }
}

/// The sidebar's file tree (listing files, their changes, and remote web
/// addresses through `git`; its context menu changing files through
/// `entries`, copying paths and web addresses to `clipboard`, and revealing
/// them with `opener`) and the quick editor (reading and saving through
/// `files`, coloring with `highlighter`, and reading committed files for
/// change markers through `git`).
#[must_use]
pub fn files_services<G>(
    git: &Arc<G>,
    files: Arc<dyn RepositoryFiles>,
    entries: Arc<dyn FileEntries>,
    highlighter: Arc<dyn SyntaxHighlighter>,
    clipboard: Arc<dyn Clipboard>,
    opener: Arc<dyn FolderOpener>,
    urls: Arc<dyn UrlOpener>,
) -> FilesServices
where
    G: RepositoryListing
        + WorkingCopy
        + RemoteLocator
        + GitRepository
        + FileHistorySource
        + 'static,
{
    FilesServices {
        tree: LoadFileTree::new(Arc::clone(git) as _, Arc::clone(git) as _),
        view: FileViewServices {
            history: LoadFileHistory::new(Arc::clone(git) as _),
            compare: CompareFile::new(Arc::clone(git) as _, Arc::clone(&files)),
            read: ReadFileVersion::new(Arc::clone(git) as _, Arc::clone(&files)),
            blame: LoadFileBlame::new(Arc::clone(git) as _),
            details: LoadChangeDetails::new(Arc::clone(git) as _),
            diff: LoadFileDiff::new(Arc::clone(git) as _),
            remote_file: LocateRemoteFile::new(Arc::clone(git) as _),
            open_link: OpenLink::new(urls),
            clock: Arc::new(SystemWallClock),
        },
        editor: FileEditorServices {
            open: OpenFile::new(Arc::clone(&files)),
            save: SaveFile::new(files),
            head: HeadFile::new(Arc::clone(git) as _),
            highlighter,
        },
        entries: ManageFileEntries::new(entries),
        clipboard,
        reveal: OpenFolder::new(opener),
        remote_file: LocateRemoteFile::new(Arc::clone(git) as _),
    }
}

/// Repository settings and tag folders backed by `config` and `files`.
#[must_use]
pub fn repo_settings_services(
    config: Arc<dyn RepositoryConfig>,
    files: Arc<dyn RepositoryFiles>,
) -> RepoSettingsServices {
    let ports = SharedSettingsPorts::new(Arc::clone(&config), Arc::clone(&files));
    RepoSettingsServices {
        load_settings: LoadRepositorySettings::new(Arc::clone(&config), Arc::clone(&files)),
        load_tag_folders: LoadTagFolders::new(Arc::clone(&config), Arc::clone(&files)),
        load_description_links: LoadDescriptionLinks::new(Arc::clone(&config), Arc::clone(&files)),
        load_branch_profiles: LoadBranchProfiles::new(config, files),
        enable: EnableSharedSettings::new(ports.clone()),
        set_applied: SetSharedSettingsApplied::new(ports.clone()),
        set_git_setting: SetSharedGitSetting::new(ports.clone()),
        set_editor_property: SetEditorProperty::new(ports.clone()),
        change_tag_folders: ChangeTagFolders::new(ports.clone()),
        change_description_links: ChangeDescriptionLinks::new(ports.clone()),
        change_branch_profiles: ChangeBranchProfiles::new(ports),
    }
}

/// The repository icon backed by `config` (staging), `files`, and
/// `images`.
#[must_use]
pub fn repo_icon_services(
    config: Arc<dyn RepositoryConfig>,
    files: Arc<dyn RepositoryFiles>,
    images: Arc<dyn IconImages>,
) -> RepoIconServices {
    RepoIconServices {
        load: LoadRepositoryIcon::new(Arc::clone(&files), Arc::clone(&images)),
        prepare: PrepareIconSource::new(Arc::clone(&images)),
        set: SetRepositoryIcon::new(Arc::clone(&files), images, Arc::clone(&config)),
        remove: RemoveRepositoryIcon::new(files, config),
    }
}

/// The Settings dialog's History page backed by `git` and `store`.
#[must_use]
pub fn recent_history_services(
    git: Arc<dyn GitRepository>,
    store: Arc<dyn RecentRepositoriesStore>,
) -> RecentHistoryServices {
    RecentHistoryServices {
        manage: ManageRecentRepositories::new(store),
        load_details: LoadRecentRepositoryDetails::new(
            git,
            LoadRepositoryIcon::new(
                Arc::new(FsRepositoryFiles::new()),
                Arc::new(ImageIconImages::new()),
            ),
        ),
    }
}

/// Starts the askpass server answering through `prompt`, with this
/// executable as the helper git runs. Failing is not fatal: credential
/// helpers and ssh-agent keep working.
fn start_askpass(
    prompt: &Arc<GuiCredentialPrompt>,
) -> (Option<AskpassServer>, Option<AskpassEnvironment>) {
    let started = std::env::current_exe()
        .and_then(|program| AskpassServer::start(Arc::clone(prompt) as _, program));
    match started {
        Ok((server, environment)) => (Some(server), Some(environment)),
        Err(error) => {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "credential prompts unavailable"
            );
            (None, None)
        }
    }
}

/// Starts the server receiving agent progress reports into `feed`, with
/// this executable as the helper the agents' hooks run. Failing is not
/// fatal: agent states are then guessed from their terminals.
fn start_agent_reports(
    feed: &Arc<AgentHookFeed>,
) -> (Option<AgentReportServer>, Option<AgentReportEnvironment>) {
    let started = std::env::current_exe()
        .and_then(|program| AgentReportServer::start(Arc::clone(feed), program));
    match started {
        Ok((server, environment)) => (Some(server), Some(environment)),
        Err(error) => {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "agent progress reports unavailable"
            );
            (None, None)
        }
    }
}

/// Where agents in terminal tabs report their progress.
pub struct AgentReports {
    /// Reports go here.
    pub feed: Arc<AgentHookFeed>,
    /// How agents reach the report server (`None`: it is not running).
    pub environment: Option<AgentReportEnvironment>,
}

/// The toolbar's and the commit menu's operations backed by `remote` and
/// `operations`, with bookmarks kept in `bookmarks`.
#[must_use]
pub fn operation_services(
    remote: Arc<dyn RemoteSync>,
    operations: Arc<dyn RepositoryOperations>,
    bookmarks: Arc<dyn BookmarkStore>,
) -> OperationServices {
    OperationServices {
        fetch: Fetch::new(Arc::clone(&remote)),
        background_fetch: BackgroundFetch::new(Arc::clone(&remote)),
        pull: Pull::new(Arc::clone(&remote)),
        push: Push::new(Arc::clone(&remote)),
        prepare_push: PreparePush::new(Arc::clone(&remote)),
        prepare_branch_deletion: PrepareBranchDeletion::new(Arc::clone(&remote)),
        delete_remote_branch: DeleteRemoteBranch::new(Arc::clone(&remote)),
        push_tag: PushTag::new(remote),
        create_tag: CreateTag::new(Arc::clone(&operations)),
        reset: ResetBranch::new(Arc::clone(&operations)),
        revert: RevertCommit::new(Arc::clone(&operations)),
        cherry_pick: CherryPick::new(Arc::clone(&operations)),
        archive: ArchiveCommit::new(Arc::clone(&operations)),
        create_patch: CreatePatch::new(Arc::clone(&operations)),
        create_worktree: CreateWorktree::new(Arc::clone(&operations)),
        remove_worktree: RemoveWorktree::new(Arc::clone(&operations)),
        bookmarks: ManageBookmarks::new(bookmarks),
        create_branch: CreateBranch::new(Arc::clone(&operations)),
        add_remote: AddRemote::new(Arc::clone(&operations)),
        delete_branch: DeleteBranch::new(Arc::clone(&operations)),
        merge: Merge::new(Arc::clone(&operations)),
        rebase: Rebase::new(Arc::clone(&operations)),
        stash: StashChanges::new(Arc::clone(&operations)),
        pop_stash: PopStash::new(Arc::clone(&operations)),
        apply_stash: ApplyStash::new(Arc::clone(&operations)),
        drop_stash: DropStash::new(operations),
    }
}

/// Conflict use cases backed by `conflicts` and `operations`.
#[must_use]
pub fn conflict_services(
    conflicts: Arc<dyn ConflictResolution>,
    operations: Arc<dyn RepositoryOperations>,
) -> ConflictServices {
    ConflictServices {
        load_conflicts: LoadConflicts::new(Arc::clone(&conflicts)),
        load_conflict_file: LoadConflictFile::new(Arc::clone(&conflicts)),
        resolve: ResolveConflict::new(conflicts),
        finish: FinishConflicts::new(Arc::clone(&operations)),
        abort: AbortOperation::new(operations),
    }
}

/// The Changes screen backed by `working_copy`, copying paths to
/// `clipboard`, with AI commit messages written by `assistant`.
#[must_use]
pub fn changes_services(
    working_copy: Arc<dyn WorkingCopy>,
    clipboard: Arc<dyn Clipboard>,
    assistant: Arc<dyn TerminalAssistant>,
) -> ChangesServices {
    ChangesServices {
        load: LoadWorkingCopy::new(Arc::clone(&working_copy)),
        files: ChangeFiles::new(Arc::clone(&working_copy)),
        hunk: ApplyHunk::new(Arc::clone(&working_copy)),
        draft: DraftCommitMessage::new(assistant, Arc::clone(&working_copy)),
        commit: CommitChanges::new(working_copy),
        clipboard,
    }
}

/// The cache directory at `path`, or a `cherry-git` folder in the system
/// temporary directory when the OS provides no cache directory.
#[must_use]
pub fn app_cache_directory(path: Option<PathBuf>) -> AppCacheDirectory {
    let path = path.unwrap_or_else(|| {
        tracing::warn!("no cache directory; caching in the temporary directory");
        std::env::temp_dir().join(APP_ID)
    });
    tracing::debug!(path = %path.display(), "cache directory");
    AppCacheDirectory::new(path)
}

/// Folder inside the cache directory holding downloaded updates and the
/// record of the one waiting to be installed. Clearing the cache deletes
/// both together; the update is then found and downloaded again.
pub const UPDATES_DIR: &str = "updates";

/// File name of the pending-update record inside [`UPDATES_DIR`].
pub const PENDING_UPDATE_FILE_NAME: &str = "pending_update.toml";

/// Environment variable naming another GitHub repository (`owner/name`) to
/// take updates from, for testing updates against a test repository. Read
/// by every build: macOS development builds are not in an app bundle, so
/// update tests need a packaged (release) build. Anyone able to set the
/// app's environment can already run their own program instead.
pub const UPDATE_REPOSITORY_ENV_VAR: &str = "CHERRY_GIT_UPDATE_REPOSITORY";

/// The GitHub repository whose releases update the application.
#[must_use]
pub fn update_repository() -> String {
    choose_update_repository(std::env::var(UPDATE_REPOSITORY_ENV_VAR).ok())
}

/// `override_repository` when it looks like `owner/name`, otherwise the
/// project's own repository.
fn choose_update_repository(override_repository: Option<String>) -> String {
    override_repository
        .filter(|repository| {
            repository.split('/').count() == 2
                && repository.split('/').all(|part| {
                    !part.is_empty()
                        && part
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
                })
        })
        .unwrap_or_else(|| RELEASES_REPOSITORY.to_owned())
}

/// The running version. A version the package manifest cannot express as
/// a semantic version disables updates (nothing is newer).
#[must_use]
pub fn current_version() -> AppVersion {
    parse_current_version(env!("CARGO_PKG_VERSION"))
}

fn parse_current_version(text: &str) -> AppVersion {
    AppVersion::parse(text).unwrap_or_else(|error| {
        tracing::error!(%error, "package version is not a semantic version; updates disabled");
        AppVersion::new(u64::MAX, u64::MAX, u64::MAX)
    })
}

/// The update use cases: releases from GitHub `repository`, downloads
/// kept in `directory`, installed over this copy of the application.
/// Leftovers of an earlier update are removed.
#[must_use]
pub fn update_services(directory: &std::path::Path, repository: String) -> UpdateServices {
    let http = Arc::new(UreqHttpClient::new());
    let installer = SystemUpdateInstaller::for_this_process();
    installer.remove_leftovers();
    let installer: Arc<dyn UpdateInstaller> = Arc::new(installer);
    let downloader: Arc<dyn UpdateDownloader> =
        Arc::new(HttpUpdateDownloader::new(Arc::clone(&http) as _, directory));
    let store: Arc<dyn PendingUpdateStore> = Arc::new(TomlPendingUpdateStore::new(
        directory.join(PENDING_UPDATE_FILE_NAME),
    ));
    let current = current_version();
    UpdateServices {
        check: CheckForUpdates::new(
            Arc::new(GitHubReleaseFeed::new(http, &repository)),
            Arc::clone(&installer),
            current.clone(),
        ),
        download: DownloadUpdate::new(Arc::clone(&downloader), Arc::clone(&store)),
        load_pending: LoadPendingUpdate::new(
            Arc::clone(&downloader),
            Arc::clone(&store),
            current.clone(),
        ),
        install: InstallUpdate::new(downloader, installer, store),
        current_version: current.to_string(),
    }
}

/// The application's identity: name, running version, the build recorded
/// by `build.rs`, and the copyright notice.
#[must_use]
pub fn app_metadata() -> AppMetadata {
    AppMetadata {
        name: APP_NAME.to_owned(),
        version: current_version(),
        build: BuildInfo::new(
            Some(env!("CHERRY_GIT_BUILD_NUMBER")),
            Some(env!("CHERRY_GIT_BUILD_DATE")),
        ),
        copyright_year: COPYRIGHT_YEAR.to_owned(),
        developer: COPYRIGHT_HOLDER.to_owned(),
    }
}

/// The project's links: its website, and its GitHub repository and issues.
#[must_use]
pub fn project_links() -> ProjectLinks {
    ProjectLinks::from_github(RELEASES_REPOSITORY, Some(WEBSITE_URL))
}

/// The About dialog's use cases; logs are in `log_folder` (`None`: not
/// written to files), and the system report is copied to `clipboard`.
#[must_use]
pub fn about_services(log_folder: Option<PathBuf>, clipboard: Arc<dyn Clipboard>) -> AboutServices {
    let non_empty = |value: &str| (!value.is_empty()).then(|| value.to_owned());
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let system = SystemInfoAdapter::new(
        non_empty(env!("CHERRY_GIT_RUSTC_VERSION")),
        non_empty(env!("CHERRY_GIT_SLINT_VERSION")).map(|version| format!("Slint {version}")),
        Some(profile.to_owned()),
    );
    let logs: Arc<dyn LogLocation> = Arc::new(FileLogLocation::new(log_folder));
    let urls: Arc<dyn UrlOpener> = Arc::new(SystemUrlOpener::new());
    AboutServices {
        load_info: LoadAboutInfo::new(
            app_metadata(),
            project_links(),
            Arc::new(system),
            Arc::clone(&logs),
        ),
        load_release_notes: LoadReleaseNotes::new(Arc::new(BundledReleaseNotes::new())),
        load_licenses: LoadLicenses::new(Arc::new(BundledLicenseCatalog::new())),
        copy_report: CopySystemReport::new(clipboard),
        open_log_folder: OpenLogFolder::new(logs, Arc::new(SystemFolderOpener::new())),
        open_link: OpenProjectLink::new(urls),
    }
}

/// Author photo lookups over HTTPS, cached in `cache`.
#[must_use]
pub fn resolve_avatar(cache: &AppCacheDirectory) -> ResolveAvatar {
    let clock: Arc<dyn WallClock> = Arc::new(SystemWallClock);
    ResolveAvatar::new(
        avatar_providers(Arc::new(UreqHttpClient::new()), Arc::clone(&clock)),
        Arc::new(cache.avatar_cache()),
        clock,
    )
}

/// Cache size and clearing use cases for `cache`.
#[must_use]
pub fn storage_services(cache: AppCacheDirectory) -> StorageServices {
    let cache = Arc::new(cache);
    StorageServices {
        load_cache_usage: LoadCacheUsage::new(Arc::clone(&cache) as _),
        clear_cache: ClearCache::new(cache),
    }
}

/// Folder (in the cache) for shell integration scripts.
const SHELL_INTEGRATION_DIR: &str = "shell-integration";

/// The user's shell in pseudo-terminals with shell integration (scripts in
/// `shell_integration`), AI agents in terminal tabs reporting to
/// `agent_reports`, `clipboard`, the Git output feed `git_activity`, and
/// terminal AI assist through the agents' command-line programs.
#[must_use]
pub fn terminal_services(
    git_activity: Arc<GitActivityFeed>,
    clipboard: Arc<dyn Clipboard>,
    shell_integration: PathBuf,
    agent_reports: AgentReports,
) -> TerminalServices {
    let mut launcher = PtyTerminalLauncher::new().with_shell_integration(shell_integration);
    if let Some(environment) = agent_reports.environment {
        launcher = launcher.with_agent_reports(environment);
    }
    TerminalServices {
        open_terminal: OpenTerminal::new(Arc::new(launcher)),
        clipboard,
        git_activity,
        ask_assist: AskTerminalAssist::new(Arc::new(CliTerminalAssistant::new())),
        agent_reports: agent_reports.feed,
    }
}

/// The agent chat: asking the agent through its command-line program
/// (reading commit details with `git`), running approved commands through
/// the user's shell (credentials through `askpass`), copying to
/// `clipboard`, and keeping conversations in `chats` (in memory when the
/// OS reports no data directory).
#[must_use]
pub fn side_agent_services(
    git: Arc<dyn GitRepository>,
    clipboard: Arc<dyn Clipboard>,
    askpass: Option<AskpassEnvironment>,
    chats: Option<PathBuf>,
) -> SideAgentServices {
    let runner = match askpass {
        Some(askpass) => ShellCommandRunner::new().with_askpass(askpass),
        None => ShellCommandRunner::new(),
    };
    let store: Arc<dyn ChatStore> = match chats {
        Some(directory) => Arc::new(JsonChatStore::new(directory)),
        None => Arc::new(InMemoryChatStore::default()),
    };
    SideAgentServices {
        ask: AskSideAgent::new(Arc::new(CliTerminalAssistant::new()), git),
        run_command: RunAgentCommand::new(Arc::new(runner)),
        history: ChatHistory::new(store, Arc::new(SystemWallClock)),
        clipboard,
        shell: ShellKind::from_name(&platform::terminal_shell().name),
    }
}

/// Greeting queries reading the user's name with `git` and the OS, and the
/// local time from the system clock.
#[must_use]
pub fn greeting_services(git: GitCli) -> GreetingServices {
    GreetingServices {
        user_display_name: LoadUserDisplayName::new(Arc::new(SystemUserIdentity::new(git))),
        day_period: CurrentDayPeriod::new(Arc::new(SystemLocalClock)),
    }
}

/// Repository use cases backed by `git`, `checkout`, `initializer`, and
/// `recent_store`, copying to `clipboard`.
#[must_use]
pub fn repository_services(
    git: Arc<dyn GitRepository>,
    checkout: Arc<dyn BranchCheckout>,
    initializer: Arc<dyn RepositoryInitializer>,
    recent_store: Arc<dyn RecentRepositoriesStore>,
    clipboard: Arc<dyn Clipboard>,
) -> RepositoryServices {
    let open_repository = OpenRepository::new(Arc::clone(&git), recent_store);
    RepositoryServices {
        initialize_repository: InitializeRepository::new(initializer, open_repository.clone()),
        open_repository,
        load_recent_branches: LoadRecentBranches::new(Arc::clone(&git)),
        load_change_details: LoadChangeDetails::new(Arc::clone(&git)),
        load_file_diff: LoadFileDiff::new(git),
        prepare_branch_switch: PrepareBranchSwitch::new(Arc::clone(&checkout)),
        switch_branch: SwitchBranch::new(checkout),
        clipboard,
        load_editor_rules: LoadEditorRules::new(Arc::new(FsRepositoryFiles::new())),
    }
}

/// Commit bookmarks stored in the file at `path`, or kept in memory for this
/// session when the OS provides no data directory.
#[must_use]
pub fn bookmark_store(path: Option<PathBuf>) -> Arc<dyn BookmarkStore> {
    match path {
        Some(path) => {
            tracing::debug!(path = %path.display(), "bookmarks file");
            Arc::new(TomlBookmarkStore::new(path))
        }
        None => {
            tracing::warn!("no data directory; bookmarks will not persist");
            Arc::new(InMemoryBookmarkStore::default())
        }
    }
}

/// Recent repositories stored in the file at `path`, or kept in memory for
/// this session when the OS provides no configuration directory.
#[must_use]
pub fn recent_repositories_store(path: Option<PathBuf>) -> Arc<dyn RecentRepositoriesStore> {
    match path {
        Some(path) => {
            tracing::debug!(path = %path.display(), "recent repositories file");
            Arc::new(TomlRecentRepositoriesStore::new(path))
        }
        None => Arc::new(InMemoryRecentRepositoriesStore::default()),
    }
}

/// Loads the recently used repositories, falling back to an empty list (and
/// logging a warning) if they cannot be read.
#[must_use]
pub fn initial_recent_repositories(load: &LoadRecentRepositories) -> RecentRepositories {
    load.execute().unwrap_or_else(|error| {
        tracing::warn!(
            error = &error as &dyn std::error::Error,
            "starting without recent repositories"
        );
        RecentRepositories::default()
    })
}

/// Settings stored in the file at `path`, or kept in memory for this
/// session when the OS provides no configuration directory.
#[must_use]
pub fn settings_store(path: Option<PathBuf>) -> Arc<dyn SettingsStore> {
    match path {
        Some(path) => {
            tracing::debug!(path = %path.display(), "settings file");
            Arc::new(TomlSettingsStore::new(path))
        }
        None => {
            tracing::warn!("no configuration directory; settings will not persist");
            Arc::new(InMemorySettingsStore::default())
        }
    }
}

/// Loads the user's saved settings, falling back to defaults (and logging a
/// warning) if they cannot be read, so a bad settings file never blocks startup.
#[must_use]
pub fn initial_settings(load_settings: &LoadSettings) -> UserSettings {
    load_settings.execute().unwrap_or_else(|error| {
        tracing::warn!(
            error = &error as &dyn std::error::Error,
            "using default settings"
        );
        UserSettings::default()
    })
}

/// Maps what the OS supports for window frames to the GUI frame mode.
#[must_use]
pub fn window_frame(support: WindowFrameSupport) -> WindowFrame {
    match support {
        WindowFrameSupport::NativeOverlay { title_bar_height } => WindowFrame::NativeOverlay {
            native_title_bar_height: title_bar_height,
        },
        WindowFrameSupport::Frameless { app_rounds_corners } => WindowFrame::Frameless {
            round_corners: app_rounds_corners,
        },
    }
}

/// Maps whether the OS has a native menu bar to where the GUI shows the
/// application menus.
#[must_use]
pub fn menu_bar_placement(native_menu_bar: bool) -> MenuBarPlacement {
    if native_menu_bar {
        MenuBarPlacement::Native
    } else {
        MenuBarPlacement::InWindow
    }
}

/// The main window's geometry stored in the file at `path`, or kept in
/// memory for this session when the OS provides no configuration directory.
#[must_use]
pub fn window_state_store(path: Option<PathBuf>) -> Arc<dyn WindowStateStore> {
    match path {
        Some(path) => {
            tracing::debug!(path = %path.display(), "window state file");
            Arc::new(TomlWindowStateStore::new(path))
        }
        None => Arc::new(InMemoryWindowStateStore::default()),
    }
}

/// Follows the main window's geometry, starting from the geometry saved in
/// `store` (none, with a warning, if it cannot be read). A tiny synchronous
/// read: the window must open in place.
#[must_use]
pub fn remember_window_state(store: Arc<dyn WindowStateStore>) -> Arc<RememberWindowState> {
    let saved = LoadWindowState::new(Arc::clone(&store))
        .execute()
        .unwrap_or_else(|error| {
            tracing::warn!(
                error = &error as &dyn std::error::Error,
                "using the default window placement"
            );
            None
        });
    Arc::new(RememberWindowState::new(store, saved))
}

/// The per-user [`RememberWindowState`].
#[must_use]
pub fn window_state() -> Arc<RememberWindowState> {
    remember_window_state(window_state_store(window_state_file_path()))
}

/// Window callbacks that follow the main window's geometry in `state` and
/// save it when the app exits.
#[must_use]
pub fn window_events(state: &Arc<RememberWindowState>) -> WindowEvents {
    let observed = Arc::clone(state);
    let exiting = Arc::clone(state);
    WindowEvents {
        changed: Box::new(move |observation| observed.observe(observation)),
        // The event loop is ending: the UI no longer needs to respond, so the
        // tiny write happens right here.
        exiting: Box::new(move || {
            if let Err(error) = exiting.save() {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "window size and position not saved"
                );
            }
        }),
    }
}

/// Places the main window when the displays are known: where `state`
/// remembers it, or covering 80% of the primary display, centered (see
/// [`initial_window_geometry`]).
#[must_use]
pub fn window_placement_source(
    displays: DisplayRequests,
    state: Arc<RememberWindowState>,
) -> PlacementSource {
    Box::new(move |place| {
        displays.when_known(Box::new(move |displays| {
            place_window(&state, displays, place);
        }));
    })
}

/// Places the main window on `displays` and follows it from there.
fn place_window(state: &RememberWindowState, displays: &[Display], place: PlacementListener) {
    if let Some(geometry) = initial_window_geometry(state.current(), displays) {
        state.start_from(geometry);
        place(geometry);
    }
}

/// The installed windowing backend, as the GUI sees it.
pub struct WindowBackend {
    /// How the main window is framed.
    pub frame: WindowFrame,
    /// Where the application menus are shown.
    pub menu_bar: MenuBarPlacement,
    /// The connected displays, known when the event loop starts.
    pub displays: DisplayRequests,
}

/// Selects the windowing backend with OS-specific window adjustments and
/// `events` about the main window. Call once, before creating windows.
///
/// # Errors
///
/// Returns [`slint::PlatformError`] if the windowing backend cannot start.
pub fn install_window_backend(events: WindowEvents) -> Result<WindowBackend, slint::PlatformError> {
    platform::install_window_backend(events).map(|backend| WindowBackend {
        frame: window_frame(backend.frame),
        menu_bar: menu_bar_placement(backend.native_menu_bar),
        displays: backend.displays,
    })
}

/// Creates the embedded code editor: Monaco in the system's web view, with
/// `clipboard` behind its copy and paste. `None` where there is no usable
/// web view; the app then shows its own code views.
#[must_use]
pub fn code_surface_source(clipboard: Arc<dyn Clipboard>) -> CodeSurfaceSource {
    Box::new(move |window| {
        WebviewSurface::create(window, Arc::clone(&clipboard))
            .map(|surface| surface as Rc<dyn CodeSurface>)
    })
}

/// Window activation events from the windowing backend, for the GUI.
#[must_use]
pub fn window_activation_source() -> ActivationSource {
    Box::new(platform::observe_window_activity)
}

/// Builds the log filter from an optional directive string, falling back to
/// [`DEFAULT_LOG_FILTER`] when absent or invalid.
#[must_use]
pub fn log_filter(directives: Option<&str>) -> EnvFilter {
    directives
        .and_then(|value| EnvFilter::try_new(value).ok())
        .unwrap_or_else(|| EnvFilter::new(DEFAULT_LOG_FILTER))
}

/// Initializes structured logging, once at startup: to stderr, and to a
/// size-limited file in the per-user log folder
/// ([`platform::log_dir`]). Returns that folder, or `None` when logs go
/// only to stderr (no log folder, or it could not be opened).
///
/// If a global subscriber is already installed, nothing changes and the
/// folder is not reported.
pub fn init_logging() -> Option<PathBuf> {
    init_logging_in(platform::log_dir())
}

/// [`init_logging`] with logs written to `folder`.
fn init_logging_in(folder: Option<PathBuf>) -> Option<PathBuf> {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let directives = std::env::var(LOG_ENV_VAR).ok();
    let (file, file_error) = match folder.as_deref().map(|folder| {
        RotatingLogFile::open(
            folder,
            cherry_git_infrastructure::logging::DEFAULT_MAX_LOG_BYTES,
        )
    }) {
        Some(Ok(file)) => (Some(file), None),
        Some(Err(error)) => (None, Some(error)),
        None => (None, None),
    };
    let folder = file.as_ref().map(RotatingLogFile::folder);
    let file_layer = file.map(|file| {
        tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_writer(move || file.clone())
    });
    let installed = tracing_subscriber::registry()
        .with(log_filter(directives.as_deref()))
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .with(file_layer)
        .try_init()
        .is_ok();
    if let Some(error) = file_error {
        tracing::warn!(%error, "log file could not be opened; logging to the terminal only");
    }
    installed.then_some(folder).flatten()
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::ThemePreference;

    use super::*;

    #[test]
    fn the_package_version_is_a_semantic_version() {
        assert_eq!(current_version().to_string(), env!("CARGO_PKG_VERSION"));
        assert_eq!(
            parse_current_version("not a version"),
            AppVersion::new(u64::MAX, u64::MAX, u64::MAX)
        );
    }

    #[test]
    fn only_well_formed_repositories_override_the_update_source() {
        assert_eq!(choose_update_repository(None), RELEASES_REPOSITORY);
        assert_eq!(
            choose_update_repository(Some("me/test-app.v2".into())),
            "me/test-app.v2"
        );
        for bad in ["", "me", "me/app/x", "me/../x", "me/a?b", "/app"] {
            assert_eq!(
                choose_update_repository(Some(bad.into())),
                RELEASES_REPOSITORY,
                "{bad:?}"
            );
        }
    }

    #[test]
    fn update_services_report_the_running_version() {
        let dir = tempfile::TempDir::new().unwrap();
        let services = update_services(dir.path(), RELEASES_REPOSITORY.to_owned());
        assert_eq!(services.current_version, env!("CARGO_PKG_VERSION"));
        // Nothing was downloaded in this folder.
        assert_eq!(services.load_pending.execute(), None);
    }

    #[test]
    fn askpass_server_starts_with_this_executable_as_helper() {
        let prompt = GuiCredentialPrompt::new();
        let (server, environment) = start_askpass(&prompt);
        let environment = environment.expect("askpass environment");
        assert!(server.is_some());
        assert_eq!(environment.program, std::env::current_exe().unwrap());
        assert!(environment.endpoint.starts_with("127.0.0.1:"));
    }

    #[test]
    fn operation_and_conflict_services_run_git() {
        let dir = tempfile::TempDir::new().unwrap();
        let git = Arc::new(GitCli::with_program("cherry-git-no-such-git-binary"));
        let operations = operation_services(
            Arc::clone(&git) as _,
            Arc::clone(&git) as _,
            bookmark_store(None),
        );
        let token = cherry_git_application::CancellationToken::new();
        let error = operations.fetch.execute(dir.path(), &token).unwrap_err();
        assert!(matches!(
            error.git_error(),
            Some(cherry_git_application::GitError::GitNotFound)
        ));
        assert!(operations.pop_stash.execute(dir.path()).is_err());
        let conflicts = conflict_services(Arc::clone(&git) as _, git as _);
        assert!(conflicts.load_conflicts.execute(dir.path()).is_err());
    }

    use cherry_git_domain::WindowGeometry;

    fn observation(x: i32, width: u32) -> cherry_git_domain::WindowObservation {
        cherry_git_domain::WindowObservation {
            position: Some(cherry_git_domain::ScreenPoint { x, y: 50 }),
            width,
            height: 700,
            maximized: false,
            minimized: false,
            fullscreen: false,
        }
    }

    fn primary_display() -> cherry_git_domain::Display {
        cherry_git_domain::Display {
            bounds: cherry_git_domain::ScreenRect {
                origin: cherry_git_domain::ScreenPoint { x: 0, y: 0 },
                width: 1920,
                height: 1080,
            },
            scale_factor: 1.0,
        }
    }

    #[test]
    fn window_geometry_is_saved_on_exit_and_restored_next_session() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("window_state.toml");
        let state = remember_window_state(window_state_store(Some(path.clone())));
        assert_eq!(state.current(), None, "first start");
        let events = window_events(&state);
        (events.changed)(&observation(100, 1000));
        (events.exiting)();

        let next = remember_window_state(window_state_store(Some(path)));
        let expected = cherry_git_domain::WindowGeometry {
            position: Some(cherry_git_domain::ScreenPoint { x: 100, y: 50 }),
            width: 1000,
            height: 700,
            maximized: false,
        };
        assert_eq!(next.current(), Some(expected));
    }

    #[test]
    fn unreadable_window_state_starts_without_saved_geometry() {
        let dir = tempfile::TempDir::new().unwrap();
        // A directory where the file should be cannot be read.
        let state = remember_window_state(window_state_store(Some(dir.path().to_owned())));
        assert_eq!(state.current(), None);
        // Saving fails too; the failure is only logged.
        (window_events(&state).changed)(&observation(0, 900));
        (window_events(&state).exiting)();
    }

    fn placed_on(state: &RememberWindowState, displays: &[Display]) -> Option<WindowGeometry> {
        let placed = Rc::new(std::cell::Cell::new(None));
        let sink = Rc::clone(&placed);
        place_window(
            state,
            displays,
            Box::new(move |geometry| sink.set(Some(geometry))),
        );
        placed.get()
    }

    #[test]
    fn first_start_places_the_window_at_80_percent_of_the_primary_display() {
        let state = remember_window_state(window_state_store(None));
        let expected = WindowGeometry {
            position: Some(cherry_git_domain::ScreenPoint { x: 192, y: 108 }),
            width: 1536,
            height: 864,
            maximized: false,
        };
        assert_eq!(placed_on(&state, &[primary_display()]), Some(expected));
        assert_eq!(state.current(), Some(expected), "followed from there");
    }

    #[test]
    fn remembered_window_is_placed_where_it_was() {
        let store = window_state_store(None);
        let remembered = WindowGeometry {
            position: Some(cherry_git_domain::ScreenPoint { x: 10, y: 20 }),
            width: 1000,
            height: 700,
            maximized: true,
        };
        store.save(&remembered).unwrap();
        let state = remember_window_state(store);
        assert_eq!(placed_on(&state, &[primary_display()]), Some(remembered));
    }

    #[test]
    fn window_is_not_placed_without_displays_or_saved_geometry() {
        let state = remember_window_state(window_state_store(None));
        assert_eq!(placed_on(&state, &[]), None);
        // The source only registers for the displays until the loop starts.
        window_placement_source(DisplayRequests::default(), state)(Box::new(|_| {
            unreachable!("no displays known yet")
        }));
    }

    #[test]
    fn settings_persist_to_file_between_store_instances() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("settings.toml");
        let saved = UserSettings::default().with_theme(ThemePreference::Dark);
        SaveSettings::new(settings_store(Some(path.clone())))
            .execute(&saved)
            .unwrap();
        let reloaded = LoadSettings::new(settings_store(Some(path)));
        assert_eq!(initial_settings(&reloaded), saved);
    }

    #[test]
    fn settings_without_config_dir_last_for_the_session() {
        let store = settings_store(None);
        let saved = UserSettings::default().with_theme(ThemePreference::Light);
        SaveSettings::new(Arc::clone(&store))
            .execute(&saved)
            .unwrap();
        assert_eq!(initial_settings(&LoadSettings::new(store)), saved);
    }

    #[test]
    fn unreadable_settings_fall_back_to_defaults() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "theme = [broken").unwrap();
        let load = LoadSettings::new(settings_store(Some(path)));
        assert_eq!(initial_settings(&load), UserSettings::default());
    }

    #[test]
    fn cached_photos_are_found_sized_and_cleared() {
        use cherry_git_application::{
            AvatarCache, AvatarRequest, CacheCategory, CacheScope, CacheUsage,
        };
        use cherry_git_domain::{AvatarPhoto, RemoteHost};

        let dir = tempfile::TempDir::new().unwrap();
        let cache = app_cache_directory(Some(dir.path().join(APP_ID)));
        let photo = AvatarPhoto::new(64, 64, vec![80; 64 * 64 * 4]).unwrap();
        cache
            .avatar_cache()
            .put_photo("ann@example.com", &photo, std::time::SystemTime::now())
            .unwrap();

        // A fresh cached photo is used without going online.
        let request = AvatarRequest {
            email: "ann@example.com".into(),
            remote: RemoteHost::Other,
            sample_commit: None,
        };
        assert_eq!(resolve_avatar(&cache).execute(&request), Some(photo));

        let storage = storage_services(cache);
        let usage = storage.load_cache_usage.execute().unwrap();
        assert_eq!(usage[0].category, CacheCategory::AuthorPhotos);
        assert!(usage[0].bytes > 0);
        storage.clear_cache.execute(CacheScope::All).unwrap();
        assert_eq!(
            storage.load_cache_usage.execute().unwrap(),
            [CacheUsage {
                category: CacheCategory::AuthorPhotos,
                bytes: 0
            }]
        );
    }

    #[test]
    fn cache_without_an_os_cache_dir_uses_the_temp_dir() {
        let cache = app_cache_directory(None);
        assert!(cache.root().starts_with(std::env::temp_dir()));
        assert!(cache.root().ends_with(APP_ID));
    }

    #[test]
    fn recent_repositories_persist_to_file() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("recent.toml");
        let saved = RecentRepositories::from_paths([PathBuf::from("/code/a")]);
        recent_repositories_store(Some(path.clone()))
            .save(&saved)
            .unwrap();
        let load = LoadRecentRepositories::new(recent_repositories_store(Some(path)));
        assert_eq!(initial_recent_repositories(&load), saved);
    }

    #[test]
    fn recent_repositories_without_config_dir_last_for_the_session() {
        let store = recent_repositories_store(None);
        let load = LoadRecentRepositories::new(Arc::clone(&store));
        assert!(initial_recent_repositories(&load).is_empty());
        let saved = RecentRepositories::from_paths([PathBuf::from("/x")]);
        store.save(&saved).unwrap();
        assert_eq!(initial_recent_repositories(&load), saved);
    }

    #[test]
    fn unreadable_recent_repositories_fall_back_to_empty() {
        let dir = tempfile::TempDir::new().unwrap();
        // A directory cannot be read as the file.
        let load =
            LoadRecentRepositories::new(recent_repositories_store(Some(dir.path().to_owned())));
        assert!(initial_recent_repositories(&load).is_empty());
    }

    #[test]
    fn repository_services_open_a_real_repository() {
        let dir = tempfile::TempDir::new().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let status = std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["init", "-q"])
            .status()
            .unwrap();
        assert!(status.success());
        let recent = recent_repositories_store(None);
        let services = repository_services(
            Arc::new(GitCli::new()),
            Arc::new(GitCli::new()),
            Arc::new(GitCli::new()),
            Arc::clone(&recent),
            Arc::new(SystemClipboard::new()),
        );
        let opened = services.open_repository.execute(&root).unwrap();
        assert_eq!(std::fs::canonicalize(opened.snapshot.root).unwrap(), root);
        assert_eq!(recent.load().unwrap().len(), 1);
    }

    #[test]
    fn greeting_services_fall_back_to_the_os_name_without_git() {
        let greeting = greeting_services(GitCli::with_program("cherry-git-no-such-git-binary"));
        // Every supported OS reports at least a login name.
        let name = greeting.user_display_name.execute();
        assert!(name.is_some_and(|name| !name.is_empty()));
        // The period comes from the real clock; any value is valid.
        let _ = greeting.day_period.execute();
    }

    #[test]
    fn terminal_services_share_the_git_activity_feed() {
        let feed = Arc::new(GitActivityFeed::default());
        let clipboard: Arc<dyn Clipboard> = Arc::new(SystemClipboard::new());
        let scripts = tempfile::tempdir().unwrap();
        let reports = Arc::new(AgentHookFeed::new());
        let terminal = terminal_services(
            Arc::clone(&feed),
            Arc::clone(&clipboard),
            scripts.path().to_owned(),
            AgentReports {
                feed: Arc::clone(&reports),
                environment: None,
            },
        );
        assert!(Arc::ptr_eq(&terminal.agent_reports, &reports));
        assert!(Arc::ptr_eq(&terminal.git_activity, &feed));
        assert!(Arc::ptr_eq(&terminal.clipboard, &clipboard));
        assert!(!terminal.open_terminal.shell_name().is_empty());
    }

    #[test]
    fn native_overlay_support_maps_to_native_overlay_frame() {
        assert_eq!(
            window_frame(WindowFrameSupport::NativeOverlay {
                title_bar_height: 28.0
            }),
            WindowFrame::NativeOverlay {
                native_title_bar_height: 28.0
            }
        );
    }

    #[test]
    fn native_menu_bar_support_maps_to_menu_placement() {
        assert_eq!(menu_bar_placement(true), MenuBarPlacement::Native);
        assert_eq!(menu_bar_placement(false), MenuBarPlacement::InWindow);
    }

    #[test]
    fn frameless_support_maps_corner_rounding() {
        for app_rounds_corners in [true, false] {
            assert_eq!(
                window_frame(WindowFrameSupport::Frameless { app_rounds_corners }),
                WindowFrame::Frameless {
                    round_corners: app_rounds_corners
                }
            );
        }
    }

    #[test]
    fn log_filter_uses_valid_directives() {
        assert_eq!(log_filter(Some("debug")).to_string(), "debug");
    }

    #[test]
    fn log_filter_falls_back_when_missing() {
        assert_eq!(log_filter(None).to_string(), DEFAULT_LOG_FILTER);
    }

    #[test]
    fn log_filter_falls_back_when_invalid() {
        assert_eq!(log_filter(Some("=[")).to_string(), DEFAULT_LOG_FILTER);
    }

    #[test]
    fn logging_writes_to_the_log_folder_and_installs_once() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("logs");
        let first = init_logging_in(Some(folder.clone()));
        if first.is_some() {
            assert_eq!(first.as_deref(), Some(folder.as_path()));
            tracing::warn!("about-dialog log test line");
            let log = std::fs::read_to_string(
                folder.join(cherry_git_infrastructure::logging::LOG_FILE_NAME),
            )
            .unwrap();
            assert!(log.contains("about-dialog log test line"));
            // No terminal colors in the file.
            assert!(!log.contains('\u{1b}'));
        }
        // A subscriber is already installed: nothing changes.
        assert_eq!(init_logging_in(Some(folder)), None);
    }

    #[test]
    fn about_services_describe_this_build() {
        let app = app_metadata();
        assert_eq!(app.name, "Cherry Git");
        assert_eq!(app.version, current_version());
        assert_eq!(app.developer, "Ophir Oren");
        let links = project_links();
        assert_eq!(
            links.repository.as_deref(),
            Some("https://github.com/developer82/cherry-git")
        );
        assert!(links.website.is_some());
        let services = about_services(None, Arc::new(SystemClipboard::new()));
        let info = services.load_info.execute();
        assert_eq!(info.log_folder, None);
        assert_eq!(info.system.build_profile.as_deref(), Some("debug"));
        assert!(
            info.system
                .framework
                .as_deref()
                .is_some_and(|framework| framework.starts_with("Slint 1."))
        );
        assert!(
            info.system
                .runtime
                .as_deref()
                .is_some_and(|runtime| runtime.starts_with("rustc "))
        );
        assert!(!services.load_licenses.execute().components.is_empty());
        assert!(!services.load_release_notes.execute().is_empty());
    }
}
