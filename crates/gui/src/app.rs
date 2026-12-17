//! Window lifecycle and background-work coordination.
//!
//! Thread ownership: `MainWindow` and all Slint models live on the thread
//! that calls [`run`] (the UI thread), as do the title bar, toolbar, and
//! repository state. Repository work (git, file I/O) runs on the
//! `repository-worker` thread (see [`RepositoryWorker`]) and its results
//! are applied by futures run with `slint::spawn_local`. User settings are
//! saved on the `settings-writer` thread (see [`SettingsWriter`]); the
//! current settings value is owned by [`UiSettings`], shared by the
//! UI-thread title bar and settings dialog callbacks. Authors' photos are
//! looked up on the `avatar-worker` pool (see [`AvatarLoader`]); the
//! settings dialog's Storage section is driven by [`StorageController`],
//! installed AI agents are looked for on the `agent-detector` thread (see
//! [`AgentDetection`]), and the bottom panel (terminal, Git output) by
//! [`TerminalController`].

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::SystemTime;

use cherry_git_application::{
    DetectInstalledAgents, FolderPicker, ImageFilePicker, ListFonts, LoadRepositorySize,
    ResolveAvatar, SaveSettings, WindowActivity,
};
use cherry_git_domain::{
    AiAgent, BranchLayout, ContextItem, DiffViewPreference, FileHistoryPreference, KeyModifiers,
    Language, RecentRepositories, StartupView, SwitchMode, TerminalAssistSettings, ThemePreference,
    UserSettings, WindowGeometry, describe_repository,
};
use slint::ComponentHandle;
use thiserror::Error;

use crate::about_controller::{AboutController, AboutServices, wire_about};
use crate::agent_detection::AgentDetection;
use crate::agent_notifications::{AgentNotificationParts, AgentNotifications};
use crate::auto_fetch_controller::{AutoFetchController, FetchClock, system_fetch_clock};
use crate::avatar_loader::{AVATAR_WORKERS, AvatarLoader};
use crate::bindings::{
    agent_choice_from_slint, agent_launch_mode_from_slint, apply_agent_counts, apply_app_version,
    apply_credential, apply_diff_view, apply_font_family, apply_font_list, apply_language,
    apply_menu_bar_placement, apply_mono_font_family, apply_panel_sizes, apply_settings,
    apply_title_bar, apply_toolbar, apply_window_frame, apply_window_geometry,
    branch_layout_from_slint, cache_kind_from_slint, commit_action_from_slint, history_filter,
    hunk_choice_from_slint, language_choice_from_slint, layout_from_slint, merge_mode_from_slint,
    panel_sizes, perform_window_action, pointer_action_from_slint, repo_access_from_slint,
    run_mode_from_slint, section_kind_from_slint, startup_choice_from_slint,
    terminal_tab_from_slint, theme_choice_from_slint, toolbar_action_from_slint, with_full_file,
    with_layout,
};
use crate::branch_switch_controller::{BranchSwitchController, BranchSwitchParts};
use crate::changes_controller::{ChangesController, ChangesParts, ChangesServices};
use crate::clone_controller::{CloneController, CloneParts};
use crate::code_surface_controller::{CodeServices, CodeSurfaceController};
use crate::conflict_controller::{ConflictController, ConflictParts, ConflictServices};
use crate::credential_prompt::GuiCredentialPrompt;
use crate::dashboard_controller::{DashboardController, DashboardServices};
use crate::file_editor_controller::{
    FileEditorController, FileEditorParts, HIGHLIGHT_DELAY, wire_file_editor,
};
use crate::file_explorer_controller::{
    COLLAPSE_DELAY, FileAgentRequest, FileExplorerController, FileExplorerParts, FileTreeLinks,
    FilesServices, wire_file_explorer,
};
use crate::file_view_controller::{FileViewController, FileViewParts, wire_file_view};
use crate::folder_reveal_controller::{FolderRevealController, FolderRevealParts};
use crate::font_controller::FontController;
use crate::greeting::{GreetingServices, wire_greeting};
use crate::idle_train_controller::{IdleTrainController, TrainClock, system_train_clock};
use crate::operation_controller::{
    Confirmations, OperationController, OperationParts, OperationServices, StashCommand,
};
use crate::presenters::{
    agent_availability, agent_choice, agent_for_choice, applied_font_family, assist_choices,
    close_settings, font_choices, font_for_index, initial_theme, initial_title_bar,
    initial_toolbar, is_agent_available, is_search_active, language_choice, language_for_choice,
    listed_font_families, matches_query, monospace_font_family, open_settings_on,
    preference_for_choice, repo_access_for_choice, select_layout, settings_view_model,
    startup_choice, startup_for_choice, theme_choice, theme_preference, toggle_agent,
    toggle_terminal, toggle_theme, trigger_for_choice,
};
use crate::readme_controller::{ReadmeController, ReadmeParts, ReadmeServices, wire_readme};
use crate::recent_history_controller::{
    RecentHistoryController, RecentHistoryParts, RecentHistoryServices, wire_recent_history,
};
use crate::repo_icon_controller::{
    RepoIconController, RepoIconParts, RepoIconServices, wire_repo_icon,
};
use crate::repo_settings_controller::{
    RepoSettingsController, RepoSettingsParts, RepoSettingsServices,
};
use crate::repository_controller::{
    ControllerParts, LocalSpawner, RepositoryController, RepositoryServices,
};
use crate::repository_size_controller::{RepositorySizeController, shown_metrics};
use crate::repository_worker::RepositoryWorker;
use crate::settings_writer::SettingsWriter;
use crate::side_agent_controller::{SideAgentController, SideAgentParts, SideAgentServices};
use crate::state::repository::RepositoryState;
use crate::storage_controller::{StorageController, StorageServices};
use crate::terminal_controller::{TerminalController, TerminalServices};
use crate::toast_controller::{ToastController, wire_toasts};
use crate::ui::{
    AboutBridge, AgentBridge, ChangesBridge, ChatTexts, CloneBridge, CodePane, DashboardBridge,
    DiffOptionsBridge, FileExplorerBridge, HistoryBridge, MainWindow, PanelLayout, ProfileBridge,
    RepoSettingsBridge, SettingsSearch, StashAction, StashBridge, TerminalBridge, Theme,
    TrainBridge, WorktreeBridge,
};
use crate::update_controller::{
    CHECK_INTERVAL, FIRST_CHECK_DELAY, UpdateController, UpdateServices,
};
use crate::view_models::ToolbarAction;
use crate::view_models::{
    MenuBarPlacement, SettingsCategory, SettingsViewModel, SidebarSectionKind, ThemeMode,
    TitleBarViewModel, ToolbarViewModel, WindowAction, WindowFrame,
};
use crate::watch_controller::WatchController;

/// Failures starting or running the UI.
#[derive(Debug, Error)]
pub enum GuiError {
    /// The windowing backend could not be initialized or the event loop failed.
    #[error("UI platform error")]
    Platform(#[from] slint::PlatformError),
    /// A background worker thread could not be spawned.
    #[error("failed to start background worker")]
    Worker(#[source] std::io::Error),
}

/// Receives what the platform reports about the window's use: focus
/// changes, visibility changes, and user input.
pub type ActivationListener = Box<dyn Fn(WindowActivity)>;

/// Connects a platform source of window activity events to a window.
/// Called once, on the UI thread, right after the window is created.
pub type ActivationSource = Box<dyn FnOnce(&slint::Window, ActivationListener)>;

/// Receives the main window's starting size, position, and maximized state.
pub type PlacementListener = Box<dyn FnOnce(WindowGeometry)>;

/// Chooses where the main window opens. Called once, on the UI thread,
/// before the window is shown; it calls the listener before the window first
/// appears (or never, and the window opens at its preferred size).
pub type PlacementSource = Box<dyn FnOnce(PlacementListener)>;

/// Application services the GUI uses.
pub struct GuiServices {
    /// Saves the user's settings.
    pub save_settings: SaveSettings,
    /// Repository use cases (run on a worker thread).
    pub repositories: RepositoryServices,
    /// Shows the OS folder chooser (used on the UI thread).
    pub folder_picker: Rc<dyn FolderPicker>,
    /// Clones repositories (run on its own worker thread).
    pub clone_repository: cherry_git_application::CloneRepository,
    /// Welcome screen greeting queries.
    pub greeting: GreetingServices,
    /// Looks up commit authors' photos (run on worker threads).
    pub resolve_avatar: ResolveAvatar,
    /// Cache size and clearing use cases (run on a worker thread).
    pub storage: StorageServices,
    /// Measures the open repository's sizes for the status bar (run on
    /// its own worker thread).
    pub load_repository_size: LoadRepositorySize,
    /// Finds the installed AI agents (run on a worker thread).
    pub detect_agents: DetectInstalledAgents,
    /// Lists the installed fonts for the interface font setting (run on a
    /// worker thread).
    pub list_fonts: ListFonts,
    /// Terminal sessions, clipboard, and the Git output feed.
    pub terminal: TerminalServices,
    /// The toolbar's repository operations (run on the operation worker).
    pub operations: OperationServices,
    /// Conflict resolution and finishing operations (operation worker).
    pub conflicts: ConflictServices,
    /// The Changes screen: reading (repository worker), staging and
    /// committing (operation worker).
    pub changes: ChangesServices,
    /// Notices files changed outside the app in the open repository.
    pub watcher: std::sync::Arc<dyn cherry_git_application::RepositoryWatcher>,
    /// Asks the user for credentials git or ssh need; attached to the
    /// window while it is open.
    pub credential_prompt: std::sync::Arc<GuiCredentialPrompt>,
    /// The agent chat: asking the agent, running its commands, keeping
    /// conversations.
    pub side_agent: SideAgentServices,
    /// Repository settings and tag folders (run on the repository worker).
    pub repo_settings: RepoSettingsServices,
    /// The repository icon (run on the repository worker).
    pub repo_icon: RepoIconServices,
    /// The Settings dialog's History page (run on the repository worker).
    pub recent_history: RecentHistoryServices,
    /// The Dashboard screen's insights (run on its own worker thread).
    pub dashboard: DashboardServices,
    /// The Readme screen (run on the repository worker).
    pub readme: ReadmeServices,
    /// The sidebar's file tree and the quick editor (repository worker; syntax
    /// highlighting on its own worker thread).
    pub files: FilesServices,
    /// Shows the repository folder in the file manager (run on the
    /// repository worker).
    pub open_folder: cherry_git_application::OpenFolder,
    /// Shows the OS image chooser for the repository icon (UI thread).
    pub image_picker: Rc<dyn ImageFilePicker>,
    /// Shows the OS save dialog for patches and archives (UI thread).
    pub save_picker: Rc<dyn cherry_git_application::SaveFilePicker>,
    /// Checks for, downloads, and installs application updates (run on
    /// their own worker thread).
    pub updates: UpdateServices,
    /// The About dialog: system details, release notes, licenses, and
    /// support actions (run on the repository worker).
    pub about: AboutServices,
    /// Desktop notifications about agents in terminal tabs.
    pub notifications: NotificationServices,
    /// The embedded code editor (UI thread) and the diff texts it shows
    /// (repository worker).
    pub code: CodeServices,
}

/// Desktop notifications and bringing the window forward for them.
pub struct NotificationServices {
    /// Shows notifications (on its own threads).
    pub notifier: std::sync::Arc<dyn cherry_git_application::SystemNotifier>,
    /// Brings the window to the front with keyboard focus (UI thread).
    pub bring_to_front: Box<dyn Fn(&slint::Window)>,
}

/// How the application should end once the window has closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum RunOutcome {
    /// Quit.
    Exit,
    /// An update was installed: start the new version, then quit.
    Relaunch,
}

/// Creates the main window and runs the event loop until the window is
/// closed.
///
/// `settings` are the user's saved settings, applied before the window is
/// shown; changes are saved in the background. `recent` are the recently
/// used repositories; the most recent one is reopened when the settings ask
/// for it, otherwise the Welcome screen shows. `frame` and `menu_bar` are
/// how the OS frames the window and where it shows the application menus.
///
/// # Errors
///
/// Returns [`GuiError`] if the window cannot be created or the event loop
/// fails. On success, tells whether the caller must start the newly
/// installed version.
pub fn run(
    settings: UserSettings,
    recent: RecentRepositories,
    services: GuiServices,
    frame: WindowFrame,
    menu_bar: MenuBarPlacement,
    activation: ActivationSource,
    placement: PlacementSource,
) -> Result<RunOutcome, GuiError> {
    let settings_writer =
        Rc::new(SettingsWriter::spawn(services.save_settings).map_err(GuiError::Worker)?);
    let worker = Rc::new(RepositoryWorker::spawn().map_err(GuiError::Worker)?);
    let avatar_pool = Rc::new(
        RepositoryWorker::spawn_pool("avatar-worker", AVATAR_WORKERS).map_err(GuiError::Worker)?,
    );
    let agent_worker =
        Rc::new(RepositoryWorker::spawn_pool("agent-detector", 1).map_err(GuiError::Worker)?);
    // Terminal AI assist requests may take up to a minute.
    let assist_worker =
        Rc::new(RepositoryWorker::spawn_pool("terminal-assist", 1).map_err(GuiError::Worker)?);
    // Agent chat requests may take minutes; they run apart from terminal
    // assist so neither waits for the other.
    let side_agent_worker =
        Rc::new(RepositoryWorker::spawn_pool("side-agent", 1).map_err(GuiError::Worker)?);
    // AI commit messages may take a minute or two; they run apart from the
    // other agent work and from git work.
    let draft_worker =
        Rc::new(RepositoryWorker::spawn_pool("commit-draft", 1).map_err(GuiError::Worker)?);
    // Repository-changing operations run apart from the reads, so the
    // history stays responsive during a long fetch or push.
    let operation_worker =
        Rc::new(RepositoryWorker::spawn_pool("operation-worker", 1).map_err(GuiError::Worker)?);
    // Walking a large working directory may take seconds; it runs apart
    // from git work so neither waits for the other.
    let size_worker =
        Rc::new(RepositoryWorker::spawn_pool("disk-usage-worker", 1).map_err(GuiError::Worker)?);
    // Dashboard reads run long on large repositories; their own thread keeps
    // them from delaying other git work.
    let dashboard_worker =
        Rc::new(RepositoryWorker::spawn_pool("dashboard-worker", 1).map_err(GuiError::Worker)?);
    // Reading the installed fonts takes a moment; it runs apart from the
    // rest so nothing waits for it.
    let font_worker =
        Rc::new(RepositoryWorker::spawn_pool("font-scan", 1).map_err(GuiError::Worker)?);
    // Clones may take minutes; they run apart from the open repository's
    // work, one at a time.
    let clone_worker =
        Rc::new(RepositoryWorker::spawn_pool("clone-worker", 1).map_err(GuiError::Worker)?);
    // Update checks and downloads wait on the network; they run apart from
    // everything else.
    let update_worker =
        Rc::new(RepositoryWorker::spawn_pool("update-worker", 1).map_err(GuiError::Worker)?);
    // Highlighting a large file takes a while; it runs apart from git work.
    let highlight_worker =
        Rc::new(RepositoryWorker::spawn_pool("syntax-highlight", 1).map_err(GuiError::Worker)?);
    let window = MainWindow::new()?;
    apply_window_frame(&window, frame);
    apply_menu_bar_placement(&window, menu_bar);
    wire_placement(&window, placement);
    let ui_settings = wire_settings(&window, settings.clone(), Rc::clone(&settings_writer));
    let spawn = event_loop_spawner();
    let fonts = FontController::new(
        services.list_fonts,
        Rc::clone(&font_worker),
        Rc::clone(&spawn),
    );
    wire_font(&window, &ui_settings, &fonts);
    let terminal = TerminalController::new(
        window.as_weak(),
        services.terminal,
        Rc::clone(&worker),
        Rc::clone(&assist_worker),
        Rc::clone(&spawn),
    );
    wire_terminal_assist(&window, &ui_settings, &terminal, &settings);
    let toolbar_terminal = Rc::clone(&terminal);
    let toolbar = wire_toolbar(&window, move |open| {
        toolbar_terminal.set_panel_open(open, true);
    });
    wire_terminal(&window, &terminal);
    terminal.set_panel_open(toolbar.borrow().terminal_open, false);
    apply_app_version(&window);
    let refresh_greeting = wire_greeting(&window, services.greeting, &worker, &spawn);
    let avatars = AvatarLoader::new(
        services.resolve_avatar,
        Rc::clone(&avatar_pool),
        Rc::clone(&spawn),
        settings.author_photos,
    );
    let prepare_branch_switch = services.repositories.prepare_branch_switch.clone();
    let switch_branch = services.repositories.switch_branch.clone();
    let controller = RepositoryController::new(ControllerParts {
        window: window.as_weak(),
        services: services.repositories,
        worker: Rc::clone(&worker),
        folder_picker: Rc::clone(&services.folder_picker),
        spawn: Rc::clone(&spawn),
        clock: Rc::new(SystemTime::now),
        state: RepositoryState::new(recent),
        toolbar: Rc::clone(&toolbar),
        title_bar: Rc::clone(&ui_settings.title_bar),
        avatars: Rc::clone(&avatars),
    });
    wire_repository(&window, &controller);
    wire_agent_guards(&window, &terminal, &controller);
    let toasts = ToastController::new(&window);
    let updates = UpdateController::new(
        window.as_weak(),
        services.updates,
        Rc::clone(&toasts),
        Rc::clone(&update_worker),
        Rc::clone(&spawn),
        settings.beta_updates,
    );
    wire_updates(&window, &ui_settings, &updates);
    wire_toasts(&window, &toasts);
    let language_settings = Rc::clone(&ui_settings);
    let about = AboutController::new(
        window.as_weak(),
        services.about,
        Rc::clone(&worker),
        Rc::clone(&spawn),
        Rc::new(move || language_settings.settings.borrow().language),
    );
    wire_about(&window, &about);
    wire_about_updates(&window, &updates);
    let clones = CloneController::new(CloneParts {
        window: window.as_weak(),
        clone: services.clone_repository,
        folder_picker: services.folder_picker,
        worker: Rc::clone(&clone_worker),
        spawn: Rc::clone(&spawn),
        repository: Rc::clone(&controller),
        toasts: Rc::clone(&toasts),
    });
    wire_clone(&window, &clones);
    let repo_settings = RepoSettingsController::new(RepoSettingsParts {
        window: window.as_weak(),
        services: services.repo_settings,
        worker: Rc::clone(&worker),
        spawn: Rc::clone(&spawn),
        repository: Rc::clone(&controller),
        toasts: Rc::clone(&toasts),
    });
    wire_repo_settings(&window, &repo_settings, &controller);
    let repo_icon = RepoIconController::new(RepoIconParts {
        window: window.as_weak(),
        services: services.repo_icon,
        picker: services.image_picker,
        worker: Rc::clone(&worker),
        spawn: Rc::clone(&spawn),
        repository: Rc::clone(&controller),
        toasts: Rc::clone(&toasts),
    });
    wire_repo_icon(&window, &repo_icon, &controller);
    let branch_switch = BranchSwitchController::new(BranchSwitchParts {
        window: window.as_weak(),
        prepare: prepare_branch_switch,
        switch: switch_branch,
        repository: Rc::clone(&controller),
        toasts: Rc::clone(&toasts),
        worker: Rc::clone(&worker),
        spawn: Rc::clone(&spawn),
        toolbar: Rc::clone(&toolbar),
    });
    let confirmations = Confirmations::new(window.as_weak());
    let recent_history = RecentHistoryController::new(RecentHistoryParts {
        window: window.as_weak(),
        services: services.recent_history,
        worker: Rc::clone(&worker),
        spawn: Rc::clone(&spawn),
        clock: Rc::new(SystemTime::now),
        repository: Rc::clone(&controller),
        toasts: Rc::clone(&toasts),
        confirmations: Rc::clone(&confirmations),
    });
    let history_settings = Rc::clone(&ui_settings);
    let history_window = window.as_weak();
    wire_recent_history(&window, &recent_history, &controller, move || {
        if let Some(window) = history_window.upgrade() {
            history_settings.open(&window, SettingsCategory::History);
        }
    });
    let conflicts = ConflictController::new(ConflictParts {
        window: window.as_weak(),
        services: services.conflicts,
        repository: Rc::clone(&controller),
        toasts: Rc::clone(&toasts),
        confirmations: Rc::clone(&confirmations),
        worker: Rc::clone(&operation_worker),
        spawn: Rc::clone(&spawn),
    });
    let changes = ChangesController::new(ChangesParts {
        window: window.as_weak(),
        services: services.changes,
        repository: Rc::clone(&controller),
        conflicts: Rc::clone(&conflicts),
        toasts: Rc::clone(&toasts),
        confirmations: Rc::clone(&confirmations),
        worker: Rc::clone(&worker),
        operation_worker: Rc::clone(&operation_worker),
        draft_worker: Rc::clone(&draft_worker),
        spawn: Rc::clone(&spawn),
    });
    let dashboard = DashboardController::new(
        window.as_weak(),
        services.dashboard,
        Rc::clone(&dashboard_worker),
        Rc::clone(&spawn),
    );
    let readme = ReadmeController::new(ReadmeParts {
        window: window.as_weak(),
        services: services.readme,
        worker: Rc::clone(&worker),
        spawn: Rc::clone(&spawn),
        repository: Rc::clone(&controller),
        toasts: Rc::clone(&toasts),
        enabled: settings.show_readme,
    });
    wire_readme(&window, &readme, &controller);
    let folder_reveal = FolderRevealController::new(FolderRevealParts {
        open_folder: services.open_folder,
        repository: Rc::clone(&controller),
        toasts: Rc::clone(&toasts),
        worker: Rc::clone(&worker),
        spawn: Rc::clone(&spawn),
    });
    window.on_branch_reveal_requested(move |index| {
        if let Ok(index) = usize::try_from(index) {
            folder_reveal.reveal_branch(index);
        }
    });
    wire_show_readme(&window, &ui_settings, &readme);
    controller.set_dashboard_offered(settings.show_dashboard);
    wire_show_dashboard(&window, &ui_settings, &controller);
    wire_auto_stage(&window, &ui_settings);
    let editor = FileEditorController::new(FileEditorParts {
        window: window.as_weak(),
        services: services.files.editor,
        worker: Rc::clone(&worker),
        highlight_worker: Rc::clone(&highlight_worker),
        spawn: Rc::clone(&spawn),
        repository: Rc::clone(&controller),
        highlight_delay: HIGHLIGHT_DELAY,
    });
    wire_file_editor(&window, &editor, &controller);
    let open_editor = Rc::clone(&editor);
    let moved_editor = Rc::downgrade(&editor);
    let removed_editor = Rc::downgrade(&editor);
    let discard_changes = Rc::downgrade(&changes);
    let explorer = FileExplorerController::new(FileExplorerParts {
        window: window.as_weak(),
        load: services.files.tree,
        worker: Rc::clone(&worker),
        spawn: Rc::clone(&spawn),
        repository: Rc::clone(&controller),
        entries: services.files.entries,
        clipboard: services.files.clipboard,
        reveal: services.files.reveal,
        remote_file: services.files.remote_file,
        toasts: Rc::clone(&toasts),
        confirmations: Rc::clone(&confirmations),
        links: FileTreeLinks {
            open_in_editor: Rc::new(move |path| open_editor.open(path)),
            moved: Rc::new(move |from, to| {
                if let Some(editor) = moved_editor.upgrade() {
                    editor.paths_moved(from, to);
                }
            }),
            removed: Rc::new(move |path| {
                if let Some(editor) = removed_editor.upgrade() {
                    editor.paths_removed(path);
                }
            }),
            discard: Rc::new(move |path| {
                if let Some(changes) = discard_changes.upgrade() {
                    changes.discard_path(path);
                }
            }),
        },
        collapse_delay: COLLAPSE_DELAY,
    });
    wire_file_explorer(&window, &explorer, &controller);
    let preference_settings = Rc::clone(&ui_settings);
    let file_view = FileViewController::new(FileViewParts {
        window: window.as_weak(),
        services: services.files.view,
        worker: Rc::clone(&worker),
        spawn: Rc::clone(&spawn),
        repository: Rc::clone(&controller),
        toasts: Rc::clone(&toasts),
        preference: ui_settings.file_history(),
        preference_changed: Rc::new(move |preference| {
            preference_settings.set_file_history(preference);
        }),
    });
    wire_file_view(&window, &file_view, &controller);
    controller.set_files_offered(settings.show_files);
    let hidden_explorer = Rc::clone(&explorer);
    let hidden_view = Rc::clone(&file_view);
    wire_show_files(&window, &ui_settings, &controller, move || {
        hidden_explorer.set_shown(false);
        hidden_view.close();
    });
    let requested_view = Rc::downgrade(&file_view);
    explorer.set_file_view(Rc::new(move |request| {
        if let Some(view) = requested_view.upgrade() {
            view.request(request);
        }
    }));
    let code = CodeSurfaceController::new(
        &window,
        services.code,
        Rc::clone(&worker),
        Rc::clone(&spawn),
    );
    wire_code(
        &code,
        &editor,
        &changes,
        &file_view,
        &conflicts,
        &controller,
    );
    wire_changes(
        &window,
        &changes,
        &ChangesPeers {
            dashboard: &dashboard,
            readme: &readme,
            explorer: &explorer,
            editor: &editor,
            file_view: &file_view,
        },
        &controller,
    );
    wire_dashboard(&window, &dashboard, &controller);
    let agent_toolbar = Rc::clone(&toolbar);
    let notification_toolbar = Rc::clone(&toolbar);
    let operations = OperationController::new(OperationParts {
        window: window.as_weak(),
        services: services.operations,
        repository: Rc::clone(&controller),
        conflicts: Rc::clone(&conflicts),
        confirmations: Rc::clone(&confirmations),
        toasts: Rc::clone(&toasts),
        worker: Rc::clone(&operation_worker),
        spawn: Rc::clone(&spawn),
        toolbar,
        save_picker: services.save_picker,
    });
    let auto_fetch = wire_auto_fetch(
        &ui_settings,
        &settings,
        &controller,
        &operations,
        toasts,
        system_fetch_clock(),
    );
    wire_branch_switch(&window, &branch_switch, &operations);
    wire_operations(&window, &operations, &confirmations);
    wire_push_confirmation(&window, &operations, &repo_settings);
    wire_commit_actions(&window, &operations, &controller);
    let notifications = wire_agent_notifications(
        &window,
        &ui_settings,
        &terminal,
        &controller,
        &notification_toolbar,
        services.notifications,
        Rc::clone(&spawn),
        &settings,
    );
    let worktree_operations = Rc::downgrade(&operations);
    terminal.set_worktree_maker(Box::new(move |root, agent, created| {
        if let Some(operations) = worktree_operations.upgrade() {
            operations.create_agent_worktree(root.to_owned(), agent, created);
        }
    }));
    let follow_up = Rc::downgrade(&operations);
    changes.set_follow_up(Rc::new(move |kind| {
        if let Some(operations) = follow_up.upgrade() {
            operations.after_commit(kind);
        }
    }));
    wire_conflicts(&window, &conflicts);
    let banner = Rc::clone(&conflicts);
    controller.add_render_listener(Box::new(move || banner.render_banner()));
    services.credential_prompt.attach(&window);
    wire_credentials(&window, &services.credential_prompt);
    let described = Rc::downgrade(&controller);
    terminal.set_repository_describer(Box::new(move || {
        described.upgrade().and_then(|controller| {
            controller.with_snapshot(|snapshot| snapshot.map(describe_repository))
        })
    }));
    let side_agent = SideAgentController::new(SideAgentParts {
        window: window.as_weak(),
        services: services.side_agent,
        repository: Rc::clone(&controller),
        terminal: Rc::clone(&terminal),
        agent_worker: Rc::clone(&side_agent_worker),
        command_worker: Rc::clone(&operation_worker),
        io_worker: Rc::clone(&worker),
        spawn: Rc::clone(&spawn),
        show_panel: panel_opener(&window, &agent_toolbar, PanelKind::Agent),
        show_terminal: panel_opener(&window, &agent_toolbar, PanelKind::Terminal),
        open_settings: {
            let weak = window.as_weak();
            Box::new(move || {
                if let Some(window) = weak.upgrade() {
                    window.invoke_settings_requested();
                }
            })
        },
    });
    wire_side_agent(&window, &side_agent, &controller, &operations);
    let file_agent = Rc::downgrade(&side_agent);
    explorer.set_agent(Rc::new(move |request| {
        let Some(agent) = file_agent.upgrade() else {
            return;
        };
        match request {
            FileAgentRequest::AddContext(path) => agent.add_context(vec![ContextItem::File(path)]),
            FileAgentRequest::Ask { path, prompt } => {
                agent.ask_in_new_chat(vec![ContextItem::File(path)], &prompt);
            }
        }
    }));
    side_agent.set_agent(settings.ai_agent, settings.terminal_assist);
    side_agent.set_auto_run(settings.agent_auto_run);
    changes.set_agent(settings.ai_agent, settings.terminal_assist);
    changes.set_auto_stage(settings.auto_stage);
    let changes_settings = Rc::downgrade(&changes);
    ui_settings
        .changed
        .borrow_mut()
        .push(Box::new(move |settings| {
            if let Some(changes) = changes_settings.upgrade() {
                changes.set_agent(settings.ai_agent, settings.terminal_assist);
                changes.set_auto_stage(settings.auto_stage);
            }
        }));
    let side_agent_settings = Rc::downgrade(&side_agent);
    ui_settings
        .changed
        .borrow_mut()
        .push(Box::new(move |settings| {
            if let Some(side_agent) = side_agent_settings.upgrade() {
                side_agent.set_agent(settings.ai_agent, settings.terminal_assist);
                side_agent.set_auto_run(settings.agent_auto_run);
            }
        }));
    let auto_run_settings = Rc::downgrade(&ui_settings);
    window
        .global::<AgentBridge>()
        .on_auto_run_toggled(move |enabled| {
            if let Some(settings) = auto_run_settings.upgrade() {
                settings.set_agent_auto_run(enabled);
            }
        });
    let repository_terminal = Rc::clone(&terminal);
    let repository_agent = Rc::downgrade(&side_agent);
    let watch = WatchController::new(window.as_weak(), services.watcher);
    controller.set_repository_listener(Box::new(move |root| {
        watch.set_repository(root);
        repository_terminal.set_repository(root);
        if let Some(agent) = repository_agent.upgrade() {
            agent.set_repository(root);
        }
    }));
    wire_author_photos(&window, &ui_settings, &controller, &avatars);
    controller.set_branch_layout(settings.branch_layout);
    wire_branch_layout(&window, &ui_settings, &controller);
    wire_diff_options(&window, &ui_settings, &controller, &changes, &file_view);
    let repository_sizes = RepositorySizeController::new(
        window.as_weak(),
        services.load_repository_size,
        Rc::clone(&size_worker),
        Rc::clone(&spawn),
        shown_metrics(&settings),
    );
    wire_repository_sizes(&window, &ui_settings, &controller, &repository_sizes);
    wire_storage(
        &window,
        &ui_settings,
        StorageParts {
            services: services.storage,
            worker: Rc::clone(&worker),
            spawn: Rc::clone(&spawn),
            controller: Rc::clone(&controller),
            avatars: Rc::clone(&avatars),
        },
    );
    let agents = AgentDetection::new(
        services.detect_agents,
        Rc::clone(&agent_worker),
        spawn,
        agents_listener(&window, &ui_settings, Some(&terminal), Some(&side_agent)),
    );
    wire_ai_agent(&window, &ui_settings, &agents);
    agents.refresh();
    controller.start(settings.startup == StartupView::LatestRepository);
    let activated_changes = Rc::clone(&changes);
    let train = wire_idle_train(
        &window,
        &ui_settings,
        &controller,
        settings.idle_train,
        system_train_clock(),
    );
    wire_activation(
        &window,
        activation,
        move || {
            refresh_greeting();
            // Files may have changed in other programs.
            activated_changes.refresh_if_shown();
            // Remotes may have changed while the window was in the background.
            auto_fetch.window_focused();
        },
        {
            let terminal = Rc::clone(&terminal);
            move |activity| {
                if let WindowActivity::Focused(focused) = activity {
                    terminal.set_window_focused(focused);
                    notifications.set_window_focused(focused);
                }
                train.on_activity(activity);
            }
        },
    );

    let result = window.run();

    // Answers a credential prompt still waiting, so git can stop.
    services.credential_prompt.detach();

    // Write any settings still queued and finish repository work before the
    // process exits.
    settings_writer.finish();
    // End the shell; one still starting on the worker ends when its
    // unused result is dropped.
    terminal.finish();
    worker.finish();
    highlight_worker.detach();
    // A size measurement stops soon after it is cancelled.
    repository_sizes.finish();
    size_worker.finish();
    // Dashboard reads only read; git stops soon after they are cancelled.
    dashboard.finish();
    dashboard_worker.detach();
    // A network operation may wait on a remote; it holds nothing that must
    // be saved, so do not wait for it.
    operation_worker.detach();
    // Photo lookups may wait on the network; they hold nothing that must be
    // saved (cache files are replaced atomically), so do not wait for them.
    avatars.cancel_pending();
    avatar_pool.detach();
    // Detection only reads; a login shell it started ends on its own.
    agent_worker.detach();
    // An agent request is cancelled by `terminal.finish()`; its process is
    // killed by the worker, which holds nothing that must be saved.
    assist_worker.detach();
    // Same for the agent chat; its conversation was saved as it changed.
    side_agent.finish();
    side_agent_worker.detach();
    // Same for an AI commit message being written.
    changes.finish();
    draft_worker.detach();
    // A download in progress is cancelled (its partial file deleted);
    // checks hold nothing that must be saved.
    updates.finish();
    update_worker.detach();
    result.map_err(GuiError::from)?;
    Ok(if updates.relaunch_requested() {
        RunOutcome::Relaunch
    } else {
        RunOutcome::Exit
    })
}

/// Runs futures on the Slint event loop.
fn event_loop_spawner() -> LocalSpawner {
    Rc::new(|future| {
        if let Err(error) = slint::spawn_local(future) {
            tracing::error!(%error, "could not schedule UI work");
        }
    })
}

/// Shows every code pane in the embedded code editor, where there is one.
fn wire_code(
    code: &Rc<CodeSurfaceController>,
    editor: &Rc<FileEditorController>,
    changes: &Rc<ChangesController>,
    file_view: &Rc<FileViewController>,
    conflicts: &Rc<ConflictController>,
    repository: &Rc<RepositoryController>,
) {
    editor.set_code(Rc::clone(code));
    changes.set_code(Rc::clone(code));
    file_view.set_code(Rc::clone(code));
    conflicts.set_code(Rc::clone(code));
    let opened = Rc::downgrade(repository);
    let prepared = Rc::clone(code);
    repository.add_opened_listener(Box::new(move || {
        if opened
            .upgrade()
            .is_some_and(|repository| repository.repository_root().is_some())
        {
            prepared.prepare();
        }
    }));
    let shown = Rc::downgrade(repository);
    let code = Rc::clone(code);
    repository.add_render_listener(Box::new(move || {
        if let Some(repository) = shown.upgrade() {
            code.show_diff(CodePane::Commit, repository.shown_diff());
        }
    }));
}

/// Connects repository settings: the dialog, its banner, and the Tags
/// section's folder menus, drag and drop, and dialog. Folders and settings
/// are read each time a repository finishes loading.
fn wire_repo_settings(
    window: &MainWindow,
    settings: &Rc<RepoSettingsController>,
    controller: &Rc<RepositoryController>,
) {
    let bridge = window.global::<RepoSettingsBridge>();
    let opened = Rc::downgrade(settings);
    controller.add_opened_listener(Box::new(move || {
        if let Some(settings) = opened.upgrade() {
            settings.repository_opened();
        }
    }));
    let open = Rc::clone(settings);
    bridge.on_open_requested(move || open.open(None));
    let close = Rc::clone(settings);
    bridge.on_close_requested(move || close.close());
    let enable = Rc::clone(settings);
    bridge.on_enable_requested(move || enable.enable());
    let apply = Rc::clone(settings);
    bridge.on_apply_requested(move |applied| apply.set_applied(applied));
    let choose = Rc::clone(settings);
    bridge.on_choice_selected(move |index, choice| {
        if let (Ok(index), Ok(choice)) = (usize::try_from(index), usize::try_from(choice)) {
            choose.choose(index, choice);
        }
    });
    let text = Rc::clone(settings);
    bridge.on_text_entered(move |index, value| {
        if let Ok(index) = usize::try_from(index) {
            text.enter_text(index, &value);
        }
    });
    let review = Rc::clone(settings);
    bridge.on_banner_review(move || review.review());
    let dismiss = Rc::clone(settings);
    bridge.on_banner_dismissed(move || dismiss.dismiss_banner());
    let menu = Rc::clone(settings);
    bridge.on_tag_menu(move |action, index, target| {
        menu.tag_menu(
            action,
            usize::try_from(index).ok(),
            usize::try_from(target).ok(),
        );
    });
    let drop = Rc::clone(settings);
    bridge.on_tag_dropped(move |from, to| {
        if let Ok(from) = usize::try_from(from) {
            drop.tag_dropped(from, usize::try_from(to).ok());
        }
    });
    let edited = Rc::clone(settings);
    bridge.on_folder_name_edited(move |name| edited.folder_name_edited(&name));
    let confirmed = Rc::clone(settings);
    bridge.on_folder_dialog_confirmed(move |name, pattern| {
        confirmed.folder_dialog_confirmed(&name, &pattern);
    });
    let cancelled = Rc::clone(settings);
    bridge.on_folder_dialog_cancelled(move || cancelled.folder_dialog_cancelled());
    let edited = Rc::clone(settings);
    bridge.on_link_edited(move || edited.link_edited());
    let saved = Rc::clone(settings);
    bridge.on_link_saved(move || saved.link_saved());
    let removed = Rc::clone(settings);
    bridge.on_link_removed(move |index| {
        if let Ok(index) = usize::try_from(index) {
            removed.link_removed(index);
        }
    });
    let moved = Rc::clone(settings);
    bridge.on_link_moved(move |from, to| {
        if let (Ok(from), Ok(to)) = (usize::try_from(from), usize::try_from(to)) {
            moved.link_moved(from, to);
        }
    });
    let requested = Rc::clone(settings);
    bridge.on_profile_editor_requested(move || requested.profile_editor_requested());
    let edited = Rc::clone(settings);
    bridge.on_profile_edited(move || edited.profile_edited());
    let added = Rc::clone(settings);
    bridge.on_profile_added(move || added.profile_added());
    let removed = Rc::clone(settings);
    bridge.on_profile_removed(move |branch| removed.profile_removed(&branch));
}

/// Connects the clone dialog.
fn wire_clone(window: &MainWindow, clones: &Rc<CloneController>) {
    let bridge = window.global::<CloneBridge>();
    let open = Rc::clone(clones);
    bridge.on_open_requested(move || open.open());
    let url = Rc::clone(clones);
    bridge.on_url_edited(move |text| url.url_edited(&text));
    let name = Rc::clone(clones);
    bridge.on_name_edited(move |text| name.name_edited(&text));
    let choose = Rc::clone(clones);
    bridge.on_choose_location(move || choose.choose_location());
    let confirmed = Rc::clone(clones);
    bridge.on_confirmed(move || confirmed.confirmed());
    let cancelled = Rc::clone(clones);
    bridge.on_cancelled(move || cancelled.cancelled());
}

/// Connects the repository menu, history, and changed-file callbacks.
fn wire_repository(window: &MainWindow, controller: &Rc<RepositoryController>) {
    let open = Rc::clone(controller);
    window.on_open_repository_requested(move || open.choose_folder());
    let initialize = Rc::clone(controller);
    window.on_initialize_repository_requested(move || initialize.choose_folder_to_initialize());

    let recent = Rc::clone(controller);
    window.on_recent_repository_selected(move |index| {
        if let Ok(index) = usize::try_from(index) {
            recent.open_recent(index);
        }
    });

    let sections = Rc::clone(controller);
    window.on_sidebar_section_toggled(move |kind| {
        sections.toggle_section(section_kind_from_slint(kind));
    });

    let items = Rc::clone(controller);
    window.on_sidebar_item_selected(move |kind, index| {
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        match section_kind_from_slint(kind) {
            // A folder opens or closes; a branch is picked.
            SidebarSectionKind::Branches => match items.branch_row(index) {
                Some(crate::presenters::BranchRow::Folder(path)) => {
                    items.toggle_branch_folder(&path);
                }
                Some(crate::presenters::BranchRow::Branch(branch)) => items.select_branch(branch),
                None => {}
            },
            // A folder opens or closes; a remote-tracking branch is picked.
            SidebarSectionKind::Remotes => match items.remote_row(index) {
                Some(crate::presenters::BranchRow::Folder(path)) => {
                    items.toggle_remote_folder(&path);
                }
                Some(crate::presenters::BranchRow::Branch(branch)) => items.select_remote(branch),
                None => {}
            },
            // A folder opens or closes; a tag is picked.
            SidebarSectionKind::Tags => match items.tag_row(index) {
                Some(crate::presenters::TagRow::Folder(path)) => items.toggle_folder(&path),
                Some(crate::presenters::TagRow::Tag(tag)) => items.select_tag(tag),
                None => {}
            },
            SidebarSectionKind::Stashes => items.select_stash(index),
            SidebarSectionKind::Bookmarks => items.pick_bookmark(index),
            _ => {}
        }
    });

    let rows = Rc::clone(controller);
    window.on_commit_selected(move |index| {
        if let Ok(index) = usize::try_from(index) {
            rows.select_row(index);
        }
    });

    let history = window.global::<HistoryBridge>();
    let filter = Rc::clone(controller);
    history.on_filter_toggled(move |kind| filter.toggle_history_filter(history_filter(kind)));
    let step = Rc::clone(controller);
    history.on_step_selection(move |delta| {
        if let Ok(delta) = isize::try_from(delta) {
            step.step_selection(delta);
        }
    });
    let copy = Rc::clone(controller);
    history.on_copy_selected(move || copy.copy_selected_commit_id());
    let close = Rc::clone(controller);
    history.on_close_details(move || close.close_details());

    // Closing the inspector hides the commit details and, where the agent
    // lives in the inspector (not floating), the agent too.
    let close = Rc::clone(controller);
    let weak = window.as_weak();
    window.on_inspector_close_requested(move || {
        close.close_details();
        if let Some(window) = weak.upgrade()
            && window.get_agent_open()
            && window.get_layout_mode() != crate::ui::LayoutMode::Floating
        {
            window.invoke_toggle_agent_requested();
        }
    });

    let copy = Rc::clone(controller);
    window.on_commit_copy_requested(move |index| {
        if let Ok(index) = usize::try_from(index) {
            copy.copy_commit_id(index);
        }
    });

    let files = Rc::clone(controller);
    window.on_file_selected(move |index| {
        if let Ok(index) = usize::try_from(index) {
            files.select_file(index);
        }
    });
}

/// Connects the branch menu and the switch-branch dialog. Takes over the
/// toolbar's action callback: Switch branch fills the menu, other actions
/// go to the operation controller.
fn wire_branch_switch(
    window: &MainWindow,
    controller: &Rc<BranchSwitchController>,
    operations: &Rc<OperationController>,
) {
    let menu = Rc::clone(controller);
    let actions = Rc::clone(operations);
    window.on_toolbar_action_requested(move |action| match toolbar_action_from_slint(action) {
        ToolbarAction::SwitchBranch => menu.menu_opened(),
        other => actions.action(other),
    });

    let search = Rc::clone(controller);
    window.on_branch_search_changed(move |text| search.search_changed(&text));

    let pick = Rc::clone(controller);
    window.on_branch_picked(move |index| {
        if let Ok(index) = usize::try_from(index) {
            pick.picked(index);
        }
    });

    let checkout = Rc::clone(controller);
    window.on_commit_checkout_requested(move |index| {
        if let Ok(index) = usize::try_from(index) {
            checkout.checkout_commit(index);
        }
    });

    let branch = Rc::clone(controller);
    window.on_branch_checkout_requested(move |index| {
        if let Ok(index) = usize::try_from(index) {
            branch.checkout_branch(index);
        }
    });

    let remote = Rc::clone(controller);
    window.on_remote_branch_checkout_requested(move |index| {
        if let Ok(index) = usize::try_from(index) {
            remote.checkout_remote_branch(index);
        }
    });

    let cancel = Rc::clone(controller);
    window.on_switch_cancelled(move || cancel.cancelled());
    let plain = Rc::clone(controller);
    window.on_switch_confirmed(move || plain.confirmed(SwitchMode::Plain));
    let stash = Rc::clone(controller);
    window.on_stash_and_switch_confirmed(move || stash.confirmed(SwitchMode::StashFirst));
}

/// The stash command a Slint [`StashAction`] asks for.
fn stash_command_from_slint(action: StashAction) -> StashCommand {
    match action {
        StashAction::Apply => StashCommand::Apply,
        StashAction::Pop => StashCommand::Pop,
        StashAction::Drop => StashCommand::Drop,
    }
}

/// Connects the operation dialogs and confirmations.
/// Asks before pushing a branch whose profile requires it: the lookup
/// reads the profiles repository settings loaded, and the dialog's answer
/// goes back to the operations.
fn wire_push_confirmation(
    window: &MainWindow,
    operations: &Rc<OperationController>,
    settings: &Rc<RepoSettingsController>,
) {
    let profiles = Rc::downgrade(settings);
    operations.set_profile_lookup(Rc::new(move |branch| {
        profiles
            .upgrade()
            .and_then(|settings| settings.profile_for(branch))
    }));
    let bridge = window.global::<ProfileBridge>();
    let confirmed = Rc::clone(operations);
    bridge.on_push_confirmed(move || confirmed.push_confirmed());
    let cancelled = Rc::clone(operations);
    bridge.on_push_cancelled(move || cancelled.push_cancelled());
}

/// Connects the Push to… dialog and its question about creating a remote
/// branch.
fn wire_push_to(window: &MainWindow, operations: &Rc<OperationController>) {
    let dialog = window.global::<crate::ui::PushToBridge>();
    let controller = Rc::clone(operations);
    dialog.on_remote_picked(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.push_to_remote_picked(index);
        }
    });
    let controller = Rc::clone(operations);
    dialog.on_name_edited(move |text| controller.push_to_name_edited(&text));
    let controller = Rc::clone(operations);
    dialog.on_branch_picked(move |row| {
        if let Ok(row) = usize::try_from(row) {
            controller.push_to_branch_picked(row);
        }
    });
    let controller = Rc::clone(operations);
    dialog.on_track_toggled(move |track| controller.push_to_track_toggled(track));
    let controller = Rc::clone(operations);
    dialog.on_confirmed(move || controller.push_to_confirmed());
    let controller = Rc::clone(operations);
    dialog.on_cancelled(move || controller.dialog_cancelled());
    let controller = Rc::clone(operations);
    dialog.on_create_confirmed(move || controller.push_to_create_confirmed());
    let controller = Rc::clone(operations);
    dialog.on_create_cancelled(move || controller.push_to_create_cancelled());
}

fn wire_operations(
    window: &MainWindow,
    operations: &Rc<OperationController>,
    confirmations: &Rc<Confirmations>,
) {
    let controller = Rc::clone(operations);
    window.on_create_branch_name_edited(move |text| controller.branch_name_edited(&text));
    let controller = Rc::clone(operations);
    window.on_create_branch_confirmed(move |name, base, switch| {
        if let Ok(base) = usize::try_from(base) {
            controller.create_branch_confirmed(&name, base, switch);
        }
    });
    let controller = Rc::clone(operations);
    window.on_stash_confirmed(move |message, untracked| {
        controller.stash_confirmed(message.into(), untracked);
    });
    let controller = Rc::clone(operations);
    window.on_integrate_confirmed(move |branch, mode, autostash| {
        if let Ok(branch) = usize::try_from(branch) {
            controller.integrate_confirmed(branch, merge_mode_from_slint(mode), autostash);
        }
    });
    let controller = Rc::clone(operations);
    window.on_branch_merge_requested(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.merge_branch(index);
        }
    });
    let controller = Rc::clone(operations);
    window.on_branch_delete_requested(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.delete_branch(index);
        }
    });
    let controller = Rc::clone(operations);
    window.on_remote_branch_delete_requested(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.delete_remote_row(index);
        }
    });
    let controller = Rc::clone(operations);
    window
        .global::<StashBridge>()
        .on_action(move |action, index| {
            controller.stash_command(
                stash_command_from_slint(action),
                usize::try_from(index).ok(),
            );
        });
    let controller = Rc::clone(operations);
    window.global::<WorktreeBridge>().on_delete(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.remove_worktree(index);
        }
    });
    let controller = Rc::clone(operations);
    window.on_add_remote_requested(move || controller.action(ToolbarAction::AddRemote));
    let controller = Rc::clone(operations);
    window.on_add_remote_edited(move |name, url| controller.remote_edited(&name, &url));
    let controller = Rc::clone(operations);
    window.on_add_remote_confirmed(move |name, url| controller.add_remote_confirmed(&name, &url));
    let controller = Rc::clone(operations);
    window.on_operation_dialog_cancelled(move || controller.dialog_cancelled());
    let confirm = Rc::clone(confirmations);
    window.on_confirm_accepted(move |option| confirm.accept(option));
}

/// Connects the commit rows' context menu, the commit dialog, and the
/// sidebar's bookmarks to the operation controller; bookmarks load whenever
/// a repository opens.
fn wire_commit_actions(
    window: &MainWindow,
    operations: &Rc<OperationController>,
    repository: &Rc<RepositoryController>,
) {
    let history = window.global::<HistoryBridge>();
    let controller = Rc::clone(operations);
    history.on_commit_action(move |action, index| {
        if let Ok(index) = usize::try_from(index) {
            controller.commit_action(commit_action_from_slint(action), index);
        }
    });
    let controller = Rc::clone(operations);
    history.on_remove_bookmark(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.remove_bookmark(index);
        }
    });
    wire_push_to(window, operations);
    let dialog = window.global::<crate::ui::CommitDialogBridge>();
    let controller = Rc::clone(operations);
    dialog.on_name_edited(move |text| controller.commit_name_edited(&text));
    let controller = Rc::clone(operations);
    dialog.on_confirmed(move || controller.commit_dialog_confirmed());
    let controller = Rc::clone(operations);
    dialog.on_cancelled(move || controller.dialog_cancelled());
    let weak = Rc::downgrade(operations);
    repository.set_bookmark_picker(Rc::new(move |index| {
        if let Some(controller) = weak.upgrade() {
            controller.select_bookmark(index);
        }
    }));
    let weak = Rc::downgrade(operations);
    repository.add_opened_listener(Box::new(move || {
        if let Some(controller) = weak.upgrade() {
            controller.load_bookmarks();
        }
    }));
}

/// Connects the credential dialog: the answer goes back to the waiting git
/// command and the dialog closes (clearing the typed secret).
fn wire_credentials(window: &MainWindow, prompt: &std::sync::Arc<GuiCredentialPrompt>) {
    let weak = window.as_weak();
    let submitted = std::sync::Arc::clone(prompt);
    window.on_credential_submitted(move |answer| {
        if let Some(window) = weak.upgrade() {
            apply_credential(&window, None);
        }
        submitted.answer(Some(answer.into()));
    });
    let weak = window.as_weak();
    let cancelled = std::sync::Arc::clone(prompt);
    window.on_credential_cancelled(move || {
        if let Some(window) = weak.upgrade() {
            apply_credential(&window, None);
        }
        cancelled.answer(None);
    });
}

/// Connects the banner and the conflict resolver.
/// Connects the Changes screen (and the sidebar's workspace entries) to
/// `changes`, and keeps it following the repository `repository` opens.
/// Controllers that follow the Changes screen's view switching and file
/// events.
struct ChangesPeers<'a> {
    dashboard: &'a Rc<DashboardController>,
    readme: &'a Rc<ReadmeController>,
    explorer: &'a Rc<FileExplorerController>,
    editor: &'a Rc<FileEditorController>,
    file_view: &'a Rc<FileViewController>,
}

fn wire_changes(
    window: &MainWindow,
    changes: &Rc<ChangesController>,
    peers: &ChangesPeers<'_>,
    repository: &Rc<RepositoryController>,
) {
    use crate::bindings::{
        active_view_from_slint, change_list_from_slint, commit_kind_from_slint,
        hunk_action_from_slint,
    };
    let bridge = window.global::<ChangesBridge>();
    let controller = Rc::clone(changes);
    let shown = Rc::clone(peers.dashboard);
    let readme = Rc::clone(peers.readme);
    let explorer = Rc::clone(peers.explorer);
    let file_view = Rc::clone(peers.file_view);
    bridge.on_view_selected(move |view| {
        let view = active_view_from_slint(view);
        controller.show_view(view);
        shown.view_shown(view);
        readme.view_shown(view);
        // Picking a screen leaves the file tree for the sections, and
        // closes the file view over it.
        explorer.set_shown(false);
        file_view.close();
    });
    let controller = Rc::clone(changes);
    bridge.on_row_selected(move |list, index| {
        if let Ok(index) = usize::try_from(index) {
            controller.select(change_list_from_slint(list), index);
        }
    });
    let controller = Rc::clone(changes);
    bridge.on_row_toggled(move |list, index| {
        if let Ok(index) = usize::try_from(index) {
            controller.toggle_row(change_list_from_slint(list), index);
        }
    });
    let controller = Rc::clone(changes);
    bridge.on_all_toggled(move |list| controller.toggle_all(change_list_from_slint(list)));
    let controller = Rc::clone(changes);
    bridge.on_row_discarded(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.discard_row(index);
        }
    });
    let controller = Rc::clone(changes);
    bridge.on_discard_all(move || controller.discard_all());
    let controller = Rc::clone(changes);
    bridge.on_copy_path(move |list, index| {
        if let Ok(index) = usize::try_from(index) {
            controller.copy_path(change_list_from_slint(list), index);
        }
    });
    let controller = Rc::clone(changes);
    bridge.on_move_selection(move |delta| {
        controller.move_selection(isize::try_from(delta).unwrap_or_default());
    });
    let controller = Rc::clone(changes);
    bridge.on_toggle_selected(move || controller.toggle_selected());
    let controller = Rc::clone(changes);
    bridge.on_discard_selected(move || controller.discard_selected());
    let controller = Rc::clone(changes);
    bridge.on_hunk_action(move |hunk, action| {
        if let Ok(hunk) = usize::try_from(hunk) {
            controller.hunk_action(hunk, hunk_action_from_slint(action));
        }
    });
    let controller = Rc::clone(changes);
    bridge.on_message_edited(move |text| controller.message_edited(&text));
    let controller = Rc::clone(changes);
    bridge.on_history_step(move |older, text, cursor| {
        usize::try_from(cursor).is_ok_and(|cursor| controller.history_step(older, &text, cursor))
    });
    let controller = Rc::clone(changes);
    bridge.on_commit(move |kind| controller.commit(commit_kind_from_slint(kind)));
    let controller = Rc::clone(changes);
    bridge.on_resolve_conflicts(move || controller.resolve_conflicts());
    let controller = Rc::clone(changes);
    bridge.on_draft_message(move || controller.draft_message());
    let controller = Rc::clone(changes);
    let explorer = Rc::clone(peers.explorer);
    bridge.on_files_changed(move |repository| {
        controller.files_changed(repository);
        if !repository {
            explorer.files_changed();
        }
    });
    let controller = Rc::clone(changes);
    let editor = Rc::clone(peers.editor);
    bridge.on_edit_file(move |list, index| {
        if let Ok(index) = usize::try_from(index)
            && let Some(path) = controller.row_path(change_list_from_slint(list), index)
        {
            editor.open(&path);
        }
    });
    let controller = Rc::downgrade(changes);
    repository.add_opened_listener(Box::new(move || {
        if let Some(controller) = controller.upgrade() {
            controller.repository_changed();
        }
    }));
}

/// Connects the Dashboard screen: follows the open repository (and its
/// working copy), and handles the range, refresh, ownership, filter, and
/// branch or tag picks (shown in the History).
fn wire_dashboard(
    window: &MainWindow,
    dashboard: &Rc<DashboardController>,
    repository: &Rc<RepositoryController>,
) {
    use crate::bindings::range_from_slint;

    let weak_repository = Rc::downgrade(repository);
    let followed = Rc::downgrade(dashboard);
    repository.add_render_listener(Box::new(move || {
        if let (Some(repository), Some(dashboard)) = (weak_repository.upgrade(), followed.upgrade())
        {
            repository.with_snapshot(|snapshot| dashboard.repository_changed(snapshot));
        }
    }));

    let bridge = window.global::<DashboardBridge>();
    let controller = Rc::clone(dashboard);
    bridge.on_range_selected(move |range| controller.set_range(range_from_slint(range)));
    let controller = Rc::clone(dashboard);
    bridge.on_refresh(move || controller.refresh());
    let controller = Rc::clone(dashboard);
    bridge.on_compute_ownership(move || controller.compute_ownership());
    let controller = Rc::clone(dashboard);
    bridge.on_cancel_ownership(move || controller.cancel_ownership());
    let controller = Rc::clone(dashboard);
    bridge.on_habits_author_selected(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.set_habits_author(index);
        }
    });
    let weak_window = window.as_weak();
    let refs = Rc::clone(repository);
    bridge.on_ref_selected(move |name, tag| {
        let index = refs.with_snapshot(|snapshot| {
            let snapshot = snapshot?;
            if tag {
                snapshot
                    .tags
                    .iter()
                    .position(|each| each.name == name.as_str())
            } else {
                snapshot
                    .local_branches
                    .iter()
                    .position(|each| each.name == name.as_str())
            }
        });
        let Some(index) = index else {
            return;
        };
        // Through the sidebar's path, so every screen follows.
        if let Some(window) = weak_window.upgrade() {
            window
                .global::<ChangesBridge>()
                .invoke_view_selected(crate::ui::ActiveView::History);
        }
        if tag {
            refs.select_tag(index);
        } else {
            refs.select_branch(index);
        }
    });
}

fn wire_conflicts(window: &MainWindow, conflicts: &Rc<ConflictController>) {
    let controller = Rc::clone(conflicts);
    window.on_banner_resolve_requested(move || controller.open());
    let controller = Rc::clone(conflicts);
    window.on_banner_continue_requested(move || controller.continue_operation());
    let controller = Rc::clone(conflicts);
    window.on_banner_abort_requested(move || controller.abort_requested());
    let controller = Rc::clone(conflicts);
    window.on_resolver_file_selected(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.file_selected(index);
        }
    });
    let controller = Rc::clone(conflicts);
    window.on_resolver_hunk_chosen(move |index, choice| {
        if let Ok(index) = usize::try_from(index) {
            controller.hunk_chosen(index, hunk_choice_from_slint(choice));
        }
    });
    let controller = Rc::clone(conflicts);
    window.on_resolver_all_chosen(move |choice| {
        controller.all_chosen(hunk_choice_from_slint(choice));
    });
    let controller = Rc::clone(conflicts);
    window.on_resolver_result_edited(move |text| controller.result_edited(text.into()));
    let controller = Rc::clone(conflicts);
    window.on_resolver_reset_edits(move || controller.reset_edits());
    let controller = Rc::clone(conflicts);
    window.on_resolver_mark_resolved(move || controller.mark_resolved());
    let controller = Rc::clone(conflicts);
    window.on_resolver_side_chosen(move |current, delete| {
        controller.side_chosen(current, delete);
    });
    let controller = Rc::clone(conflicts);
    window.on_resolver_closed(move || controller.close());
}

/// Called with the settings after each change.
type SettingsListener = Box<dyn Fn(&UserSettings)>;

/// UI-thread state shared by the title bar and the settings dialog. Both
/// show and change the theme, so they are updated together; the dialog also
/// changes the interface language.
struct UiSettings {
    /// Shared with the repository controller, which sets the repository name.
    title_bar: Rc<RefCell<TitleBarViewModel>>,
    dialog: RefCell<SettingsViewModel>,
    /// The user's current settings, as last saved.
    settings: RefCell<UserSettings>,
    writer: Rc<SettingsWriter>,
    /// Called, in order, after the settings dialog opens.
    opened: RefCell<Vec<Box<dyn Fn()>>>,
    /// Called, in order, with the settings after each change.
    changed: RefCell<Vec<SettingsListener>>,
}

impl UiSettings {
    /// Applies theme `preference` to the whole window, shows it in the title
    /// bar and settings dialog, and saves it in the background.
    fn set_theme(&self, window: &MainWindow, preference: ThemePreference) {
        match preference {
            ThemePreference::System => window.invoke_follow_system_color_scheme(),
            ThemePreference::Dark => window.invoke_set_color_scheme(true),
            ThemePreference::Light => window.invoke_set_color_scheme(false),
        }
        let theme = ThemeMode::from_dark(window.global::<Theme>().get_dark());

        let mut title_bar = self.title_bar.borrow_mut();
        title_bar.theme = theme;
        apply_title_bar(window, &title_bar);
        drop(title_bar);

        let mut dialog = self.dialog.borrow_mut();
        dialog.theme = theme_choice(preference);
        apply_settings(window, &dialog);
        drop(dialog);

        self.update(|settings| settings.with_theme(preference));
        self.saved();
    }

    /// Shows the whole window in `language` (translated strings and layout
    /// direction), shows it in the settings dialog, and saves it in the
    /// background.
    fn set_language(&self, window: &MainWindow, language: Language) {
        apply_language(window, language);

        let mut dialog = self.dialog.borrow_mut();
        dialog.language = language_choice(language);
        apply_settings(window, &dialog);
        drop(dialog);

        self.update(|settings| settings.with_language(language));
        self.saved();
    }

    /// Shows `startup` in the settings dialog and saves it in the background.
    fn set_startup(&self, window: &MainWindow, startup: StartupView) {
        self.update_dialog(window, |dialog| dialog.startup = startup_choice(startup));
        self.update(|settings| settings.with_startup_view(startup));
        self.saved();
    }

    /// Shows `layout` in the settings dialog and saves it in the background.
    fn set_branch_layout(&self, window: &MainWindow, layout: BranchLayout) {
        self.update_dialog(window, |dialog| dialog.branch_layout = layout);
        self.update(|settings| settings.with_branch_layout(layout));
        self.saved();
    }

    /// Saves how diffs are shown, in the background.
    fn set_diff_view(&self, diff_view: DiffViewPreference) {
        self.update(|settings| settings.with_diff_view(diff_view));
        self.saved();
    }

    /// How diffs are shown, as last saved.
    fn diff_view(&self) -> DiffViewPreference {
        self.settings.borrow().diff_view
    }

    /// Saves the file history's view and timeline range, in the background.
    fn set_file_history(&self, preference: FileHistoryPreference) {
        self.update(|settings| settings.with_file_history(preference));
        self.saved();
    }

    /// The file history's view and timeline range, as last saved.
    fn file_history(&self) -> FileHistoryPreference {
        self.settings.borrow().file_history
    }

    /// Shows the Auto stage choice in the settings dialog and saves it in
    /// the background; listeners pass it on to the commit box.
    fn set_auto_stage(&self, window: &MainWindow, enabled: bool) {
        self.update_dialog(window, |dialog| dialog.auto_stage = enabled);
        self.update(|settings| settings.with_auto_stage(enabled));
        self.saved();
    }

    /// Shows the beta updates choice in the settings dialog and saves it in
    /// the background; listeners pass it on to the update checks.
    fn set_beta_updates(&self, window: &MainWindow, enabled: bool) {
        self.update_dialog(window, |dialog| dialog.beta_updates = enabled);
        self.update(|settings| settings.with_beta_updates(enabled));
        self.saved();
    }

    /// Shows the agent-notifications choice in the settings dialog and
    /// saves it in the background.
    fn set_agent_notifications(&self, window: &MainWindow, enabled: bool) {
        self.update_dialog(window, |dialog| dialog.agent_notifications = enabled);
        self.update(|settings| settings.with_agent_notifications(enabled));
        self.saved();
    }

    /// Shows the keep-terminal-sessions choice in the settings dialog and
    /// saves it in the background.
    fn set_keep_terminal_sessions(&self, window: &MainWindow, enabled: bool) {
        self.update_dialog(window, |dialog| dialog.keep_terminal_sessions = enabled);
        self.update(|settings| settings.with_keep_terminal_sessions(enabled));
        self.saved();
    }

    /// Shows the idle train choice in the settings dialog and saves it in
    /// the background.
    fn set_idle_train(&self, window: &MainWindow, enabled: bool) {
        self.update_dialog(window, |dialog| dialog.idle_train = enabled);
        self.update(|settings| settings.with_idle_train(enabled));
        self.saved();
    }

    /// Shows the Readme choice in the settings dialog and saves it in the
    /// background.
    fn set_show_readme(&self, window: &MainWindow, shown: bool) {
        self.update_dialog(window, |dialog| dialog.show_readme = shown);
        self.update(|settings| settings.with_show_readme(shown));
        self.saved();
    }

    /// Shows the Dashboard choice in the settings dialog and saves it in
    /// the background.
    fn set_show_dashboard(&self, window: &MainWindow, shown: bool) {
        self.update_dialog(window, |dialog| dialog.show_dashboard = shown);
        self.update(|settings| settings.with_show_dashboard(shown));
        self.saved();
    }

    /// Shows the Files choice in the settings dialog and saves it in the
    /// background.
    fn set_show_files(&self, window: &MainWindow, shown: bool) {
        self.update_dialog(window, |dialog| dialog.show_files = shown);
        self.update(|settings| settings.with_show_files(shown));
        self.saved();
    }

    /// Shows the author photos choice in the settings dialog and saves it
    /// in the background.
    fn set_author_photos(&self, window: &MainWindow, enabled: bool) {
        self.update_dialog(window, |dialog| dialog.author_photos = enabled);
        self.update(|settings| settings.with_author_photos(enabled));
        self.saved();
    }

    /// Applies `change` to the Status bar size switches, shows them in the
    /// settings dialog, and saves them in the background.
    fn set_status_sizes(
        &self,
        window: &MainWindow,
        change: impl FnOnce(UserSettings) -> UserSettings,
    ) {
        let settings = change(self.settings.borrow().clone());
        self.update_dialog(window, |dialog| {
            dialog.show_repository_size = settings.status_repository_size;
            dialog.show_directory_size = settings.status_directory_size;
        });
        *self.settings.borrow_mut() = settings;
        self.saved();
    }

    /// Shows `agent` in the settings dialog and saves it in the background.
    fn set_ai_agent(&self, window: &MainWindow, agent: Option<AiAgent>) {
        self.update_dialog(window, |dialog| dialog.agent = agent_choice(agent));
        self.update(|settings| settings.with_ai_agent(agent));
        self.saved();
    }

    /// Saves whether the agent chat runs commands by itself.
    fn set_agent_auto_run(&self, enabled: bool) {
        self.update(|settings| settings.with_agent_auto_run(enabled));
        self.saved();
    }

    /// Replaces the current settings with `change` applied to them (does
    /// not save; see [`Self::saved`]).
    fn update(&self, change: impl FnOnce(UserSettings) -> UserSettings) {
        let current = self.settings.borrow().clone();
        *self.settings.borrow_mut() = change(current);
    }

    /// Saves the current settings in the background and tells the change
    /// listeners.
    fn saved(&self) {
        let settings = self.settings.borrow().clone();
        self.writer.save(settings.clone());
        for listener in self.changed.borrow().iter() {
            listener(&settings);
        }
    }

    /// Saves the panel sizes the window shows, in the background, when they
    /// changed since the last save. No listener cares about panel sizes, so
    /// none is told.
    fn save_panel_sizes(&self, window: &MainWindow) {
        let sizes = panel_sizes(window);
        if self.settings.borrow().panel_sizes == sizes {
            return;
        }
        self.update(|settings| settings.with_panel_sizes(sizes));
        self.writer.save(self.settings.borrow().clone());
    }

    /// Shows `assist` in the settings dialog and saves it in the background.
    fn set_terminal_assist(&self, window: &MainWindow, assist: TerminalAssistSettings) {
        self.update_dialog(window, |dialog| dialog.assist = assist_choices(assist));
        self.update(|settings| settings.with_terminal_assist(assist));
        self.saved();
    }

    /// Changes the terminal assist settings with `change`.
    fn change_terminal_assist(
        &self,
        window: &MainWindow,
        change: impl FnOnce(&mut TerminalAssistSettings),
    ) {
        let mut assist = self.settings.borrow().terminal_assist;
        change(&mut assist);
        self.set_terminal_assist(window, assist);
    }

    /// Opens the settings dialog on `category`.
    fn open(&self, window: &MainWindow, category: SettingsCategory) {
        self.update_dialog(window, |dialog| open_settings_on(dialog, category));
        for opened in self.opened.borrow().iter() {
            opened();
        }
    }

    /// Applies `change` to the settings dialog and shows the result.
    fn update_dialog(&self, window: &MainWindow, change: impl FnOnce(&mut SettingsViewModel)) {
        let mut dialog = self.dialog.borrow_mut();
        change(&mut dialog);
        apply_settings(window, &dialog);
    }
}

/// Applies the saved language, seeds the title bar (saved theme or OS color
/// scheme) and the settings dialog, and connects their callbacks. Theme,
/// language, and startup changes are saved through `settings_writer`.
/// Returns the shared state.
///
/// The shared state is owned by the UI-thread callbacks; closures hold only
/// weak window handles, so no reference cycle is created.
fn wire_settings(
    window: &MainWindow,
    settings: UserSettings,
    settings_writer: Rc<SettingsWriter>,
) -> Rc<UiSettings> {
    apply_language(window, settings.language);
    let os_dark = window.global::<Theme>().get_dark();
    let theme = initial_theme(settings.theme, os_dark);
    if settings.theme.is_explicit() {
        // Pin the saved scheme so it no longer follows OS scheme changes.
        window.invoke_set_color_scheme(theme.is_dark());
    }
    let state = Rc::new(UiSettings {
        title_bar: Rc::new(RefCell::new(initial_title_bar(theme))),
        dialog: RefCell::new(settings_view_model(&settings)),
        settings: RefCell::new(settings),
        writer: settings_writer,
        opened: RefCell::default(),
        changed: RefCell::default(),
    });
    apply_title_bar(window, &state.title_bar.borrow());
    apply_settings(window, &state.dialog.borrow());

    wire_title_bar(window, &state);
    wire_settings_dialog(window, &state);
    wire_panel_layout(window, &state);
    state
}

/// Restores the saved panel sizes and saves them whenever a resize ends.
fn wire_panel_layout(window: &MainWindow, state: &Rc<UiSettings>) {
    apply_panel_sizes(window, &state.settings.borrow().panel_sizes);
    let weak = window.as_weak();
    let state = Rc::clone(state);
    window.global::<PanelLayout>().on_changed(move || {
        if let Some(window) = weak.upgrade() {
            state.save_panel_sizes(&window);
        }
    });
}

/// Connects the title bar callbacks.
fn wire_title_bar(window: &MainWindow, state: &Rc<UiSettings>) {
    let weak = window.as_weak();
    let theme_state = Rc::clone(state);
    window.on_toggle_theme_requested(move || {
        if let Some(window) = weak.upgrade() {
            // Start from the scheme on screen: while following the OS, it
            // may have changed since the title bar was last updated.
            let mut title_bar = theme_state.title_bar.borrow().clone();
            title_bar.theme = ThemeMode::from_dark(window.global::<Theme>().get_dark());
            toggle_theme(&mut title_bar);
            theme_state.set_theme(&window, theme_preference(title_bar.theme));
        }
    });

    let weak = window.as_weak();
    let layout_state = Rc::clone(state);
    window.on_layout_selected(move |layout| {
        if let Some(window) = weak.upgrade() {
            let mut title_bar = layout_state.title_bar.borrow_mut();
            select_layout(&mut title_bar, layout_from_slint(layout));
            apply_title_bar(&window, &title_bar);
        }
    });

    window.on_minimize_requested(window_action_handler(window, WindowAction::Minimize));
    window
        .on_toggle_maximize_requested(window_action_handler(window, WindowAction::ToggleMaximize));
}

/// Connects the settings dialog callbacks.
fn wire_settings_dialog(window: &MainWindow, state: &Rc<UiSettings>) {
    let search = window.global::<SettingsSearch>();
    search.on_active(|query| is_search_active(&query));
    search.on_matches(|query, text| matches_query(&query, &text));

    let weak = window.as_weak();
    let open_state = Rc::clone(state);
    window.on_settings_requested(move || {
        if let Some(window) = weak.upgrade() {
            open_state.open(&window, SettingsCategory::General);
        }
    });

    let weak = window.as_weak();
    let close_state = Rc::clone(state);
    window.on_settings_close_requested(move || {
        if let Some(window) = weak.upgrade() {
            close_state.update_dialog(&window, close_settings);
        }
    });

    let weak = window.as_weak();
    let theme_state = Rc::clone(state);
    window.on_theme_choice_selected(move |choice| {
        if let Some(window) = weak.upgrade() {
            let preference = preference_for_choice(theme_choice_from_slint(choice));
            theme_state.set_theme(&window, preference);
        }
    });

    let weak = window.as_weak();
    let language_state = Rc::clone(state);
    window.on_language_choice_selected(move |choice| {
        if let Some(window) = weak.upgrade() {
            let language = language_for_choice(language_choice_from_slint(choice));
            language_state.set_language(&window, language);
        }
    });

    let weak = window.as_weak();
    let startup_state = Rc::clone(state);
    window.on_startup_choice_selected(move |choice| {
        if let Some(window) = weak.upgrade() {
            let startup = startup_for_choice(startup_choice_from_slint(choice));
            startup_state.set_startup(&window, startup);
        }
    });
}

/// Connects the sidebar branch layout choice: saves it and lists the
/// sidebar's branches that way.
fn wire_branch_layout(
    window: &MainWindow,
    state: &Rc<UiSettings>,
    controller: &Rc<RepositoryController>,
) {
    let weak = window.as_weak();
    let state = Rc::clone(state);
    let controller = Rc::clone(controller);
    window.on_branch_layout_choice_selected(move |choice| {
        let Some(window) = weak.upgrade() else { return };
        let layout = branch_layout_from_slint(choice);
        state.set_branch_layout(&window, layout);
        controller.set_branch_layout(layout);
    });
}

/// Shows the saved diff options and connects them: a choice is saved,
/// shown, and passed to both diff panes (which read their diffs again when
/// other lines are to be shown).
fn wire_diff_options(
    window: &MainWindow,
    state: &Rc<UiSettings>,
    controller: &Rc<RepositoryController>,
    changes: &Rc<ChangesController>,
    file_view: &Rc<FileViewController>,
) {
    let apply: Rc<dyn Fn(DiffViewPreference)> = {
        let weak = window.as_weak();
        let state = Rc::clone(state);
        let controller = Rc::clone(controller);
        let changes = Rc::clone(changes);
        let file_view = Rc::clone(file_view);
        Rc::new(move |diff_view| {
            state.set_diff_view(diff_view);
            if let Some(window) = weak.upgrade() {
                apply_diff_view(&window, diff_view);
            }
            controller.set_diff_view(diff_view);
            changes.set_diff_view(diff_view);
            file_view.set_diff_view(diff_view);
        })
    };
    let initial = state.diff_view();
    apply_diff_view(window, initial);
    controller.set_diff_view(initial);
    changes.set_diff_view(initial);
    file_view.set_diff_view(initial);
    let bridge = window.global::<DiffOptionsBridge>();
    let (full_state, full_apply) = (Rc::clone(state), Rc::clone(&apply));
    bridge.on_full_file_toggled(move |on| full_apply(with_full_file(full_state.diff_view(), on)));
    let layout_state = Rc::clone(state);
    bridge.on_layout_selected(move |choice| apply(with_layout(layout_state.diff_view(), choice)));
}

/// Connects the Auto stage switch: saves the choice, which the settings
/// listeners pass on to the commit box.
fn wire_auto_stage(window: &MainWindow, state: &Rc<UiSettings>) {
    let weak = window.as_weak();
    let state = Rc::clone(state);
    window.on_auto_stage_toggled(move |enabled| {
        let Some(window) = weak.upgrade() else { return };
        state.set_auto_stage(&window, enabled);
    });
}

/// Connects the application updates: the Help menu's Check for updates,
/// the title bar's Update and Update Now buttons, and the beta setting.
/// Starts the automatic checks.
fn wire_updates(window: &MainWindow, state: &Rc<UiSettings>, updates: &Rc<UpdateController>) {
    let check = Rc::clone(updates);
    window.on_check_for_updates_requested(move || check.check(true));
    let download = Rc::clone(updates);
    window.on_update_download_requested(move || download.download());
    let install = Rc::clone(updates);
    window.on_update_install_requested(move || install.install());

    let weak = window.as_weak();
    let toggled = Rc::clone(state);
    window.on_beta_updates_toggled(move |enabled| {
        let Some(window) = weak.upgrade() else { return };
        toggled.set_beta_updates(&window, enabled);
    });
    let changed = Rc::downgrade(updates);
    state.changed.borrow_mut().push(Box::new(move |settings| {
        if let Some(updates) = changed.upgrade() {
            updates.set_include_beta(settings.beta_updates);
        }
    }));
    updates.start(FIRST_CHECK_DELAY, CHECK_INTERVAL);
}

/// Connects the About dialog's update row to the update workflow (the same
/// actions as the Help menu and the title bar).
fn wire_about_updates(window: &MainWindow, updates: &Rc<UpdateController>) {
    let bridge = window.global::<AboutBridge>();
    let check = Rc::clone(updates);
    bridge.on_check_for_updates(move || check.check(true));
    let download = Rc::clone(updates);
    bridge.on_download_update(move || download.download());
    let install = Rc::clone(updates);
    bridge.on_install_update(move || install.install());
}

/// Connects the Dashboard switch: saves the choice and offers or withdraws
/// the sidebar's Dashboard entry. Hiding it while the Dashboard is shown
/// shows History instead (through the same path as a click in the sidebar,
/// so every screen follows).
fn wire_show_dashboard(
    window: &MainWindow,
    state: &Rc<UiSettings>,
    repository: &Rc<RepositoryController>,
) {
    let weak = window.as_weak();
    let state = Rc::clone(state);
    let repository = Rc::clone(repository);
    window.on_show_dashboard_toggled(move |shown| {
        let Some(window) = weak.upgrade() else { return };
        state.set_show_dashboard(&window, shown);
        repository.set_dashboard_offered(shown);
        if !shown && repository.active_view() == crate::view_models::WorkspaceKind::Dashboard {
            window
                .global::<ChangesBridge>()
                .invoke_view_selected(crate::ui::ActiveView::History);
        }
    });
}

/// Connects the Files switch: saves the choice and offers or withdraws the
/// sidebar's Files entry. Hiding it while the file tree is shown calls
/// `hide_tree` (which shows the sections again and closes the file view).
fn wire_show_files(
    window: &MainWindow,
    state: &Rc<UiSettings>,
    repository: &Rc<RepositoryController>,
    hide_tree: impl Fn() + 'static,
) {
    let weak = window.as_weak();
    let state = Rc::clone(state);
    let repository = Rc::clone(repository);
    window.on_show_files_toggled(move |shown| {
        let Some(window) = weak.upgrade() else { return };
        state.set_show_files(&window, shown);
        repository.set_files_offered(shown);
        if !shown && window.global::<FileExplorerBridge>().get_shown() {
            hide_tree();
        }
    });
}

/// Connects the Readme switch: saves the choice and offers or withdraws the
/// sidebar's Readme entry.
fn wire_show_readme(window: &MainWindow, state: &Rc<UiSettings>, readme: &Rc<ReadmeController>) {
    let weak = window.as_weak();
    let state = Rc::clone(state);
    let readme = Rc::clone(readme);
    window.on_show_readme_toggled(move |shown| {
        let Some(window) = weak.upgrade() else { return };
        state.set_show_readme(&window, shown);
        readme.set_enabled(shown);
    });
}

/// Connects the author photos switch: saves the choice, shows or hides the
/// photos, and looks them up when turned on.
fn wire_author_photos(
    window: &MainWindow,
    state: &Rc<UiSettings>,
    controller: &Rc<RepositoryController>,
    avatars: &Rc<AvatarLoader>,
) {
    let weak = window.as_weak();
    let state = Rc::clone(state);
    let controller = Rc::clone(controller);
    let avatars = Rc::clone(avatars);
    window.on_author_photos_toggled(move |enabled| {
        let Some(window) = weak.upgrade() else { return };
        state.set_author_photos(&window, enabled);
        if avatars.enabled() == enabled {
            return;
        }
        avatars.set_enabled(enabled);
        controller.render();
        controller.request_avatars();
    });
}

/// Connects the status bar sizes: follows the open repository, measures
/// again after each reload, and applies the settings' Status bar switches.
fn wire_repository_sizes(
    window: &MainWindow,
    state: &Rc<UiSettings>,
    controller: &Rc<RepositoryController>,
    sizes: &Rc<RepositorySizeController>,
) {
    let weak_controller = Rc::downgrade(controller);
    let shown = Rc::clone(sizes);
    controller.add_render_listener(Box::new(move || {
        let root = weak_controller
            .upgrade()
            .and_then(|controller| controller.repository_root());
        shown.show_repository(root.as_deref());
    }));
    let reloaded = Rc::clone(sizes);
    controller.add_opened_listener(Box::new(move || reloaded.refresh()));

    let changed = Rc::downgrade(sizes);
    state.changed.borrow_mut().push(Box::new(move |settings| {
        if let Some(sizes) = changed.upgrade() {
            sizes.set_metrics(shown_metrics(settings));
        }
    }));

    let weak = window.as_weak();
    let repository_state = Rc::clone(state);
    window.on_show_repository_size_toggled(move |shown| {
        if let Some(window) = weak.upgrade() {
            repository_state.set_status_sizes(&window, |settings| {
                settings.with_status_repository_size(shown)
            });
        }
    });
    let weak = window.as_weak();
    let directory_state = Rc::clone(state);
    window.on_show_directory_size_toggled(move |shown| {
        if let Some(window) = weak.upgrade() {
            directory_state.set_status_sizes(&window, |settings| {
                settings.with_status_directory_size(shown)
            });
        }
    });
}

/// Shows newly detected agents in the settings dialog. Holds the shared
/// state weakly: the detection is itself owned through that state.
fn agents_listener(
    window: &MainWindow,
    state: &Rc<UiSettings>,
    terminal: Option<&Rc<TerminalController>>,
    side_agent: Option<&Rc<SideAgentController>>,
) -> crate::agent_detection::DetectedListener {
    let weak = window.as_weak();
    let state = Rc::downgrade(state);
    let terminal = terminal.map(Rc::downgrade);
    let side_agent = side_agent.map(Rc::downgrade);
    Box::new(move |installed| {
        if let Some(terminal) = terminal.as_ref().and_then(Weak::upgrade) {
            terminal.set_installed_agents(installed);
        }
        if let Some(side_agent) = side_agent.as_ref().and_then(Weak::upgrade) {
            side_agent.set_installed_agents(installed);
        }
        if let (Some(window), Some(state)) = (weak.upgrade(), state.upgrade()) {
            state.update_dialog(&window, |dialog| {
                dialog.agents = agent_availability(installed);
            });
        }
    })
}

/// Displays the interface in the font the settings pick (the system font
/// by default, or when the pick is not installed once the installed fonts
/// are known), code-like text in the platform's monospace font, and shows
/// the choice in the settings dialog.
fn show_font(window: &MainWindow, state: &UiSettings, fonts: &FontController) {
    let catalog = fonts.catalog();
    let preference = state.settings.borrow().font.clone();
    apply_mono_font_family(
        window,
        monospace_font_family(&catalog, fonts.preferred_monospace()),
    );
    apply_font_family(window, applied_font_family(&catalog, &preference));
    state.update_dialog(window, |dialog| {
        dialog.font = font_choices(&catalog, &preference);
    });
}

/// Shows the settings dialog's font list (the system font, then the
/// installed families once they are known).
fn show_font_list(window: &MainWindow, fonts: &FontController) {
    apply_font_list(window, listed_font_families(&fonts.catalog()));
}

/// Connects the interface font: the saved font is applied at once, the
/// installed fonts are read in the background (then the font list fills
/// and a font that is not installed falls back to the system font), and
/// picking a font applies and saves it. The list is rebuilt when the
/// language changes, since its first item is translated.
fn wire_font(window: &MainWindow, state: &Rc<UiSettings>, fonts: &Rc<FontController>) {
    show_font_list(window, fonts);
    show_font(window, state, fonts);

    let weak = window.as_weak();
    let ready_state = Rc::clone(state);
    let ready_fonts = Rc::clone(fonts);
    fonts.start(Box::new(move |_| {
        if let Some(window) = weak.upgrade() {
            show_font_list(&window, &ready_fonts);
            show_font(&window, &ready_state, &ready_fonts);
        }
    }));

    // The callbacks own the controller: it holds no window or settings
    // handles, so no reference cycle is created.
    let weak = window.as_weak();
    let language_fonts = Rc::clone(fonts);
    let language = Cell::new(state.settings.borrow().language);
    state.changed.borrow_mut().push(Box::new(move |settings| {
        if language.replace(settings.language) == settings.language {
            return;
        }
        if let Some(window) = weak.upgrade() {
            // Same families, so the selection stays valid.
            show_font_list(&window, &language_fonts);
        }
    }));

    let weak = window.as_weak();
    let selected_state = Rc::clone(state);
    let fonts = Rc::clone(fonts);
    window.on_font_selected(move |index| {
        let Some(window) = weak.upgrade() else {
            return;
        };
        let preference = font_for_index(&fonts.catalog(), index);
        if let Some(preference) = preference {
            selected_state.update(|settings| settings.with_font(preference));
            show_font(&window, &selected_state, &fonts);
            selected_state.saved();
        } else {
            // Not in the list: keep (and show again) the current choice.
            show_font(&window, &selected_state, &fonts);
        }
    });
}

/// Connects the AI agent dropdown: installed agents are looked for again
/// each time the settings dialog opens; picking an installed agent (or
/// none) saves it.
fn wire_ai_agent(window: &MainWindow, state: &Rc<UiSettings>, agents: &Rc<AgentDetection>) {
    let opened = Rc::clone(agents);
    state
        .opened
        .borrow_mut()
        .push(Box::new(move || opened.refresh()));

    let weak = window.as_weak();
    let state = Rc::clone(state);
    window.on_agent_choice_selected(move |choice| {
        let Some(window) = weak.upgrade() else { return };
        let choice = agent_choice_from_slint(choice);
        let availability = state.dialog.borrow().agents;
        if is_agent_available(choice, &availability) {
            state.set_ai_agent(&window, agent_for_choice(choice));
        } else {
            // Not installed: keep (and show again) the current choice.
            state.update_dialog(&window, |_| {});
        }
    });
}

/// What the Storage section needs besides the window and settings.
struct StorageParts {
    services: StorageServices,
    worker: Rc<RepositoryWorker>,
    spawn: LocalSpawner,
    controller: Rc<RepositoryController>,
    avatars: Rc<AvatarLoader>,
}

/// Connects the Storage section: sizes are read each time the settings
/// dialog opens; after a clear, photos are forgotten and looked up again.
fn wire_storage(window: &MainWindow, state: &UiSettings, parts: StorageParts) {
    let StorageParts {
        services,
        worker,
        spawn,
        controller,
        avatars,
    } = parts;
    let storage = StorageController::new(
        window.as_weak(),
        services,
        worker,
        spawn,
        Box::new(move || {
            avatars.reset();
            controller.render();
            controller.request_avatars();
        }),
    );

    let opened = Rc::clone(&storage);
    state
        .opened
        .borrow_mut()
        .push(Box::new(move || opened.refresh()));

    let clear = Rc::clone(&storage);
    window.on_clear_cache_requested(move |kind| clear.clear(Some(cache_kind_from_slint(kind))));
    window.on_clear_all_caches_requested(move || storage.clear(None));
}

/// Seeds the toolbar (no repository yet) and connects its callbacks.
/// Repository actions are only logged for now; the panel toggles update
/// toolbar state.
///
/// The state lives in an `Rc<RefCell<_>>` owned by the UI-thread callbacks
/// and returned for the repository controller, which sets the branch.
fn wire_toolbar(
    window: &MainWindow,
    on_terminal_toggled: impl Fn(bool) + 'static,
) -> Rc<RefCell<ToolbarViewModel>> {
    let state = Rc::new(RefCell::new(initial_toolbar()));
    apply_toolbar(window, &state.borrow());

    // Repository actions are connected by `wire_branch_switch`.

    let weak = window.as_weak();
    let terminal_state = Rc::clone(&state);
    window.on_toggle_terminal_requested(move || {
        if let Some(window) = weak.upgrade() {
            let mut view_model = terminal_state.borrow_mut();
            toggle_terminal(&mut view_model);
            apply_toolbar(&window, &view_model);
            let open = view_model.terminal_open;
            drop(view_model);
            on_terminal_toggled(open);
        }
    });

    let weak = window.as_weak();
    let agent_state = Rc::clone(&state);
    window.on_toggle_agent_requested(move || {
        if let Some(window) = weak.upgrade() {
            let mut view_model = agent_state.borrow_mut();
            toggle_agent(&mut view_model);
            apply_toolbar(&window, &view_model);
        }
    });
    state
}

/// Which panel [`panel_opener`] shows.
#[derive(Clone, Copy)]
enum PanelKind {
    Agent,
    Terminal,
}

/// A function showing the agent or terminal panel (through the toolbar
/// toggle, so the toolbar state follows) unless it is shown already.
fn panel_opener(
    window: &MainWindow,
    toolbar: &Rc<RefCell<ToolbarViewModel>>,
    kind: PanelKind,
) -> Box<dyn Fn()> {
    let weak = window.as_weak();
    let toolbar = Rc::downgrade(toolbar);
    Box::new(move || {
        let (Some(window), Some(toolbar)) = (weak.upgrade(), toolbar.upgrade()) else {
            return;
        };
        let open = match kind {
            PanelKind::Agent => toolbar.borrow().agent_open,
            PanelKind::Terminal => toolbar.borrow().terminal_open,
        };
        if !open {
            match kind {
                PanelKind::Agent => window.invoke_toggle_agent_requested(),
                PanelKind::Terminal => window.invoke_toggle_terminal_requested(),
            }
        }
    })
}

/// Connects the agent chat: the panel's callbacks, history marking and
/// dragging, the Explain / Review / conflict buttons, "Ask agent" on
/// failure toasts, and ⌘I / Ctrl+I.
fn wire_side_agent(
    window: &MainWindow,
    side_agent: &Rc<SideAgentController>,
    repository: &Rc<RepositoryController>,
    operations: &Rc<OperationController>,
) {
    let bridge = window.global::<AgentBridge>();
    let key =
        |entry: i32, step: i32| Some((usize::try_from(entry).ok()?, usize::try_from(step).ok()?));
    let agent = Rc::clone(side_agent);
    bridge.on_send(move |text| agent.send(&text));
    let agent = Rc::clone(side_agent);
    bridge.on_stop(move || agent.stop());
    let agent = Rc::clone(side_agent);
    bridge.on_new_chat(move || agent.new_chat());
    let agent = Rc::clone(side_agent);
    bridge.on_chats_opened(move || agent.chats_opened());
    let agent = Rc::clone(side_agent);
    bridge.on_chats_search(move |text| agent.chats_search(&text));
    let agent = Rc::clone(side_agent);
    bridge.on_resume_chat(move |id| agent.resume_chat(&id));
    let agent = Rc::clone(side_agent);
    bridge.on_delete_chat(move |id| agent.delete_chat(&id));
    let agent = Rc::clone(side_agent);
    bridge.on_run_step(move |entry, step, mode| {
        if let Some(key) = key(entry, step) {
            agent.run_step(key, run_mode_from_slint(mode));
        }
    });
    let agent = Rc::clone(side_agent);
    bridge.on_run_anyway(move |entry, step| {
        if let Some(key) = key(entry, step) {
            agent.run_anyway(key);
        }
    });
    let agent = Rc::clone(side_agent);
    bridge.on_cancel_confirm(move |entry, step| {
        if let Some(key) = key(entry, step) {
            agent.cancel_confirm(key);
        }
    });
    let agent = Rc::clone(side_agent);
    bridge.on_run_all(move |entry| {
        if let Ok(turn) = usize::try_from(entry) {
            agent.run_all(turn);
        }
    });
    let agent = Rc::clone(side_agent);
    bridge.on_toggle_output(move |entry, step| {
        if let Some(key) = key(entry, step) {
            agent.toggle_output(key);
        }
    });
    let agent = Rc::clone(side_agent);
    bridge.on_copy_text(move |text| agent.copy_text(text.into()));
    let agent = Rc::clone(side_agent);
    bridge.on_history_step(move |older, text, cursor| {
        usize::try_from(cursor).is_ok_and(|cursor| agent.history_step(older, &text, cursor))
    });
    let agent = Rc::clone(side_agent);
    bridge.on_resend(move |entry| {
        if let Ok(turn) = usize::try_from(entry) {
            agent.resend(turn);
        }
    });
    let agent = Rc::clone(side_agent);
    bridge.on_branch(move |entry| {
        if let Ok(turn) = usize::try_from(entry) {
            agent.branch(turn);
        }
    });
    let agent = Rc::clone(side_agent);
    bridge.on_allow_access(move |for_conversation| agent.allow_access(for_conversation));
    let agent = Rc::clone(side_agent);
    bridge.on_deny_access(move || agent.deny_access());
    let agent = Rc::clone(side_agent);
    bridge.on_retry(move || agent.retry());
    let agent = Rc::clone(side_agent);
    bridge.on_dismiss_error(move || agent.dismiss_error());
    let agent = Rc::clone(side_agent);
    bridge.on_remove_chip(move |index| {
        if let Ok(index) = usize::try_from(index) {
            agent.remove_chip(index);
        }
    });
    let agent = Rc::clone(side_agent);
    bridge.on_mention_query(move |draft| agent.draft_edited(&draft));
    let agent = Rc::clone(side_agent);
    let weak = window.as_weak();
    bridge.on_mention_picked(move |index| {
        let (Ok(index), Some(window)) = (usize::try_from(index), weak.upgrade()) else {
            return;
        };
        let draft = window.global::<AgentBridge>().get_draft();
        agent.mention_picked(index, &draft);
    });
    let agent = Rc::clone(side_agent);
    bridge.on_link_clicked(move |link| agent.link_clicked(&link));
    let agent = Rc::clone(side_agent);
    bridge.on_open_settings(move || agent.open_settings());
    let agent = Rc::clone(side_agent);
    bridge.on_resume_auto(move || agent.resume_auto());

    let rows = Rc::clone(repository);
    bridge.on_history_mark(move |index, range| {
        if let Ok(index) = usize::try_from(index) {
            rows.mark_row(index, range);
        }
    });
    let rows = Rc::clone(repository);
    let agent = Rc::clone(side_agent);
    bridge.on_history_add(move |index| {
        let items = rows.context_items(usize::try_from(index).ok());
        rows.clear_marks();
        agent.add_context(items);
    });
    let rows = Rc::clone(repository);
    let agent = Rc::clone(side_agent);
    bridge.on_history_ask(move |index, prompt| {
        if let Ok(index) = usize::try_from(index) {
            agent.ask_about(rows.row_context(index), &prompt);
        }
    });
    let rows = Rc::clone(repository);
    bridge.on_history_clear_marks(move || rows.clear_marks());
    let rows = Rc::clone(repository);
    let agent = Rc::clone(side_agent);
    bridge.on_ask_about_selection(move |prompt| {
        agent.ask_about(rows.selected_context(), &prompt);
    });
    let agent = Rc::clone(side_agent);
    bridge.on_ask_about_conflicts(move |prompt| {
        agent.ask_about(vec![ContextItem::Conflicts], &prompt);
    });
    let agent = Rc::clone(side_agent);
    window.on_agent_shortcut(move || agent.focus());

    let weak = window.as_weak();
    let marks = Rc::downgrade(repository);
    repository.add_render_listener(Box::new(move || {
        if let (Some(window), Some(marks)) = (weak.upgrade(), marks.upgrade()) {
            let count = i32::try_from(marks.marked_count()).unwrap_or(i32::MAX);
            window.global::<AgentBridge>().set_marked_count(count);
        }
    }));
    let reloaded = Rc::downgrade(side_agent);
    repository.add_opened_listener(Box::new(move || {
        if let Some(agent) = reloaded.upgrade() {
            agent.repository_changed();
        }
    }));

    let agent = Rc::downgrade(side_agent);
    let weak = window.as_weak();
    operations.set_ask_agent(Rc::new(move |error| {
        let (Some(agent), Some(window)) = (agent.upgrade(), weak.upgrade()) else {
            return;
        };
        let prompt = window.global::<ChatTexts>().invoke_ask_about_error();
        agent.ask_about(vec![ContextItem::OperationError(error)], &prompt);
    }));
}

/// Connects the bottom panel's terminal and tab callbacks.
fn wire_terminal(window: &MainWindow, terminal: &Rc<TerminalController>) {
    let bridge = window.global::<TerminalBridge>();
    let controller = Rc::clone(terminal);
    bridge.on_key_pressed(move |text, control, alt, shift, alt_composes| {
        controller.key_pressed(&text, control, alt, shift, alt_composes);
    });
    let controller = Rc::clone(terminal);
    bridge.on_paste(move || controller.paste());
    let controller = Rc::clone(terminal);
    bridge.on_resized(move |width, height, cell_width, cell_height| {
        controller.resized(width, height, cell_width, cell_height);
    });
    let controller = Rc::clone(terminal);
    bridge.on_scrolled(move |rows, column, row, history| {
        controller.scrolled(rows, column, row, history);
    });
    let controller = Rc::clone(terminal);
    bridge.on_select_word(move |column, row, shift| controller.select_word(column, row, shift));
    let controller = Rc::clone(terminal);
    bridge.on_select_line(move |row, shift| controller.select_line(row, shift));
    let controller = Rc::clone(terminal);
    bridge.on_copy(move || controller.copy_selection());
    let controller = Rc::clone(terminal);
    bridge.on_history_scrolled_to(move |offset| controller.scroll_history_to(offset));
    let controller = Rc::clone(terminal);
    bridge.on_mouse_input(move |action, button, column, row, shift, alt, control| {
        if let Some(action) = pointer_action_from_slint(action, button) {
            let modifiers = KeyModifiers {
                control,
                alt,
                shift,
            };
            controller.mouse_input(action, column, row, modifiers);
        }
    });
    let controller = Rc::clone(terminal);
    bridge.on_tab_selected(move |tab| controller.select_tab(terminal_tab_from_slint(tab)));
    let controller = Rc::clone(terminal);
    bridge.on_session_selected(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.select_session(index);
        }
    });
    let controller = Rc::clone(terminal);
    bridge.on_new_session(move || controller.new_session());
    let controller = Rc::clone(terminal);
    bridge.on_clear(move || controller.clear());
    let controller = Rc::clone(terminal);
    bridge.on_close_session(move |index| {
        if let Ok(index) = usize::try_from(index) {
            controller.close_session(index);
        }
    });
    let controller = Rc::clone(terminal);
    bridge.on_launch_agent(move |index, mode| {
        if let Ok(index) = usize::try_from(index) {
            controller.launch_agent(index, agent_launch_mode_from_slint(mode));
        }
    });
    let controller = Rc::clone(terminal);
    bridge.on_stop_confirmed(move || controller.stop_confirmed());
    let controller = Rc::clone(terminal);
    bridge.on_stop_cancelled(move || controller.stop_cancelled());
    let controller = Rc::clone(terminal);
    bridge.on_assist_run(move || controller.assist_run());
    let controller = Rc::clone(terminal);
    bridge.on_assist_run_anyway(move || controller.assist_run_anyway());
    let controller = Rc::clone(terminal);
    bridge.on_assist_insert(move || controller.assist_insert());
    let controller = Rc::clone(terminal);
    bridge.on_assist_copy(move || controller.assist_copy());
    let controller = Rc::clone(terminal);
    bridge.on_assist_dismiss(move || controller.assist_dismiss());
    let controller = Rc::clone(terminal);
    bridge.on_assist_allow(move |for_session| controller.assist_allow(for_session));
}

/// Gives the terminal the agent and assist preferences now and after each
/// settings change.
fn wire_terminal_assist(
    window: &MainWindow,
    state: &Rc<UiSettings>,
    terminal: &Rc<TerminalController>,
    settings: &UserSettings,
) {
    let weak = window.as_weak();
    let settings_state = Rc::clone(state);
    window.on_assist_enabled_toggled(move |enabled| {
        if let Some(window) = weak.upgrade() {
            settings_state.change_terminal_assist(&window, |assist| assist.enabled = enabled);
        }
    });
    let weak = window.as_weak();
    let settings_state = Rc::clone(state);
    window.on_assist_trigger_selected(move |text| {
        let Some(window) = weak.upgrade() else { return };
        match trigger_for_choice(&text) {
            Some(trigger) => {
                settings_state.change_terminal_assist(&window, |assist| assist.trigger = trigger);
            }
            // Keep (and show again) the current trigger.
            None => settings_state.update_dialog(&window, |_| {}),
        }
    });
    let weak = window.as_weak();
    let settings_state = Rc::clone(state);
    window.on_assist_repo_access_selected(move |choice| {
        if let Some(window) = weak.upgrade() {
            let access = repo_access_for_choice(repo_access_from_slint(choice));
            settings_state.change_terminal_assist(&window, |assist| assist.repo_access = access);
        }
    });
    let weak = window.as_weak();
    let settings_state = Rc::clone(state);
    window.on_assist_redact_toggled(move |enabled| {
        if let Some(window) = weak.upgrade() {
            settings_state.change_terminal_assist(&window, |assist| {
                assist.redact_secrets = enabled;
            });
        }
    });

    let weak = window.as_weak();
    let settings_state = Rc::clone(state);
    window.on_keep_terminal_sessions_toggled(move |enabled| {
        if let Some(window) = weak.upgrade() {
            settings_state.set_keep_terminal_sessions(&window, enabled);
        }
    });

    terminal.set_assist_settings(settings.ai_agent, settings.terminal_assist);
    terminal.set_keep_sessions(settings.keep_terminal_sessions);
    let terminal = Rc::downgrade(terminal);
    state.changed.borrow_mut().push(Box::new(move |settings| {
        if let Some(terminal) = terminal.upgrade() {
            terminal.set_assist_settings(settings.ai_agent, settings.terminal_assist);
            terminal.set_keep_sessions(settings.keep_terminal_sessions);
        }
    }));
}

/// Asks before busy agents stop: when the window closes (the title bar's
/// close button, ⌘Q, the OS closing the window, or an update relaunching
/// the app) and when another repository opens while terminal sessions are
/// not kept.
fn wire_agent_guards(
    window: &MainWindow,
    terminal: &Rc<TerminalController>,
    repository: &Rc<RepositoryController>,
) {
    let guard_terminal = Rc::clone(terminal);
    repository.set_leave_guard(Rc::new(move |then| {
        guard_terminal.guard_repository_switch(then);
    }));

    let weak = window.as_weak();
    let close_terminal = Rc::clone(terminal);
    window.on_close_requested(move || {
        let weak = weak.clone();
        close_terminal.guard_quit(Box::new(move || {
            if let Some(window) = weak.upgrade() {
                perform_window_action(&window, WindowAction::Close);
            }
        }));
    });

    // The OS asks to close the window (e.g. Alt+F4): ask first, through
    // the same path as the title bar's close button.
    let weak = window.as_weak();
    window.window().on_close_requested(move || {
        let Some(window) = weak.upgrade() else {
            return slint::CloseRequestResponse::HideWindow;
        };
        window.invoke_close_requested();
        slint::CloseRequestResponse::KeepWindowShown
    });
}

/// Shows desktop notifications when agents finish or need the user, as
/// the settings allow; clicking one shows the agent's tab.
#[allow(clippy::too_many_arguments)]
fn wire_agent_notifications(
    window: &MainWindow,
    state: &Rc<UiSettings>,
    terminal: &Rc<TerminalController>,
    repository: &Rc<RepositoryController>,
    toolbar: &Rc<RefCell<ToolbarViewModel>>,
    services: NotificationServices,
    spawn: LocalSpawner,
    settings: &UserSettings,
) -> Rc<AgentNotifications> {
    let opener = Rc::downgrade(repository);
    let notifications = AgentNotifications::new(
        AgentNotificationParts {
            window: window.as_weak(),
            notifier: services.notifier,
            terminal: Rc::clone(terminal),
            open_repository: Box::new(move |root| {
                if let Some(repository) = opener.upgrade() {
                    repository.open(root);
                }
            }),
            show_terminal: panel_opener(window, toolbar, PanelKind::Terminal),
            bring_to_front: services.bring_to_front,
            spawn,
        },
        settings.agent_notifications,
    );

    // The status bar's summary and the repository menu's badges follow
    // the agents of every repository.
    let weak = window.as_weak();
    let summary_terminal = Rc::downgrade(terminal);
    let badges = Rc::downgrade(repository);
    terminal.add_agent_summary_listener(Box::new(move || {
        let Some(terminal) = summary_terminal.upgrade() else {
            return;
        };
        if let Some(window) = weak.upgrade() {
            let (working, attention) = terminal.agent_counts();
            apply_agent_counts(&window, working, attention);
        }
        if let Some(repository) = badges.upgrade() {
            repository.set_agent_badges(terminal.repository_agent_states());
        }
    }));
    let shower = Rc::downgrade(&notifications);
    window
        .global::<TerminalBridge>()
        .on_show_agent_requested(move || {
            if let Some(notifications) = shower.upgrade() {
                notifications.show_most_urgent();
            }
        });

    let weak = window.as_weak();
    let settings_state = Rc::clone(state);
    window.on_agent_notifications_toggled(move |enabled| {
        if let Some(window) = weak.upgrade() {
            settings_state.set_agent_notifications(&window, enabled);
        }
    });
    let follower = Rc::downgrade(&notifications);
    state.changed.borrow_mut().push(Box::new(move |settings| {
        if let Some(notifications) = follower.upgrade() {
            notifications.set_enabled(settings.agent_notifications);
        }
    }));
    notifications
}

/// Mirrors OS window activation into the UI (inactive windows show grayed
/// window controls), and tells `on_activity` about every activity event.
fn wire_activation(
    window: &MainWindow,
    activation: ActivationSource,
    on_activated: impl Fn() + 'static,
    on_activity: impl Fn(WindowActivity) + 'static,
) {
    let weak = window.as_weak();
    activation(
        window.window(),
        Box::new(move |activity| {
            if let WindowActivity::Focused(active) = activity {
                if let Some(window) = weak.upgrade() {
                    window.set_window_active(active);
                }
                if active {
                    on_activated();
                }
            }
            on_activity(activity);
        }),
    );
}

/// Starts automatic fetching: it follows the open repository and the
/// user's settings.
fn wire_auto_fetch(
    state: &Rc<UiSettings>,
    settings: &UserSettings,
    repository: &Rc<RepositoryController>,
    operations: &Rc<OperationController>,
    toasts: Rc<ToastController>,
    clock: FetchClock,
) -> Rc<AutoFetchController> {
    let auto_fetch = AutoFetchController::new(
        Rc::clone(operations),
        Rc::clone(repository),
        toasts,
        clock,
        settings.auto_fetch,
        settings.auto_fetch_interval,
    );
    // Renders follow loads, so the snapshot (and its remote) is known; a
    // reload of the same repository is ignored by the controller.
    let opened = Rc::downgrade(&auto_fetch);
    repository.add_render_listener(Box::new(move || {
        if let Some(auto_fetch) = opened.upgrade() {
            auto_fetch.repository_opened();
        }
    }));
    let changed = Rc::downgrade(&auto_fetch);
    state.changed.borrow_mut().push(Box::new(move |settings| {
        if let Some(auto_fetch) = changed.upgrade() {
            auto_fetch.apply_settings(settings.auto_fetch, settings.auto_fetch_interval);
        }
    }));
    auto_fetch
}

/// Starts the idle train: it follows the shown history's graph and the
/// user's setting.
fn wire_idle_train(
    window: &MainWindow,
    state: &Rc<UiSettings>,
    repository: &Rc<RepositoryController>,
    enabled: bool,
    clock: TrainClock,
) -> Rc<IdleTrainController> {
    let train = IdleTrainController::new(window, clock, enabled);
    let rendered = Rc::clone(&train);
    let shown = Rc::downgrade(repository);
    repository.add_render_listener(Box::new(move || {
        if let Some(repository) = shown.upgrade() {
            rendered.history_changed(repository.history_graph());
        }
    }));
    let requested = Rc::downgrade(&train);
    window.global::<TrainBridge>().on_start_requested(move || {
        if let Some(train) = requested.upgrade() {
            train.start_now();
        }
    });
    let weak = window.as_weak();
    let state = Rc::clone(state);
    let toggled = Rc::clone(&train);
    window.on_idle_train_toggled(move |enabled| {
        let Some(window) = weak.upgrade() else { return };
        state.set_idle_train(&window, enabled);
        toggled.set_enabled(enabled);
    });
    train.start();
    train
}

/// Lets the platform place the window before it first appears.
fn wire_placement(window: &MainWindow, placement: PlacementSource) {
    let weak = window.as_weak();
    placement(Box::new(move |geometry| {
        if let Some(window) = weak.upgrade() {
            apply_window_geometry(window.window(), &geometry);
        }
    }));
}

/// Builds a callback that performs `action` on the window, if it still exists.
fn window_action_handler(window: &MainWindow, action: WindowAction) -> impl Fn() + 'static {
    let weak = window.as_weak();
    move || {
        if let Some(window) = weak.upgrade() {
            perform_window_action(&window, action);
        }
    }
}

#[cfg(test)]
mod tests {
    use cherry_git_domain::ThemePreference;

    use super::*;
    use crate::bindings::reveal_commit;
    use crate::greeting::tests::{FakeClock, greeting_services};
    use crate::presenters::fixtures::{
        FIXTURE_BRANCH, FIXTURE_CHANGED_FILES, FIXTURE_REPO_NAME, FIXTURE_SELECTED_ROW,
        FIXTURE_STAGED_FILES, fixture_snapshot,
    };
    use crate::repository_controller::tests::{
        FakePicker, FixtureGit, immediate_spawner, no_avatars, services,
    };
    use crate::settings_writer::tests::recording_writer;
    use slint::Model;
    use slint::{ModelRc, SharedString, VecModel};
    use std::sync::Arc;
    use std::sync::atomic::AtomicU8;

    const MOCK_REPO_NAME: &str = FIXTURE_REPO_NAME;
    const MOCK_BRANCH_NAME: &str = FIXTURE_BRANCH;
    const MOCK_UNPUSHED_COMMITS: u32 = 1;
    const MOCK_CHANGED_FILES: u32 = FIXTURE_CHANGED_FILES;
    const MOCK_STAGED_FILES: u32 = FIXTURE_STAGED_FILES;

    /// Wires the window's toolbar and a repository controller with fake
    /// services, opens the fixture repository, and selects its merge commit
    /// (as in the design).
    fn wire_fixture_repository(
        window: &MainWindow,
        ui_settings: &UiSettings,
    ) -> Rc<RepositoryController> {
        wire_fixture_repository_with(
            window,
            ui_settings,
            services(std::sync::Arc::new(FixtureGit::default())),
        )
    }

    /// Like [`wire_fixture_repository`], with `services`.
    fn wire_fixture_repository_with(
        window: &MainWindow,
        ui_settings: &UiSettings,
        services: crate::repository_controller::RepositoryServices,
    ) -> Rc<RepositoryController> {
        let toolbar = wire_toolbar(window, |_| {});
        let controller = RepositoryController::new(ControllerParts {
            window: window.as_weak(),
            services,
            worker: Rc::new(RepositoryWorker::inline()),
            folder_picker: Rc::new(FakePicker::default()),
            spawn: immediate_spawner(),
            clock: Rc::new(|| SystemTime::UNIX_EPOCH),
            state: RepositoryState::default(),
            toolbar,
            title_bar: Rc::clone(&ui_settings.title_bar),
            avatars: no_avatars(),
        });
        wire_repository(window, &controller);
        controller.open(fixture_snapshot().root);
        controller.select_row(FIXTURE_SELECTED_ROW);
        controller
    }
    use crate::ui::{
        LanguageChoice as SlintLanguageChoice, LayoutMode as SlintLayoutMode, Locale,
        ToolbarAction as SlintToolbarAction,
    };

    /// Creates a window on the headless testing backend (one per test thread)
    /// with title bar wired to `settings`; returns the settings writer too.
    fn window_with_settings(settings: UserSettings) -> (MainWindow, Rc<SettingsWriter>) {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, _) = recording_writer();
        let writer = Rc::new(writer);
        let ui_settings = wire_settings(&window, settings, Rc::clone(&writer));
        wire_fixture_repository(&window, &ui_settings);
        (window, writer)
    }

    /// Creates a window with default settings (theme follows the OS).
    fn test_window() -> MainWindow {
        window_with_settings(UserSettings::default()).0
    }

    #[test]
    fn saved_dark_theme_is_applied_at_startup() {
        let (window, _) =
            window_with_settings(UserSettings::default().with_theme(ThemePreference::Dark));
        assert!(window.global::<Theme>().get_dark());
    }

    #[test]
    fn saved_light_theme_is_applied_at_startup() {
        let (window, _) =
            window_with_settings(UserSettings::default().with_theme(ThemePreference::Light));
        assert!(!window.global::<Theme>().get_dark());
    }

    #[test]
    fn toggling_theme_saves_explicit_choice() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, store) = recording_writer();
        let writer = Rc::new(writer);
        let start = UserSettings::default().with_theme(ThemePreference::Light);
        wire_settings(&window, start.clone(), Rc::clone(&writer));

        window.invoke_toggle_theme_requested();
        writer.finish();

        assert_eq!(
            store.saved.lock().unwrap().last(),
            Some(&start.clone().with_theme(ThemePreference::Dark))
        );
    }

    #[test]
    fn activation_events_update_window_active_state() {
        let window = test_window();
        assert!(window.get_window_active(), "windows start active");

        let listener = std::rc::Rc::new(RefCell::new(None::<ActivationListener>));
        let slot = Rc::clone(&listener);
        let activations = Rc::new(Cell::new(0));
        let count = Rc::clone(&activations);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let events = Rc::clone(&seen);
        wire_activation(
            &window,
            Box::new(move |_, on_change| *slot.borrow_mut() = Some(on_change)),
            move || count.set(count.get() + 1),
            move |activity| events.borrow_mut().push(activity),
        );
        let listener = listener.borrow();
        let notify = listener
            .as_ref()
            .expect("activation source received a listener");

        notify(WindowActivity::Focused(false));
        assert!(!window.get_window_active());
        assert_eq!(activations.get(), 0, "deactivation does not refresh");
        notify(WindowActivity::Input);
        notify(WindowActivity::Occluded(true));
        assert!(!window.get_window_active(), "other activity is not focus");
        notify(WindowActivity::Focused(true));
        assert!(window.get_window_active());
        assert_eq!(activations.get(), 1, "activation refreshes the greeting");
        assert_eq!(
            *seen.borrow(),
            [
                WindowActivity::Focused(false),
                WindowActivity::Input,
                WindowActivity::Occluded(true),
                WindowActivity::Focused(true),
            ],
            "every event is passed on"
        );
    }

    #[test]
    fn placement_source_sizes_the_window_when_it_answers() {
        let window = test_window();
        let listener = Rc::new(RefCell::new(None::<PlacementListener>));
        let slot = Rc::clone(&listener);
        wire_placement(
            &window,
            Box::new(move |place| *slot.borrow_mut() = Some(place)),
        );
        let place = listener
            .borrow_mut()
            .take()
            .expect("placement source received a listener");
        place(WindowGeometry {
            position: Some(cherry_git_domain::ScreenPoint { x: 30, y: 40 }),
            width: 1111,
            height: 666,
            maximized: false,
        });
        let scale = window.window().scale_factor();
        assert_eq!(
            window.window().size(),
            slint::LogicalSize::new(1111.0, 666.0).to_physical(scale)
        );
    }

    #[test]
    fn title_bar_starts_with_open_repo_and_tabs_layout() {
        let window = test_window();
        assert_eq!(window.get_repo_name(), MOCK_REPO_NAME);
        assert_eq!(window.get_layout_mode(), SlintLayoutMode::Tabs);
    }

    #[test]
    fn toggle_theme_flips_scheme_for_whole_window() {
        let window = test_window();
        let initial = window.global::<Theme>().get_dark();
        window.invoke_toggle_theme_requested();
        assert_eq!(window.global::<Theme>().get_dark(), !initial);
        window.invoke_toggle_theme_requested();
        assert_eq!(window.global::<Theme>().get_dark(), initial);
    }

    /// Advances Slint's mock clock and runs pending animations and
    /// `changed` handlers.
    fn advance(window: &MainWindow, millis: u64) {
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(millis));
        slint::platform::update_timers_and_animations();
        window.window().request_redraw();
    }

    #[test]
    fn theme_toggle_cross_fades_colors() {
        let window = test_window();
        window.show().unwrap();
        let theme = window.global::<Theme>();
        let start = theme.get_dark_amount();
        let target = 1.0 - start;

        window.invoke_toggle_theme_requested();
        advance(&window, 125);
        let midway = theme.get_dark_amount();
        assert!(
            midway > 0.0 && midway < 1.0,
            "expected a partial blend mid-transition, got {midway}"
        );

        advance(&window, 300);
        assert!((theme.get_dark_amount() - target).abs() < f32::EPSILON);
    }

    /// Shows a window at its preferred size, with the given frame mode and
    /// the Terminal and Agent panels opened (they start closed), as most
    /// layout tests need them.
    fn shown_window(frame: WindowFrame) -> MainWindow {
        let window = test_window();
        window.invoke_toggle_terminal_requested();
        window.invoke_toggle_agent_requested();
        apply_window_frame(&window, frame);
        window.show().unwrap();
        window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        settle(&window);
        window
    }

    /// Lets the panel slide animations finish.
    fn settle(window: &MainWindow) {
        advance(window, 1000);
    }

    /// Center of the first element with the given accessible label.
    fn center_of(window: &MainWindow, label: &str) -> slint::LogicalPosition {
        let element =
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
                .next()
                .unwrap_or_else(|| panic!("no element labelled {label:?}"));
        let position = element.absolute_position();
        let size = element.size();
        slint::LogicalPosition::new(
            position.x + size.width / 2.0,
            position.y + size.height / 2.0,
        )
    }

    fn click_at(window: &MainWindow, position: slint::LogicalPosition) {
        use slint::platform::{PointerEventButton, WindowEvent};
        let slint_window = window.window();
        slint_window.dispatch_event(WindowEvent::PointerMoved { position });
        slint_window.dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
        slint_window.dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
    }

    fn double_click_at(window: &MainWindow, position: slint::LogicalPosition) {
        click_at(window, position);
        click_at(window, position);
    }

    /// A point on empty title-bar space (just right of the last menu label).
    fn empty_bar_point(window: &MainWindow, y: f32) -> slint::LogicalPosition {
        let help = center_of(window, "Help");
        slint::LogicalPosition::new(help.x + 40.0, y)
    }

    const FRAMELESS: WindowFrame = WindowFrame::Frameless {
        round_corners: false,
    };

    #[test]
    fn theme_button_toggles_on_first_click() {
        // Regression: a focus-on-click FocusScope swallowed the first press.
        let window = shown_window(FRAMELESS);
        let theme = window.global::<Theme>();
        let initial = theme.get_dark();
        click_at(&window, center_of(&window, "Toggle theme"));
        assert_eq!(theme.get_dark(), !initial);
    }

    /// Height of the element with the given accessible label.
    fn height_of(window: &MainWindow, label: &str) -> Option<f32> {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
            .next()
            .map(|element| element.size().height)
    }

    #[test]
    fn operation_banner_slides_open_and_closed() {
        use crate::ui::{OperationBannerData, OperationKindData};

        let window = shown_window(FRAMELESS);
        let open = OperationBannerData {
            kind: OperationKindData::Merge,
            step: 0,
            total: 0,
            conflicted: 2,
        };
        window.set_operation_banner(open.clone());
        advance(&window, 100);
        let midway = height_of(&window, "Merge in progress").expect("banner shown");
        assert!(midway > 0.0 && midway < 40.0, "midway height {midway}");
        advance(&window, 300);
        assert_eq!(height_of(&window, "Merge in progress"), Some(40.0));
        // Closing keeps the text while it slides away, then hides it.
        window.set_operation_banner(OperationBannerData {
            kind: OperationKindData::None,
            ..open
        });
        advance(&window, 100);
        let closing = height_of(&window, "Merge in progress").expect("still closing");
        assert!(closing > 0.0 && closing < 40.0, "closing height {closing}");
        advance(&window, 300);
        assert_eq!(height_of(&window, "Merge in progress"), None);
    }

    #[test]
    fn modal_dialogs_fade_in_and_leave_the_accessibility_tree() {
        let window = shown_window(FRAMELESS);
        assert!(find(&window, "Stash changes").is_none());
        window.set_stash_open(true);
        advance(&window, 50);
        assert!(find(&window, "Stash changes").is_some());
        window.set_stash_open(false);
        advance(&window, 500);
        assert!(find(&window, "Stash changes").is_none());
    }

    #[test]
    fn double_click_on_bar_toggles_maximize() {
        let window = shown_window(FRAMELESS);
        let point = empty_bar_point(&window, 19.0);
        double_click_at(&window, point);
        assert!(window.window().is_maximized());
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
        double_click_at(&window, point);
        assert!(!window.window().is_maximized());
    }

    #[test]
    fn double_click_in_native_strip_is_left_to_the_os() {
        // Regression: on macOS both AppKit and the app toggled maximize,
        // so a maximized window restored and then maximized again.
        let window = shown_window(WindowFrame::NativeOverlay {
            native_title_bar_height: 28.0,
        });
        double_click_at(&window, empty_bar_point(&window, 10.0));
        assert!(!window.window().is_maximized());

        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_secs(1));
        double_click_at(&window, empty_bar_point(&window, 33.0));
        assert!(window.window().is_maximized());
    }

    #[test]
    fn selecting_layout_updates_title_bar() {
        let window = test_window();
        window.invoke_layout_selected(SlintLayoutMode::Floating);
        assert_eq!(window.get_layout_mode(), SlintLayoutMode::Floating);
        window.invoke_layout_selected(SlintLayoutMode::Stacked);
        assert_eq!(window.get_layout_mode(), SlintLayoutMode::Stacked);
    }

    #[test]
    fn maximize_control_toggles_maximized_state() {
        let window = test_window();
        window.show().unwrap();
        window.invoke_toggle_maximize_requested();
        assert!(window.window().is_maximized());
        window.invoke_toggle_maximize_requested();
        assert!(!window.window().is_maximized());
    }

    #[test]
    fn minimize_control_minimizes_window() {
        let window = test_window();
        window.show().unwrap();
        window.invoke_minimize_requested();
        assert!(window.window().is_minimized());
    }

    /// A window whose closing is guarded by a (fake) terminal's agents.
    fn guarded_window() -> (MainWindow, Rc<TerminalController>) {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, _) = recording_writer();
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::new(writer));
        let repository = wire_fixture_repository(&window, &ui_settings);
        let (terminal, _) = crate::terminal_controller::tests::fake_terminal(&window);
        wire_agent_guards(&window, &terminal, &repository);
        (window, terminal)
    }

    #[test]
    fn close_control_hides_window() {
        let (window, _) = guarded_window();
        window.show().unwrap();
        window.invoke_close_requested();
        assert!(!window.window().is_visible());
    }

    #[test]
    fn the_os_closing_the_window_goes_through_the_close_control() {
        let (window, _) = guarded_window();
        window.show().unwrap();
        window
            .window()
            .dispatch_event(slint::platform::WindowEvent::CloseRequested);
        assert!(!window.window().is_visible());
    }

    /// The toolbar count badges (Push / Pull) drawn now.
    fn toolbar_badges(window: &MainWindow) -> Vec<i_slint_backend_testing::ElementHandle> {
        i_slint_backend_testing::ElementHandle::find_by_element_id(window, "ToolbarButton::badge")
            .collect()
    }

    fn button_label(window: &MainWindow, prefix: &str) -> String {
        i_slint_backend_testing::ElementHandle::query_descendants(
            &i_slint_backend_testing::ElementHandle::find_by_element_type_name(window, "Toolbar")
                .next()
                .expect("toolbar"),
        )
        .match_accessible_role(i_slint_backend_testing::AccessibleRole::Button)
        .find_all()
        .into_iter()
        .filter_map(|button| button.accessible_label())
        .map(|label| label.to_string())
        .find(|label| label.starts_with(prefix))
        .unwrap_or_else(|| panic!("no {prefix} button"))
    }

    #[test]
    fn toolbar_badge_pops_counts_and_pops_out_only_when_shown_or_cleared() {
        let window = test_window();
        window.show().unwrap();
        window.set_push_badge("".into());
        // `changed` runs on the first advance and starts the pop-out timer.
        advance(&window, 1000);
        advance(&window, 1000);
        assert!(toolbar_badges(&window).is_empty(), "no counts, no badges");

        // A count appears: the badge pops in.
        window.set_pull_badge("5".into());
        // The first step creates the badge; its pop starts then.
        advance(&window, 1);
        advance(&window, 60);
        let [badge] = &toolbar_badges(&window)[..] else {
            panic!("one badge");
        };
        let opacity = badge.computed_opacity();
        assert!(opacity > 0.0 && opacity < 1.0, "popping in: {opacity}");
        advance(&window, 1000);
        assert_eq!(badge.computed_opacity(), 1.0);
        assert_eq!(button_label(&window, "Pull"), "Pull (5)");

        // A two-digit count first shows one digit while counting up from 0.
        window.set_pull_badge("".into());
        advance(&window, 1000);
        advance(&window, 1000);
        window.set_pull_badge("30".into());
        advance(&window, 1);
        advance(&window, 10);
        let count_width = || {
            i_slint_backend_testing::ElementHandle::find_by_element_id(
                &window,
                "ToolbarButton::count-text",
            )
            .next()
            .expect("count text")
            .size()
            .width
        };
        let counting = count_width();
        advance(&window, 1000);
        let done = count_width();
        assert!(counting < done, "counting up: {counting} < {done}");
        window.set_pull_badge("5".into());
        advance(&window, 1000);

        // A changed count keeps the shown badge: no new pop.
        window.set_pull_badge("9".into());
        advance(&window, 1);
        advance(&window, 60);
        let [badge] = &toolbar_badges(&window)[..] else {
            panic!("same badge");
        };
        assert_eq!(badge.computed_opacity(), 1.0, "already shown: no pop");
        advance(&window, 1000);
        assert_eq!(button_label(&window, "Pull"), "Pull (9)");

        // Cleared: the badge pops out, then goes away.
        window.set_pull_badge("".into());
        advance(&window, 1);
        advance(&window, 60);
        let [badge] = &toolbar_badges(&window)[..] else {
            panic!("badge kept while popping out");
        };
        let opacity = badge.computed_opacity();
        assert!(opacity > 0.0 && opacity < 1.0, "popping out: {opacity}");
        advance(&window, 1000);
        advance(&window, 1000);
        assert!(
            toolbar_badges(&window).is_empty(),
            "removed after popping out"
        );
        assert_eq!(button_label(&window, "Pull"), "Pull");
    }

    #[test]
    fn toolbar_starts_with_repo_branch_badge_and_closed_panels() {
        let window = test_window();
        assert_eq!(window.get_branch_name(), MOCK_BRANCH_NAME);
        assert_eq!(window.get_push_badge(), MOCK_UNPUSHED_COMMITS.to_string());
        // The mock branch is not behind its upstream.
        assert_eq!(window.get_pull_badge(), "");
        assert!(!window.get_terminal_open());
        assert!(!window.get_agent_open());
    }

    #[test]
    fn panel_toggles_update_only_their_own_state() {
        let window = test_window();
        window.invoke_toggle_terminal_requested();
        assert!(window.get_terminal_open());
        assert!(!window.get_agent_open());
        window.invoke_toggle_agent_requested();
        assert!(window.get_agent_open());
        window.invoke_toggle_terminal_requested();
        assert!(!window.get_terminal_open());
    }

    /// The inspector, terminal and agent stay closed after opening a
    /// repository (which selects a row by default) until the user asks.
    #[test]
    fn panels_open_only_on_user_actions() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, _) = recording_writer();
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::new(writer));
        let toolbar = wire_toolbar(&window, |_| {});
        let controller = RepositoryController::new(ControllerParts {
            window: window.as_weak(),
            services: services(std::sync::Arc::new(FixtureGit::default())),
            worker: Rc::new(RepositoryWorker::inline()),
            folder_picker: Rc::new(FakePicker::default()),
            spawn: immediate_spawner(),
            clock: Rc::new(|| SystemTime::UNIX_EPOCH),
            state: RepositoryState::default(),
            toolbar,
            title_bar: Rc::clone(&ui_settings.title_bar),
            avatars: no_avatars(),
        });
        wire_repository(&window, &controller);
        controller.open(fixture_snapshot().root);
        window.show().unwrap();
        window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));

        assert!(!window.get_terminal_open());
        assert!(!window.get_agent_open());
        assert!(!window.get_details_open());
        assert!(find(&window, "Inspector").is_none());
        assert!(find(&window, "Commit details").is_none());
        assert!(find(&window, "Agent panel").is_none());
        let (_, _, history_width, _) = bounds(&window, "Commit history");

        window.invoke_toggle_agent_requested();
        settle(&window);
        assert!(
            find(&window, "Agent panel").is_some(),
            "agent opens the inspector"
        );
        window.invoke_toggle_agent_requested();
        settle(&window);
        assert!(
            find(&window, "Inspector").is_none(),
            "closing the agent closes it"
        );

        window.invoke_commit_selected(1);
        settle(&window);
        assert!(window.get_details_open());
        assert!(find(&window, "Commit details").is_some());
        let (_, _, narrower, _) = bounds(&window, "Commit history");
        assert!(
            narrower < history_width,
            "the inspector takes room from the history"
        );

        // Tabs layout: the tab strip's close button closes the inspector,
        // agent included.
        window.invoke_toggle_agent_requested();
        settle(&window);
        assert_close_at_end(&window);
        assert!(
            find(&window, "Close agent").is_none(),
            "the agent header does not repeat the tab strip's close button"
        );
        click_at(&window, center_of(&window, "Close inspector"));
        settle(&window);
        assert!(!window.get_details_open());
        assert!(!window.get_agent_open(), "the agent closes with it");
        assert!(find(&window, "Inspector").is_none());
        assert_eq!(
            bounds(&window, "Commit history").2,
            history_width,
            "the history takes the room back"
        );

        // Stacked: the close button sits in the commit details header.
        window.invoke_layout_selected(SlintLayoutMode::Stacked);
        window.invoke_commit_selected(1);
        settle(&window);
        assert_close_at_end(&window);
        click_at(&window, center_of(&window, "Close inspector"));
        settle(&window);
        assert!(find(&window, "Inspector").is_none());

        // Floating: closing the inspector leaves the floating agent open.
        window.invoke_layout_selected(SlintLayoutMode::Floating);
        window.invoke_toggle_agent_requested();
        window.invoke_commit_selected(1);
        settle(&window);
        click_at(&window, center_of(&window, "Close inspector"));
        settle(&window);
        assert!(find(&window, "Inspector").is_none());
        assert!(window.get_agent_open(), "floating agent stays");
    }

    #[test]
    fn toolbar_actions_leave_state_unchanged() {
        let window = test_window();
        window.invoke_toolbar_action_requested(SlintToolbarAction::Push);
        window.invoke_toolbar_action_requested(SlintToolbarAction::SwitchBranch);
        assert_eq!(window.get_branch_name(), MOCK_BRANCH_NAME);
        assert_eq!(window.get_push_badge(), MOCK_UNPUSHED_COMMITS.to_string());
        assert!(!window.get_terminal_open());
        assert!(!window.get_agent_open());
    }

    #[test]
    fn terminal_button_toggles_on_first_click() {
        let window = shown_window(FRAMELESS);
        click_at(&window, center_of(&window, "Terminal"));
        assert!(!window.get_terminal_open());
    }

    #[test]
    fn toolbar_buttons_show_labels_only_when_wide() {
        let window = shown_window(FRAMELESS);
        let fetch_width = |window: &MainWindow| {
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, "Fetch")
                .next()
                .expect("Fetch button")
                .size()
                .width
        };
        let wide = fetch_width(&window);
        window
            .window()
            .set_size(slint::LogicalSize::new(900.0, 760.0));
        let narrow = fetch_width(&window);
        assert!(
            narrow < wide,
            "expected icon-only button when narrow ({narrow} vs {wide})"
        );
    }

    /// Vertical center and height of the first element with the given label.
    fn vertical_box(window: &MainWindow, label: &str) -> (f32, f32) {
        let element =
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
                .next()
                .unwrap_or_else(|| panic!("no element labelled {label:?}"));
        let top = element.absolute_position().y;
        let height = element.size().height;
        (top + height / 2.0, height)
    }

    #[test]
    fn toolbar_controls_are_vertically_centered_and_fit_the_bar() {
        // Regression: the branch chip was taller than the design, leaving no
        // margin above and below it, and controls sat off-center.
        let window = shown_window(FRAMELESS);
        // Toolbar starts under the 38px title bar; its last pixel is a border.
        let expected_center = 38.0 + 49.0 / 2.0;
        let controls = [
            "Branch: main",
            "Fetch",
            "Push (1)",
            "Stash",
            "Filter commits, authors, SHAs",
            "Terminal",
        ];
        for label in controls {
            let (center, height) = vertical_box(&window, label);
            assert!(
                (center - expected_center).abs() <= 0.5,
                "{label:?} centered at {center}, expected {expected_center}"
            );
            assert!(height <= 37.0, "{label:?} is {height}px tall");
        }
        assert_eq!(vertical_box(&window, "Fetch").1, 32.0);
    }

    #[test]
    fn status_bar_starts_with_repository_state() {
        let window = test_window();
        assert_eq!(window.get_status_branch_name(), MOCK_BRANCH_NAME);
        assert_eq!(
            window.get_status_ahead(),
            i32::try_from(MOCK_UNPUSHED_COMMITS).unwrap()
        );
        assert_eq!(window.get_status_behind(), 0);
        assert_eq!(
            window.get_status_changed_files(),
            i32::try_from(MOCK_CHANGED_FILES).unwrap()
        );
        assert_eq!(
            window.get_status_staged_files(),
            i32::try_from(MOCK_STAGED_FILES).unwrap()
        );
        assert!(window.get_agent_ready());
    }

    #[test]
    fn status_bar_is_pinned_to_window_bottom() {
        let window = shown_window(FRAMELESS);
        let element =
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, "Status bar")
                .next()
                .expect("status bar");
        assert_eq!(element.size().height, 28.0);
        assert_eq!(element.absolute_position().y + element.size().height, 760.0);
    }

    #[test]
    fn status_bar_items_have_accessible_labels() {
        let window = shown_window(FRAMELESS);
        for label in [
            "Branch: main",
            "1 ahead, 0 behind",
            "3 changes · 2 staged",
            "Agent ready",
        ] {
            assert!(
                i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, label)
                    .next()
                    .is_some(),
                "no element labelled {label:?}"
            );
        }
    }

    fn size_data(
        state: crate::ui::SizeMetricState,
        size: &str,
        unit: crate::ui::SizeUnit,
    ) -> crate::ui::SizeMetricData {
        crate::ui::SizeMetricData {
            state,
            size: size.into(),
            unit,
        }
    }

    #[test]
    fn status_bar_shows_sizes_only_when_not_hidden() {
        use crate::ui::{SizeMetricState, SizeUnit};

        let window = shown_window(FRAMELESS);
        assert!(!has_label(&window, "Repository size: calculating"));
        window.set_status_repository_size(size_data(
            SizeMetricState::Calculating,
            "",
            SizeUnit::Bytes,
        ));
        window.set_status_directory_size(size_data(
            SizeMetricState::Unavailable,
            "",
            SizeUnit::Bytes,
        ));
        assert!(has_label(&window, "Repository size: calculating"));
        assert!(has_label(&window, "Directory size: unavailable"));

        window.set_status_repository_size(size_data(
            SizeMetricState::Known,
            "42",
            SizeUnit::Megabytes,
        ));
        window.set_status_directory_size(size_data(
            SizeMetricState::Known,
            "1.5",
            SizeUnit::Terabytes,
        ));
        assert!(has_label(&window, "Repository size: 42 MB"));
        assert!(has_label(&window, "Directory size: 1.5 TB"));
        window.set_status_directory_size(size_data(SizeMetricState::Hidden, "", SizeUnit::Bytes));
        assert!(!has_label(&window, "Directory size: 1.5 TB"));
    }

    #[test]
    fn status_bar_with_sizes_fits_minimum_window_width() {
        use crate::ui::{SizeMetricState, SizeUnit};

        let window = shown_window(FRAMELESS);
        window
            .window()
            .set_size(slint::LogicalSize::new(900.0, 760.0));
        window.set_status_repository_size(size_data(
            SizeMetricState::Known,
            "1023",
            SizeUnit::Megabytes,
        ));
        window.set_status_directory_size(size_data(
            SizeMetricState::Known,
            "1023",
            SizeUnit::Gigabytes,
        ));
        let agent = i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            &window,
            "Agent ready",
        )
        .next()
        .expect("agent status");
        let right = agent.absolute_position().x + agent.size().width;
        assert!(right <= 900.0 - 12.0 + 0.5, "agent status ends at {right}");
    }

    #[test]
    fn status_bar_fits_minimum_window_width() {
        let window = shown_window(FRAMELESS);
        window
            .window()
            .set_size(slint::LogicalSize::new(900.0, 760.0));
        let agent = i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            &window,
            "Agent ready",
        )
        .next()
        .expect("agent status");
        let right = agent.absolute_position().x + agent.size().width;
        assert!(right <= 900.0 - 12.0 + 0.5, "agent status ends at {right}");
    }

    #[test]
    fn status_bar_right_items_are_flush_right() {
        // Regression: the agent status was left-aligned inside a stretched box.
        let window = shown_window(FRAMELESS);
        let agent = i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            &window,
            "Agent ready",
        )
        .next()
        .expect("agent status");
        let right = agent.absolute_position().x + agent.size().width;
        assert!(
            (right - (1240.0 - 12.0)).abs() <= 0.5,
            "agent status ends at {right}"
        );
        assert!(
            agent.size().width < 120.0,
            "agent status is {}px wide",
            agent.size().width
        );
    }

    #[test]
    fn status_bar_content_keeps_bottom_margin() {
        // Bar spans 732..760: 1px top border, 2px bottom margin.
        let window = shown_window(FRAMELESS);
        for label in ["Branch: main", "Agent ready"] {
            // "Branch: main" also labels the toolbar chip; take the last match.
            let element =
                i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, label)
                    .last()
                    .unwrap_or_else(|| panic!("no element labelled {label:?}"));
            let height = element.size().height;
            let center = element.absolute_position().y + height / 2.0;
            assert!(
                (center - 745.5).abs() <= 0.5,
                "{label:?} centered at {center}, expected 745.5"
            );
            assert!(height <= 25.0, "{label:?} is {height}px tall");
        }
    }

    // ── Main window body ────────────────────────────────────────────────

    /// First element with the given accessible label, if any.
    fn find(window: &MainWindow, label: &str) -> Option<i_slint_backend_testing::ElementHandle> {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label).next()
    }

    /// Left, top, width, and height of the first element with `label`.
    fn bounds(window: &MainWindow, label: &str) -> (f32, f32, f32, f32) {
        let element =
            find(window, label).unwrap_or_else(|| panic!("no element labelled {label:?}"));
        let position = element.absolute_position();
        let size = element.size();
        (position.x, position.y, size.width, size.height)
    }

    /// Asserts the "Close inspector" button sits at the inspector's right
    /// edge (the end edge in left-to-right languages).
    fn assert_close_at_end(window: &MainWindow) {
        let (inspector_x, _, inspector_width, _) = bounds(window, "Inspector");
        let (close_x, _, close_width, _) = bounds(window, "Close inspector");
        let gap = inspector_x + inspector_width - (close_x + close_width);
        assert!(
            (0.0..=24.0).contains(&gap),
            "close button {gap}px from the inspector's right edge"
        );
    }

    fn resize(window: &MainWindow, width: f32) {
        window
            .window()
            .set_size(slint::LogicalSize::new(width, 760.0));
    }

    /// Body spans from under the toolbar (38 + 50) to above the status bar.
    const BODY_TOP: f32 = 88.0;
    const BODY_BOTTOM: f32 = 760.0 - 28.0;

    #[test]
    fn body_shows_sidebar_history_and_inspector_side_by_side() {
        let window = shown_window(FRAMELESS);
        let (sidebar_x, sidebar_y, sidebar_width, sidebar_height) = bounds(&window, "Sidebar");
        assert_eq!((sidebar_x, sidebar_y), (0.0, BODY_TOP));
        assert_eq!(sidebar_width, 244.0);
        assert_eq!(sidebar_y + sidebar_height, BODY_BOTTOM);

        let (inspector_x, _, inspector_width, _) = bounds(&window, "Inspector");
        assert_eq!(inspector_width, 430.0);
        assert_eq!(inspector_x + inspector_width, 1240.0);

        let (history_x, history_y, history_width, _) = bounds(&window, "Commit history");
        assert_eq!(history_x, 244.0);
        assert_eq!(history_y, BODY_TOP);
        assert_eq!(history_x + history_width, inspector_x);
    }

    #[test]
    fn narrow_window_shrinks_side_panes_and_hides_columns() {
        let window = shown_window(FRAMELESS);
        assert!(find(&window, "AUTHOR").is_some(), "author column when wide");
        assert!(find(&window, "DATE").is_some(), "date column when wide");

        resize(&window, 900.0);
        assert_eq!(bounds(&window, "Sidebar").2, 208.0);
        let (inspector_x, _, inspector_width, _) = bounds(&window, "Inspector");
        assert_eq!(inspector_width, 320.0);
        assert_eq!(inspector_x + inspector_width, 900.0);
        let history_width = bounds(&window, "Commit history").2;
        assert_eq!(history_width, 900.0 - 208.0 - 320.0);
        assert!(find(&window, "AUTHOR").is_none(), "author column hidden");
        assert!(find(&window, "DATE").is_none(), "date column hidden");
    }

    #[test]
    fn history_lists_commits_with_selection() {
        let window = shown_window(FRAMELESS);
        let selected = find(
            &window,
            "Commit 5d02e7a: Merge branch 'fix/rebase-conflict'",
        )
        .expect("selected merge commit row");
        assert_eq!(selected.accessible_item_selected(), Some(true));
        let other = find(
            &window,
            "Commit a1f3c92: Stream agent responses into side panel",
        )
        .expect("another commit row");
        assert_eq!(other.accessible_item_selected(), Some(false));
        assert!(find(&window, "Uncommitted changes · 3 files").is_some());
    }

    #[test]
    fn history_links_open_and_plain_text_still_selects_the_row() {
        use crate::ui::{HistoryBridge, MessagePartData};
        let window = shown_window(FRAMELESS);
        let commits = window.get_commits();
        let index = (0..commits.row_count())
            .find(|&index| {
                commits
                    .row_data(index)
                    .is_some_and(|row| row.sha == "c41a8f0")
            })
            .expect("fixture row");
        let mut row = commits.row_data(index).expect("row");
        let part = |text: &str, url: &str| MessagePartData {
            text: text.into(),
            url: url.into(),
        };
        row.message_parts = slint::ModelRc::new(slint::VecModel::from(vec![
            part("Bump ", ""),
            part("LIB-2", "https://j.example.com/LIB-2"),
            part(" to 1.8.1", ""),
        ]));
        let mut rows: Vec<_> = (0..commits.row_count())
            .filter_map(|index| commits.row_data(index))
            .collect();
        rows[index] = row;
        window.set_commits(slint::ModelRc::new(slint::VecModel::from(rows)));
        // Lay the window out again so the row builds its new pieces.
        resize(&window, 1241.0);
        settle(&window);

        let opened = Rc::new(RefCell::new(Vec::<String>::new()));
        let record = Rc::clone(&opened);
        window
            .global::<HistoryBridge>()
            .on_description_link_clicked(move |url| record.borrow_mut().push(url.into()));
        let selected = Rc::new(RefCell::new(Vec::<i32>::new()));
        let record = Rc::clone(&selected);
        window.on_commit_selected(move |index| record.borrow_mut().push(index));

        // Click across the row: link clicks open the link and do not
        // select; every other click selects the row.
        let (x, y, width, height) = bounds(&window, "Commit c41a8f0: Bump libgit2 to 1.8.1");
        let row = i32::try_from(index).expect("index");
        let (mut link_clicks, mut row_clicks) = (0, 0);
        let mut step = 0.0;
        while step < width {
            let (opened_before, selected_before) = (opened.borrow().len(), selected.borrow().len());
            click_at(
                &window,
                slint::LogicalPosition::new(x + step, y + height / 2.0),
            );
            let opened_now = opened.borrow().len() > opened_before;
            let selected_now = selected.borrow().len() > selected_before;
            assert!(
                !(opened_now && selected_now),
                "one click did both at {step}"
            );
            if opened_now {
                link_clicks += 1;
                assert_eq!(
                    opened.borrow().last().map(String::as_str),
                    Some("https://j.example.com/LIB-2")
                );
            }
            if selected_now {
                row_clicks += 1;
                assert_eq!(selected.borrow().last(), Some(&row));
            }
            step += 3.0;
        }
        assert!(link_clicks > 0, "the link opens");
        assert!(
            row_clicks > link_clicks,
            "plain text and the rest select the row"
        );
    }

    /// Label of the fixture's last history row (row 18).
    const LAST_ROW: &str = "Commit c0ffee1: Persist window layout between sessions";
    const LAST_ROW_INDEX: usize = 18;

    /// The fixture window at its minimum height, where the history shows
    /// only some of its rows.
    fn short_window() -> MainWindow {
        let window = shown_window(FRAMELESS);
        window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 420.0));
        window
    }

    /// Whether the row labelled `label` lies within the history's rows area
    /// (below the column headers).
    fn history_row_in_view(window: &MainWindow, label: &str) -> bool {
        let (_, history_y, _, history_height) = bounds(window, "Commit history");
        let rows_top = history_y + 30.0;
        let rows_bottom = history_y + history_height;
        find(window, label).is_some_and(|row| {
            let top = row.absolute_position().y;
            top >= rows_top - 0.5 && top + row.size().height <= rows_bottom + 0.5
        })
    }

    #[test]
    fn revealing_a_history_row_scrolls_it_into_the_middle() {
        let window = short_window();
        assert!(
            !history_row_in_view(&window, LAST_ROW),
            "last row starts out of view"
        );
        let first = "Uncommitted changes · 3 files";
        assert!(history_row_in_view(&window, first));

        reveal_commit(&window, LAST_ROW_INDEX);
        assert!(
            history_row_in_view(&window, LAST_ROW),
            "revealed row is in view"
        );
        assert!(!history_row_in_view(&window, first), "the list scrolled");

        // A row already in view is left where it is.
        let (_, top_before, _, _) = bounds(&window, LAST_ROW);
        reveal_commit(&window, LAST_ROW_INDEX - 1);
        assert_eq!(bounds(&window, LAST_ROW).1, top_before);

        // Rows past the end change nothing.
        reveal_commit(&window, 500);
        assert_eq!(bounds(&window, LAST_ROW).1, top_before);
    }

    #[test]
    fn reopening_the_repository_scrolls_to_the_selected_row() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, _) = recording_writer();
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::new(writer));
        let controller = wire_fixture_repository(&window, &ui_settings);
        apply_window_frame(&window, FRAMELESS);
        window.show().unwrap();
        window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 420.0));
        reveal_commit(&window, LAST_ROW_INDEX);
        let first = "Uncommitted changes · 3 files";
        assert!(!history_row_in_view(&window, first));

        // As after switching branches: the repository reloads and selects
        // the uncommitted changes (row 0), which come back into view.
        controller.open(fixture_snapshot().root);
        assert!(history_row_in_view(&window, first));
    }

    #[test]
    fn idle_train_drives_up_the_history_scrolling_along_and_can_be_turned_off() {
        use crate::state::idle_train::IDLE_TRAIN_DELAY;

        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, store) = recording_writer();
        let writer = Rc::new(writer);
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::clone(&writer));
        let controller = wire_fixture_repository(&window, &ui_settings);
        let time = Rc::new(Cell::new(std::time::Duration::ZERO));
        let now = Rc::clone(&time);
        let train = wire_idle_train(
            &window,
            &ui_settings,
            &controller,
            true,
            Rc::new(move || now.get()),
        );
        apply_window_frame(&window, FRAMELESS);
        window.show().unwrap();
        window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 420.0));
        reveal_commit(&window, LAST_ROW_INDEX);
        slint::platform::update_timers_and_animations();

        // The history tells the train where the visible rows are.
        let bridge = window.global::<TrainBridge>();
        assert!(bridge.get_graph_shown());
        assert!(bridge.get_list_height() > 0.0);
        let scrolled = bridge.get_list_top();
        assert!(scrolled > 0.0, "scrolled down to the last row");

        train.on_activity(WindowActivity::Focused(false));
        time.set(IDLE_TRAIN_DELAY);
        train.check();
        assert!(bridge.get_running(), "two idle minutes in view");

        // The list scrolls up along with the train, to the top.
        let mut step = IDLE_TRAIN_DELAY;
        while bridge.get_running() && step < IDLE_TRAIN_DELAY * 2 {
            step += std::time::Duration::from_millis(250);
            time.set(step);
            train.frame();
            slint::platform::update_timers_and_animations();
            assert!(bridge.get_list_top() <= scrolled);
        }
        assert!(!bridge.get_running(), "drove off the top");
        assert_eq!(bridge.get_list_top(), 0.0, "followed it to row 0");

        // ⌘⇧T (Ctrl+Shift+T elsewhere) starts one at once; again while it
        // drives changes nothing.
        press_command_shift_chord(&window, "T");
        assert!(bridge.get_running(), "shortcut starts a train");
        let engine = bridge.get_engine_y();
        press_command_shift_chord(&window, "T");
        assert!(bridge.get_running());
        assert_eq!(bridge.get_engine_y(), engine, "the same train");

        // Turning it off saves the choice.
        assert!(window.get_idle_train());
        window.set_idle_train(false);
        window.invoke_idle_train_toggled(false);
        assert!(!ui_settings.settings.borrow().idle_train);
        assert_eq!(
            last_saved(&writer, &store).map(|settings| settings.idle_train),
            Some(false)
        );
        time.set(step + 10 * IDLE_TRAIN_DELAY);
        train.check();
        assert!(!bridge.get_running());
    }

    #[test]
    fn keep_terminal_sessions_setting_is_applied_and_saved() {
        use crate::terminal_controller::tests::fake_terminal;

        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, store) = recording_writer();
        let writer = Rc::new(writer);
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::clone(&writer));
        let (terminal, counts) = fake_terminal(&window);
        wire_terminal_assist(&window, &ui_settings, &terminal, &UserSettings::default());
        assert!(window.get_keep_terminal_sessions());
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        terminal.set_panel_open(true, false);
        terminal.set_repository(Some(first.path()));
        terminal.set_repository(Some(second.path()));
        assert_eq!(counts(), (2, 0), "the first repository's session is kept");

        // Turning it off saves the choice and ends the kept session.
        window.set_keep_terminal_sessions(false);
        window.invoke_keep_terminal_sessions_toggled(false);
        assert!(!ui_settings.settings.borrow().keep_terminal_sessions);
        assert_eq!(
            last_saved(&writer, &store).map(|settings| settings.keep_terminal_sessions),
            Some(false)
        );
        assert_eq!(counts(), (2, 1));
        terminal.set_repository(Some(first.path()));
        assert_eq!(counts(), (3, 2), "switching now ends the session");

        // (The writer has finished: on again only changes the settings.)
        window.invoke_keep_terminal_sessions_toggled(true);
        assert!(window.get_keep_terminal_sessions());
        assert!(ui_settings.settings.borrow().keep_terminal_sessions);

        // A saved "off" applies at startup.
        let off = UserSettings::default().with_keep_terminal_sessions(false);
        let (terminal, counts) = fake_terminal(&window);
        wire_terminal_assist(&window, &ui_settings, &terminal, &off);
        terminal.set_panel_open(true, false);
        terminal.set_repository(Some(first.path()));
        terminal.set_repository(Some(second.path()));
        assert_eq!(counts(), (2, 1));
    }

    #[test]
    fn terminal_toggle_shows_and_hides_bottom_panel() {
        let window = shown_window(FRAMELESS);
        let (_, terminal_y, _, terminal_height) = bounds(&window, "Terminal panel");
        assert_eq!(terminal_height, 220.0);
        assert_eq!(terminal_y + terminal_height, BODY_BOTTOM);
        let open_history_height = bounds(&window, "Commit history").3;

        window.invoke_toggle_terminal_requested();
        settle(&window);
        assert!(find(&window, "Terminal panel").is_none());
        let closed_history_height = bounds(&window, "Commit history").3;
        assert_eq!(closed_history_height, open_history_height + 220.0);
    }

    /// Reads the body layout so a just-triggered slide starts now (the
    /// testing backend does not render, and an animation starts when its
    /// property is first read after the change).
    fn start_slide(window: &MainWindow) {
        bounds(window, "Commit history");
    }

    #[test]
    fn bottom_panel_slides_out_and_back_in() {
        let window = shown_window(FRAMELESS);
        let open_history_height = bounds(&window, "Commit history").3;

        window.invoke_toggle_terminal_requested();
        start_slide(&window);
        advance(&window, 110);
        // Halfway through, the panel still shows and the history has grown
        // by part of the panel's height.
        assert!(
            find(&window, "Terminal panel").is_some(),
            "kept while sliding"
        );
        let sliding = bounds(&window, "Commit history").3 - open_history_height;
        assert!(sliding > 0.0 && sliding < 220.0, "partly hidden: {sliding}");
        settle(&window);
        assert!(
            find(&window, "Terminal panel").is_none(),
            "removed after slide"
        );
        assert_eq!(
            bounds(&window, "Commit history").3,
            open_history_height + 220.0
        );

        window.invoke_toggle_terminal_requested();
        start_slide(&window);
        advance(&window, 110);
        let sliding = open_history_height + 220.0 - bounds(&window, "Commit history").3;
        assert!(sliding > 0.0 && sliding < 220.0, "partly shown: {sliding}");
        // The panel keeps its full height while it slides.
        assert_eq!(bounds(&window, "Terminal panel").3, 220.0);
        settle(&window);
        assert_eq!(bounds(&window, "Commit history").3, open_history_height);
    }

    #[test]
    fn maximize_button_sits_left_of_clear() {
        let window = shown_window(FRAMELESS);
        let maximize = center_of(&window, "Maximize terminal").x;
        let clear = center_of(&window, "Clear terminal").x;
        let git_output = center_of(&window, "Git output").x;
        assert!(
            git_output < maximize && maximize < clear,
            "order: {git_output} {maximize} {clear}"
        );
    }

    #[test]
    fn maximize_button_fills_main_column_and_restores() {
        let window = shown_window(FRAMELESS);
        let open_history_height = bounds(&window, "Commit history").3;

        click_at(&window, center_of(&window, "Maximize terminal"));
        settle(&window);
        assert!(window.global::<PanelLayout>().get_bottom_panel_maximized());
        let (_, terminal_y, _, terminal_height) = bounds(&window, "Terminal panel");
        assert_eq!(terminal_y, BODY_TOP);
        assert_eq!(terminal_height, BODY_HEIGHT);
        assert!(find(&window, "Commit history").is_none(), "history covered");
        assert!(find(&window, "Maximize terminal").is_none());

        click_at(&window, center_of(&window, "Restore terminal panel"));
        settle(&window);
        assert!(!window.global::<PanelLayout>().get_bottom_panel_maximized());
        assert_eq!(bounds(&window, "Terminal panel").3, 220.0);
        assert_eq!(bounds(&window, "Commit history").3, open_history_height);
        assert!(find(&window, "Maximize terminal").is_some());
    }

    #[test]
    fn maximized_terminal_grows_gradually() {
        let window = shown_window(FRAMELESS);
        window
            .global::<PanelLayout>()
            .set_bottom_panel_maximized(true);
        start_slide(&window);
        advance(&window, 110);
        let growing = bounds(&window, "Terminal panel").3;
        assert!(
            growing > 220.0 && growing < BODY_HEIGHT,
            "partly grown: {growing}"
        );
        assert!(
            find(&window, "Commit history").is_some(),
            "kept while growing"
        );
        settle(&window);
        assert_eq!(bounds(&window, "Terminal panel").3, BODY_HEIGHT);
    }

    #[test]
    fn closing_maximized_terminal_restores_panel_mode() {
        let window = shown_window(FRAMELESS);
        let layout = window.global::<PanelLayout>();
        layout.set_bottom_panel_maximized(true);
        settle(&window);

        click_at(&window, center_of(&window, "Close terminal"));
        settle(&window);
        assert!(!layout.get_bottom_panel_maximized());
        assert!(find(&window, "Terminal panel").is_none());

        window.invoke_toggle_terminal_requested();
        settle(&window);
        assert_eq!(bounds(&window, "Terminal panel").3, 220.0);
    }

    #[test]
    fn terminal_splitter_hidden_while_maximized() {
        let window = shown_window(FRAMELESS);
        assert!(find(&window, "Resize terminal panel").is_some());
        window
            .global::<PanelLayout>()
            .set_bottom_panel_maximized(true);
        settle(&window);
        assert!(find(&window, "Resize terminal panel").is_none());
        window
            .global::<PanelLayout>()
            .set_bottom_panel_maximized(false);
        settle(&window);
        assert!(find(&window, "Resize terminal panel").is_some());
    }

    #[test]
    fn inspector_slides_out_and_back_in() {
        let window = shown_window(FRAMELESS);
        // Only the agent keeps the inspector open.
        window.set_details_open(false);
        assert_eq!(bounds(&window, "Commit history").2, 1240.0 - 244.0 - 430.0);

        window.invoke_toggle_agent_requested();
        start_slide(&window);
        advance(&window, 110);
        assert!(find(&window, "Inspector").is_some(), "kept while sliding");
        assert_eq!(bounds(&window, "Inspector").2, 430.0, "keeps full width");
        let history_width = bounds(&window, "Commit history").2;
        assert!(
            history_width > 1240.0 - 244.0 - 430.0 && history_width < 1240.0 - 244.0,
            "partly hidden: {history_width}"
        );
        settle(&window);
        assert!(find(&window, "Inspector").is_none(), "removed after slide");
        assert_eq!(bounds(&window, "Commit history").2, 1240.0 - 244.0);

        window.invoke_toggle_agent_requested();
        start_slide(&window);
        advance(&window, 110);
        let history_width = bounds(&window, "Commit history").2;
        assert!(
            history_width > 1240.0 - 244.0 - 430.0 && history_width < 1240.0 - 244.0,
            "partly shown: {history_width}"
        );
        settle(&window);
        assert_eq!(bounds(&window, "Commit history").2, 1240.0 - 244.0 - 430.0);
    }

    #[test]
    fn terminal_close_button_toggles_terminal() {
        let window = shown_window(FRAMELESS);
        click_at(&window, center_of(&window, "Close terminal"));
        assert!(!window.get_terminal_open());
    }

    #[test]
    fn terminal_close_button_sits_at_the_row_end() {
        let window = shown_window(FRAMELESS);
        let bridge = window.global::<TerminalBridge>();
        bridge.set_shell("zsh".into());
        bridge.set_repo_name("orbit-api".into());
        settle(&window);
        let (panel_x, _, panel_width, _) = bounds(&window, "Terminal panel");
        let (close_x, _, close_width, _) = bounds(&window, "Close terminal");
        let clear = center_of(&window, "Clear terminal").x;
        let git_output = center_of(&window, "Git output").x;
        let shell = center_of(&window, "zsh — orbit-api").x;
        assert!(
            close_x > clear && clear > shell && shell > git_output,
            "order: {git_output} {shell} {clear} {close_x}"
        );
        let gap = panel_x + panel_width - (close_x + close_width);
        assert!((0.0..=12.0).contains(&gap), "close {gap}px from right edge");

        window.global::<Locale>().set_rtl(true);
        settle(&window);
        let (panel_x, _, _, _) = bounds(&window, "Terminal panel");
        let (close_x, _, _, _) = bounds(&window, "Close terminal");
        let git_output = center_of(&window, "Git output").x;
        assert!(
            close_x < git_output,
            "close {close_x} not left of tabs in RTL"
        );
        let gap = close_x - panel_x;
        assert!(
            (0.0..=12.0).contains(&gap),
            "close {gap}px from left edge in RTL"
        );
    }

    #[test]
    fn agent_button_shows_the_default_logo_and_a_three_column_menu() {
        use crate::ui::AgentLaunchMode as SlintLaunchMode;
        use crate::view_models::{AgentChoiceView, AgentLauncherView, AgentUnavailableView};
        use cherry_git_domain::AiAgent;

        let window = shown_window(FRAMELESS);
        let bridge = window.global::<TerminalBridge>();
        bridge.set_repo_name("orbit-api".into());
        let launched = Rc::new(RefCell::new(Vec::new()));
        let record = Rc::clone(&launched);
        bridge.on_launch_agent(move |index, mode| record.borrow_mut().push((index, mode)));
        let choice = |agent, name: &str, is_default, can_resume| AgentChoiceView {
            agent,
            name: name.to_owned(),
            is_default,
            can_resume,
        };
        crate::bindings::apply_agent_launcher(
            &window,
            &AgentLauncherView {
                choices: vec![
                    choice(AiAgent::Claude, "Claude", true, true),
                    choice(AiAgent::Amp, "Amp", false, false),
                ],
                default: Some(0),
                unavailable: AgentUnavailableView::None,
            },
        );
        settle(&window);

        // The main part shows only the logo; its name is for assistive
        // technology.
        let button = center_of(&window, "Start Claude");
        assert!(
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, "Claude")
                .next()
                .is_none(),
            "no name shown in the toolbar"
        );
        click_at(&window, button);
        assert_eq!(*launched.borrow(), vec![(0, SlintLaunchMode::NewSession)]);

        // Without room under the button the menu opens above it.
        // (Positions inside the popup are relative to it, so the test reads
        // the decision.)
        let window_height = bridge.get_window_height();
        bridge.set_window_height(button.y + 20.0);
        click_at(&window, center_of(&window, "More agents"));
        settle(&window);
        assert!(!bridge.get_agent_menu_below());
        let new = center_of(&window, "New session: Claude, Default");
        let resume = center_of(&window, "Continue conversation: Claude");
        let worktree = center_of(&window, "New worktree: Claude");
        assert!(new.x < resume.x && resume.x < worktree.x, "three columns");
        assert!((new.y - resume.y).abs() < 1.0 && (resume.y - worktree.y).abs() < 1.0);
        assert!(
            center_of(&window, "New worktree: Amp").y > worktree.y,
            "agents listed down each column"
        );
        // Amp cannot continue a conversation.
        let resume_amp = i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            &window,
            "Continue conversation: Amp, Not supported",
        )
        .next()
        .unwrap();
        assert_eq!(resume_amp.accessible_enabled(), Some(false));
        // (The testing backend does not route pointer events to popups.)
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            &window,
            "New worktree: Amp",
        )
        .next()
        .unwrap()
        .invoke_accessible_default_action();
        assert_eq!(launched.borrow()[1], (1, SlintLaunchMode::Worktree));

        // With room, it opens below.
        bridge.set_window_height(window_height);
        click_at(&window, center_of(&window, "More agents"));
        settle(&window);
        assert!(bridge.get_agent_menu_below());
    }

    #[test]
    fn new_terminal_button_asks_for_a_session_and_tabs_follow_the_sessions() {
        let window = shown_window(FRAMELESS);
        let bridge = window.global::<TerminalBridge>();
        let asked = Rc::new(Cell::new(0));
        let count = Rc::clone(&asked);
        bridge.on_new_session(move || count.set(count.get() + 1));
        let picked = Rc::new(Cell::new(-1));
        let pick = Rc::clone(&picked);
        bridge.on_session_selected(move |index| pick.set(index));
        bridge.set_shell("zsh".into());

        // No repository: nothing to start a session in.
        bridge.set_repo_name("".into());
        settle(&window);
        click_at(&window, center_of(&window, "New terminal"));
        assert_eq!(asked.get(), 0);

        bridge.set_repo_name("orbit-api".into());
        settle(&window);
        click_at(&window, center_of(&window, "New terminal"));
        assert_eq!(asked.get(), 1);

        let shell = |number| crate::view_models::SessionTabView {
            number,
            ..Default::default()
        };
        crate::bindings::apply_terminal_sessions(&window, &[shell(1), shell(2)], 1);
        settle(&window);
        let first = center_of(&window, "zsh — orbit-api").x;
        let second = center_of(&window, "zsh — orbit-api (2)").x;
        assert!(second > first, "tabs in order: {first} {second}");
        assert!(
            center_of(&window, "New terminal").x > second,
            "the button follows the tabs"
        );
        click_at(&window, center_of(&window, "zsh — orbit-api"));
        assert_eq!(picked.get(), 0);

        // Rows are updated in place.
        let model = bridge.get_sessions();
        crate::bindings::apply_terminal_sessions(&window, &[shell(1)], 0);
        assert_eq!(model.row_count(), 1);
        assert_eq!(bridge.get_active_session(), 0);
    }

    /// Calls made to the `TerminalBridge` callbacks.
    #[derive(Default)]
    struct BridgeCalls {
        keys: Vec<(String, bool, bool, bool, bool)>,
        pastes: usize,
        sizes: Vec<(f32, f32, f32, f32)>,
        tabs: Vec<crate::ui::TerminalTab>,
        clears: usize,
        history_offsets: Vec<i32>,
        copies: usize,
        words: Vec<(i32, i32)>,
        lines: Vec<i32>,
        mouse: Vec<(
            crate::ui::TerminalMouseAction,
            crate::ui::TerminalMouseButton,
            i32,
            i32,
        )>,
    }

    fn record_bridge(window: &MainWindow) -> Rc<RefCell<BridgeCalls>> {
        let calls = Rc::new(RefCell::new(BridgeCalls::default()));
        let bridge = window.global::<TerminalBridge>();
        let sink = Rc::clone(&calls);
        bridge.on_key_pressed(move |text, control, alt, shift, composes| {
            sink.borrow_mut()
                .keys
                .push((text.to_string(), control, alt, shift, composes));
        });
        let sink = Rc::clone(&calls);
        bridge.on_paste(move || sink.borrow_mut().pastes += 1);
        let sink = Rc::clone(&calls);
        bridge.on_resized(move |width, height, cell_width, cell_height| {
            sink.borrow_mut()
                .sizes
                .push((width, height, cell_width, cell_height));
        });
        let sink = Rc::clone(&calls);
        bridge.on_tab_selected(move |tab| sink.borrow_mut().tabs.push(tab));
        let sink = Rc::clone(&calls);
        bridge.on_clear(move || sink.borrow_mut().clears += 1);
        let sink = Rc::clone(&calls);
        bridge.on_copy(move || sink.borrow_mut().copies += 1);
        let sink = Rc::clone(&calls);
        bridge.on_select_word(move |column, row, _| sink.borrow_mut().words.push((column, row)));
        let sink = Rc::clone(&calls);
        bridge.on_select_line(move |row, _| sink.borrow_mut().lines.push(row));
        let sink = Rc::clone(&calls);
        bridge.on_history_scrolled_to(move |offset| sink.borrow_mut().history_offsets.push(offset));
        let sink = Rc::clone(&calls);
        bridge.on_mouse_input(move |action, button, column, row, _, _, _| {
            sink.borrow_mut().mouse.push((action, button, column, row));
        });
        calls
    }

    /// Closes and reopens the bottom panel (recreating the terminal view).
    fn reopen_terminal(window: &MainWindow) {
        window.invoke_toggle_terminal_requested();
        settle(window);
        assert!(find(window, "Terminal panel").is_none());
        window.invoke_toggle_terminal_requested();
        settle(window);
        assert!(find(window, "Terminal panel").is_some());
    }

    fn type_text(window: &MainWindow, text: &str) {
        use slint::platform::WindowEvent;
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.into() });
        window
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text: text.into() });
    }

    #[test]
    fn terminal_view_reports_its_grid_size() {
        let window = shown_window(FRAMELESS);
        let calls = record_bridge(&window);
        // Reopen so the view reports to the recording handlers.
        reopen_terminal(&window);
        let (_, _, panel_width, _) = bounds(&window, "Terminal panel");
        let sizes = calls.borrow().sizes.clone();
        let &(width, height, cell_width, cell_height) = sizes.last().expect("size reported");
        assert!(width > 0.0 && width < panel_width);
        assert!(height > 0.0);
        assert!(cell_width > 0.0 && cell_height > 0.0);
    }

    #[test]
    fn terminal_scrollbar_drags_through_the_history() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let window = shown_window(FRAMELESS);
        let calls = record_bridge(&window);
        reopen_terminal(&window);
        let bridge = window.global::<TerminalBridge>();
        bridge.set_history_rows(100);
        bridge.set_scrollback_offset(0);
        settle(&window);
        let (x, y, width, height) = bounds(&window, "Terminal history");
        assert!(height > 0.0 && width > 0.0);
        let column = x + width / 2.0;
        let slint_window = window.window();
        // Pressing the top of the track jumps to the oldest history.
        let top = slint::LogicalPosition::new(column, y + 1.0);
        slint_window.dispatch_event(WindowEvent::PointerMoved { position: top });
        slint_window.dispatch_event(WindowEvent::PointerPressed {
            position: top,
            button: PointerEventButton::Left,
        });
        // Dragging to the bottom returns to the live screen.
        let bottom = slint::LogicalPosition::new(column, y + height - 1.0);
        slint_window.dispatch_event(WindowEvent::PointerMoved { position: bottom });
        slint_window.dispatch_event(WindowEvent::PointerReleased {
            position: bottom,
            button: PointerEventButton::Left,
        });
        let offsets = calls.borrow().history_offsets.clone();
        assert_eq!(offsets.first(), Some(&100), "{offsets:?}");
        assert_eq!(offsets.last(), Some(&0), "{offsets:?}");
        // The terminal grid did not get the scrollbar's clicks.
        assert!(calls.borrow().mouse.is_empty());
    }

    #[test]
    fn terminal_clicks_are_forwarded_with_their_cell() {
        use crate::ui::{TerminalMouseAction as Action, TerminalMouseButton as Button};
        let window = shown_window(FRAMELESS);
        let calls = record_bridge(&window);
        reopen_terminal(&window);
        let (x, y, _, _) = bounds(&window, "Terminal screen");
        // Inside the first cell (the grid starts 10px, 6px in).
        click_at(&window, slint::LogicalPosition::new(x + 12.0, y + 8.0));
        let mouse = calls.borrow().mouse.clone();
        let presses: Vec<_> = mouse
            .iter()
            .filter(|(action, ..)| *action != Action::Motion)
            .copied()
            .collect();
        assert_eq!(
            presses,
            [
                (Action::Press, Button::Left, 0, 0),
                (Action::Release, Button::Left, 0, 0),
            ]
        );
    }

    #[test]
    fn opened_terminal_takes_focus_and_forwards_keys() {
        let window = shown_window(FRAMELESS);
        let calls = record_bridge(&window);
        window.global::<TerminalBridge>().set_autofocus(true);
        reopen_terminal(&window);
        type_text(&window, "a");
        type_text(
            &window,
            &String::from(char::from(slint::platform::Key::Tab)),
        );
        let keys = calls.borrow().keys.clone();
        let macos = cfg!(target_os = "macos");
        assert_eq!(
            keys,
            [
                ("a".to_owned(), false, false, false, macos),
                ("\t".to_owned(), false, false, false, macos),
            ]
        );
    }

    #[test]
    fn assist_card_animates_in_and_out_and_reports_buttons() {
        use crate::ui::{AssistCardData, AssistCardKind};
        let window = shown_window(FRAMELESS);
        let bridge = window.global::<TerminalBridge>();
        let dismissed = Rc::new(Cell::new(0));
        let count = Rc::clone(&dismissed);
        bridge.on_assist_dismiss(move || count.set(count.get() + 1));
        assert!(find(&window, "Dismiss (Esc)").is_none());

        bridge.set_assist_row(0);
        bridge.set_assist(AssistCardData {
            kind: AssistCardKind::Info,
            agent_name: "Claude".into(),
            request: "what is HEAD".into(),
            message: "The commit you are on.".into(),
            ..AssistCardData::default()
        });
        advance(&window, 300);
        assert!(find(&window, "Copy").is_some());
        click_at(&window, center_of(&window, "Dismiss (Esc)"));
        assert_eq!(dismissed.get(), 1);

        // Hiding fades out with the last content, then leaves the tree.
        bridge.set_assist(AssistCardData::default());
        advance(&window, 60);
        assert!(find(&window, "Dismiss (Esc)").is_some(), "still fading out");
        advance(&window, 400);
        assert!(find(&window, "Dismiss (Esc)").is_none());
    }

    /// `count` terminal rows, each with its row number as text.
    fn numbered_rows(bridge: &TerminalBridge, count: usize) {
        let rows: Vec<_> = (0..count)
            .map(|index| crate::ui::TerminalRowData {
                selection_start: 0,
                selection_end: 0,
                runs: ModelRc::from(Rc::new(VecModel::from(vec![crate::ui::TerminalRunData {
                    column: 0,
                    width: 4,
                    text: format!("r{index}").into(),
                    ..Default::default()
                }]))),
            })
            .collect();
        bridge.set_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
    }

    /// Top and bottom of terminal row `index` as drawn.
    fn row_span(window: &MainWindow, index: usize) -> (f32, f32) {
        let text = i_slint_backend_testing::ElementHandle::find_by_element_id(
            window,
            "TerminalView::run-text",
        )
        .nth(index)
        .expect("row text");
        let top = text.absolute_position().y;
        (top, top + text.size().height)
    }

    /// An assist card offering `command` with `risk`.
    fn step_card(command: &str, risk: crate::ui::StepRisk) -> crate::ui::AssistCardData {
        use crate::ui::{AssistCardData, AssistCardKind, AssistStepData};
        AssistCardData {
            kind: AssistCardKind::Step,
            agent_name: "Claude".into(),
            request: "show status".into(),
            steps: ModelRc::from(Rc::new(VecModel::from(vec![AssistStepData {
                command: command.into(),
                explanation: "Shows the working tree.".into(),
                risk,
            }]))),
            ..AssistCardData::default()
        }
    }

    #[test]
    fn assist_box_sits_under_the_prompt_with_the_command_and_actions_on_one_row() {
        let window = shown_window(FRAMELESS);
        let bridge = window.global::<TerminalBridge>();
        numbered_rows(&bridge, 3);
        bridge.set_assist_row(1);
        bridge.set_assist(step_card("git status", crate::ui::StepRisk::None));
        advance(&window, 300);

        let (command_x, command_y, command_width, command_height) =
            bounds(&window, "Command: git status");
        let (_, prompt_bottom) = row_span(&window, 1);
        let (_, row_two_bottom) = row_span(&window, 2);
        assert!(command_y > prompt_bottom, "under the prompt line");
        assert!(command_y < row_two_bottom + 20.0, "right under it");

        // Command only: the request and explanation are not shown; the
        // explanation is read to assistive technology with the box.
        assert!(find(&window, "Request: show status").is_none());
        assert!(find(&window, "Shows the working tree.").is_none());
        let card = find(&window, "Claude").expect("assist box");
        assert_eq!(
            card.accessible_description().unwrap_or_default(),
            "Shows the working tree."
        );
        let run = bounds(&window, "Run (Enter)");
        assert!(run.0 >= command_x + command_width, "actions at the right");
        let command_center = command_y + command_height / 2.0;
        assert!(
            (run.1 + run.3 / 2.0 - command_center).abs() < 2.0,
            "same row"
        );
        for label in ["Insert (Tab)", "Copy", "Dismiss (Esc)"] {
            assert!(find(&window, label).is_some(), "{label}");
        }
    }

    #[test]
    fn assist_box_shows_waiting_then_answers_as_text() {
        use crate::ui::{AssistCardData, AssistCardKind};
        let window = shown_window(FRAMELESS);
        let bridge = window.global::<TerminalBridge>();
        bridge.set_assist_row(0);
        bridge.set_assist(AssistCardData {
            kind: AssistCardKind::Thinking,
            agent_name: "Claude".into(),
            request: "what is HEAD".into(),
            ..AssistCardData::default()
        });
        advance(&window, 300);
        assert!(find(&window, "Asking Claude… 0s").is_some());
        assert!(find(&window, "Request: what is HEAD").is_some());
        assert!(find(&window, "Cancel (Esc)").is_some());

        bridge.set_assist(AssistCardData {
            kind: AssistCardKind::Info,
            agent_name: "Claude".into(),
            request: "what is HEAD".into(),
            message: "The commit you are on.".into(),
            ..AssistCardData::default()
        });
        advance(&window, 300);
        assert!(find(&window, "The commit you are on.").is_some());
        assert!(find(&window, "Request: what is HEAD").is_none());
        assert!(find(&window, "Run (Enter)").is_none());
    }

    #[test]
    fn assist_box_scrolls_the_terminal_up_when_the_prompt_is_at_the_bottom() {
        let window = shown_window(FRAMELESS);
        let bridge = window.global::<TerminalBridge>();
        numbered_rows(&bridge, 1);
        let (top, bottom) = row_span(&window, 0);
        let (_, screen_y, _, screen_height) = bounds(&window, "Terminal screen");
        // As many rows as fit; the prompt on the last one.
        let rows = ((screen_height - 12.0) / (bottom - top)).floor() as usize;
        numbered_rows(&bridge, rows);
        bridge.set_assist_row(i32::try_from(rows - 1).unwrap());
        // The last row drawn (rows scrolled out of view are not drawn).
        let prompt = |window: &MainWindow| {
            let text = i_slint_backend_testing::ElementHandle::find_by_element_id(
                window,
                "TerminalView::run-text",
            )
            .last()
            .expect("prompt row");
            let top = text.absolute_position().y;
            (top, top + text.size().height)
        };
        let (start, _) = prompt(&window);

        bridge.set_assist(step_card("git status", crate::ui::StepRisk::None));
        advance(&window, 90);
        let (midway, _) = prompt(&window);
        advance(&window, 400);
        let (scrolled, prompt_bottom) = prompt(&window);
        assert!(
            midway < start && scrolled < midway,
            "{start} {midway} {scrolled}"
        );
        let (_, command_y, _, _) = bounds(&window, "Command: git status");
        let (_, run_y, _, run_height) = bounds(&window, "Run (Enter)");
        assert!(command_y > prompt_bottom, "still under the prompt line");
        assert!(
            run_y + run_height <= screen_y + screen_height,
            "box in view"
        );

        // Dismissed: the content scrolls back down.
        bridge.set_assist(crate::ui::AssistCardData::default());
        advance(&window, 500);
        assert!((prompt(&window).0 - start).abs() < 0.5);
    }

    #[test]
    fn assist_box_marks_destructive_commands() {
        let window = shown_window(FRAMELESS);
        let bridge = window.global::<TerminalBridge>();
        bridge.set_assist_row(0);
        bridge.set_assist(step_card("rm -rf build", crate::ui::StepRisk::DeletesFiles));
        advance(&window, 300);
        assert!(find(&window, "Run anyway").is_some());
        assert!(find(&window, "Run (Enter)").is_none());
        let card = find(&window, "Claude").expect("assist box");
        let description = card.accessible_description().unwrap_or_default();
        assert!(
            description.contains("Destructive: deletes files"),
            "{description}"
        );
    }

    #[test]
    fn assist_box_is_hidden_while_its_prompt_line_is_out_of_view() {
        let window = shown_window(FRAMELESS);
        let bridge = window.global::<TerminalBridge>();
        bridge.set_assist(step_card("git status", crate::ui::StepRisk::None));
        advance(&window, 300);
        assert!(find(&window, "Run (Enter)").is_none());
        bridge.set_assist_row(0);
        assert!(find(&window, "Run (Enter)").is_some());
    }

    #[test]
    fn assist_box_actions_are_at_the_reading_end_in_hebrew() {
        let window = shown_window(FRAMELESS);
        apply_language(&window, Language::Hebrew);
        let bridge = window.global::<TerminalBridge>();
        bridge.set_assist_row(0);
        bridge.set_assist(step_card("git status", crate::ui::StepRisk::None));
        advance(&window, 300);
        let (command_x, ..) = bounds(&window, "פקודה: git status");
        let (run_x, _, run_width, _) = bounds(&window, "הרץ (Enter)");
        assert!(
            run_x + run_width <= command_x,
            "actions left of the command"
        );
    }

    #[test]
    fn assist_hint_fades_in_at_the_prompt() {
        let window = shown_window(FRAMELESS);
        let bridge = window.global::<TerminalBridge>();
        let hint = "Type # to activate your AI agent";
        assert!(find(&window, hint).is_none());
        bridge.set_assist_hint_visible(true);
        advance(&window, 300);
        assert!(find(&window, hint).is_some());
        bridge.set_assist_hint_visible(false);
        advance(&window, 300);
        assert!(find(&window, hint).is_none());
    }

    #[test]
    fn terminal_without_autofocus_does_not_take_keys() {
        let window = shown_window(FRAMELESS);
        let calls = record_bridge(&window);
        type_text(&window, "a");
        assert!(calls.borrow().keys.is_empty());
        // Clicking the terminal focuses it.
        click_at(&window, center_of(&window, "Terminal screen"));
        type_text(&window, "b");
        assert_eq!(calls.borrow().keys.len(), 1);
    }

    #[test]
    fn paste_shortcut_pastes_instead_of_typing() {
        use slint::platform::{Key, WindowEvent};
        let window = shown_window(FRAMELESS);
        let calls = record_bridge(&window);
        click_at(&window, center_of(&window, "Terminal screen"));
        let press = |text: SharedString| {
            window
                .window()
                .dispatch_event(WindowEvent::KeyPressed { text });
        };
        let release = |text: SharedString| {
            window
                .window()
                .dispatch_event(WindowEvent::KeyReleased { text });
        };
        // Command+V on macOS (reported as `control`), Ctrl+Shift+V elsewhere.
        press(Key::Control.into());
        if !cfg!(target_os = "macos") {
            press(Key::Shift.into());
        }
        press("v".into());
        release("v".into());
        assert_eq!(calls.borrow().pastes, 1);
        assert!(
            calls.borrow().keys.iter().all(|(text, ..)| text != "v"),
            "not typed"
        );
    }

    #[test]
    fn copy_shortcut_copies_only_with_a_selection() {
        use slint::platform::{Key, WindowEvent};
        let window = shown_window(FRAMELESS);
        let calls = record_bridge(&window);
        click_at(&window, center_of(&window, "Terminal screen"));
        let press = |text: SharedString| {
            window
                .window()
                .dispatch_event(WindowEvent::KeyPressed { text });
        };
        let release = |text: SharedString| {
            window
                .window()
                .dispatch_event(WindowEvent::KeyReleased { text });
        };
        // Command+C on macOS (reported as `control`), Ctrl+Shift+C elsewhere.
        let copy = || {
            press(Key::Control.into());
            if !cfg!(target_os = "macos") {
                press(Key::Shift.into());
            }
            press("c".into());
            release("c".into());
            if !cfg!(target_os = "macos") {
                release(Key::Shift.into());
            }
            release(Key::Control.into());
        };
        copy();
        assert_eq!(calls.borrow().copies, 0, "nothing selected");
        window.global::<TerminalBridge>().set_has_selection(true);
        copy();
        assert_eq!(calls.borrow().copies, 1);
        assert!(
            calls.borrow().keys.iter().all(|(text, ..)| text != "c"),
            "not typed"
        );
    }

    #[test]
    fn double_and_triple_clicks_select_a_word_and_a_row() {
        let window = shown_window(FRAMELESS);
        let calls = record_bridge(&window);
        reopen_terminal(&window);
        let (x, y, _, _) = bounds(&window, "Terminal screen");
        // Inside the first cell (the grid starts 10px, 6px in).
        let cell = slint::LogicalPosition::new(x + 12.0, y + 8.0);
        click_at(&window, cell);
        click_at(&window, cell);
        assert_eq!(calls.borrow().words, [(0, 0)]);
        assert!(calls.borrow().lines.is_empty());
        click_at(&window, cell);
        assert_eq!(calls.borrow().lines, [0]);

        // Once the moment passes, a double click is a word again.
        advance(&window, 1000);
        click_at(&window, cell);
        click_at(&window, cell);
        click_at(&window, cell);
        assert_eq!(calls.borrow().words.len(), 2);
        assert_eq!(calls.borrow().lines, [0, 0]);
    }

    #[test]
    fn panel_tabs_select_and_clear_buttons_clear_the_active_tab() {
        let window = shown_window(FRAMELESS);
        let calls = record_bridge(&window);
        click_at(&window, center_of(&window, "Git output"));
        assert_eq!(calls.borrow().tabs, [crate::ui::TerminalTab::GitOutput]);

        click_at(&window, center_of(&window, "Clear terminal"));
        assert_eq!(calls.borrow().clears, 1);

        let bridge = window.global::<TerminalBridge>();
        bridge.set_active_tab(crate::ui::TerminalTab::GitOutput);
        assert!(
            find(&window, "Terminal screen").is_none(),
            "terminal view hidden"
        );
        assert!(find(&window, "No git commands yet.").is_some());
        click_at(&window, center_of(&window, "Clear Git output"));
        assert_eq!(calls.borrow().clears, 2);

        bridge.set_git_lines(ModelRc::from(Rc::new(VecModel::from(vec![
            crate::ui::TerminalLineData {
                kind: crate::ui::TerminalLineKind::Command,
                text: "git status".into(),
            },
        ]))));
        assert!(find(&window, "No git commands yet.").is_none());
        assert!(find(&window, "git status").is_some());
    }

    #[test]
    fn terminal_status_messages_show_under_the_grid() {
        let window = shown_window(FRAMELESS);
        let bridge = window.global::<TerminalBridge>();
        bridge.set_status(crate::ui::TerminalStatus::Exited);
        bridge.set_exit_code(4);
        assert!(
            find(
                &window,
                "Process exited with code 4. Press Enter to restart."
            )
            .is_some()
        );
        bridge.set_status(crate::ui::TerminalStatus::Failed);
        bridge.set_error_detail("no pty".into());
        assert!(
            find(
                &window,
                "Could not start the shell: no pty. Press Enter to try again."
            )
            .is_some()
        );
        bridge.set_status(crate::ui::TerminalStatus::Starting);
        assert!(find(&window, "Starting shell…").is_some());
    }

    #[test]
    fn terminal_rows_are_drawn() {
        let window = shown_window(FRAMELESS);
        let bridge = window.global::<TerminalBridge>();
        let run = crate::ui::TerminalRunData {
            column: 2,
            width: 5,
            text: "hello".into(),
            ..Default::default()
        };
        bridge.set_rows(ModelRc::from(Rc::new(VecModel::from(vec![
            crate::ui::TerminalRowData {
                runs: ModelRc::from(Rc::new(VecModel::from(vec![run]))),
                selection_start: 0,
                selection_end: 0,
            },
        ]))));
        let texts: Vec<_> = i_slint_backend_testing::ElementHandle::find_by_element_id(
            &window,
            "TerminalView::run-text",
        )
        .collect();
        assert_eq!(texts.len(), 1);
        let x = texts[0].absolute_position().x;
        let (terminal_x, _, _, _) = bounds(&window, "Terminal screen");
        // Column 2 of the grid (10px padding + 2 cells).
        assert!(x > terminal_x + 10.0);
    }

    #[test]
    fn tabs_layout_shows_agent_or_commit_details() {
        let window = shown_window(FRAMELESS);
        assert!(find(&window, "Agent panel").is_some(), "agent starts open");
        assert!(find(&window, "Commit details").is_none());

        window.invoke_toggle_agent_requested();
        assert!(find(&window, "Agent panel").is_none());
        assert!(find(&window, "Commit details").is_some());
    }

    #[test]
    fn tabs_switch_between_commit_and_agent() {
        let window = shown_window(FRAMELESS);
        click_at(&window, center_of(&window, "Commit"));
        assert!(!window.get_agent_open());
        // Clicking the already active tab changes nothing.
        click_at(&window, center_of(&window, "Commit"));
        assert!(!window.get_agent_open());

        let agent_tab =
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, "Agent")
                .find(|element| {
                    element.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Tab)
                })
                .expect("agent tab");
        let position = agent_tab.absolute_position();
        let size = agent_tab.size();
        click_at(
            &window,
            slint::LogicalPosition::new(
                position.x + size.width / 2.0,
                position.y + size.height / 2.0,
            ),
        );
        assert!(window.get_agent_open());
    }

    #[test]
    fn stacked_layout_shows_agent_below_commit_details() {
        let window = shown_window(FRAMELESS);
        window.invoke_layout_selected(SlintLayoutMode::Stacked);
        let (_, detail_y, _, detail_height) = bounds(&window, "Commit details");
        let (agent_x, agent_y, _, agent_height) = bounds(&window, "Agent panel");
        assert!(agent_y >= detail_y + detail_height, "agent below details");
        assert!(agent_x >= 1240.0 - 430.0, "agent inside the inspector");
        assert!(
            (agent_y + agent_height - BODY_BOTTOM).abs() <= 0.5,
            "agent {agent_y}+{agent_height} detail {detail_y}+{detail_height}"
        );

        window.invoke_toggle_agent_requested();
        assert!(find(&window, "Agent panel").is_none());
        assert!(find(&window, "Commit details").is_some());
    }

    #[test]
    fn floating_layout_floats_agent_over_history() {
        let window = shown_window(FRAMELESS);
        window.invoke_layout_selected(SlintLayoutMode::Floating);
        assert!(
            find(&window, "Commit details").is_some(),
            "inspector keeps details"
        );

        let (history_x, _, history_width, _) = bounds(&window, "Commit history");
        let (agent_x, agent_y, agent_width, agent_height) = bounds(&window, "Agent panel");
        assert_eq!(agent_width, 380.0);
        assert!(agent_x >= history_x);
        assert!((agent_x + agent_width - (history_x + history_width - 16.0)).abs() <= 0.5);
        let terminal_top = bounds(&window, "Terminal panel").1;
        assert!((agent_y + agent_height - (terminal_top - 16.0)).abs() <= 0.5);

        // Without the terminal, the card drops to the bottom of the body.
        window.invoke_toggle_terminal_requested();
        settle(&window);
        let (_, agent_y, _, agent_height) = bounds(&window, "Agent panel");
        assert!((agent_y + agent_height - (BODY_BOTTOM - 16.0)).abs() <= 0.5);

        window.invoke_toggle_agent_requested();
        assert!(find(&window, "Agent panel").is_none());
    }

    #[test]
    fn floating_agent_fits_narrow_history() {
        let window = shown_window(FRAMELESS);
        window.invoke_layout_selected(SlintLayoutMode::Floating);
        resize(&window, 900.0);
        let (history_x, _, history_width, _) = bounds(&window, "Commit history");
        let (agent_x, _, agent_width, _) = bounds(&window, "Agent panel");
        assert!(
            agent_x >= history_x + 16.0 - 0.5,
            "card starts inside the history"
        );
        assert!(agent_width <= history_width - 32.0 + 0.5);
    }

    #[test]
    fn agent_close_button_toggles_agent() {
        let window = shown_window(FRAMELESS);
        // The tabs layout closes the agent from its tab strip instead.
        window.invoke_layout_selected(SlintLayoutMode::Stacked);
        settle(&window);
        click_at(&window, center_of(&window, "Close agent"));
        assert!(!window.get_agent_open());
    }

    /// Accessible label of the fixture's checked-out `main` row: ahead of
    /// its upstream, with uncommitted changes.
    const MAIN_ROW: &str = "main, 1 commits ahead of and 0 behind the upstream branch, Uncommitted changes: 3 files, 42 lines added, 7 lines deleted";

    #[test]
    fn sidebar_lists_repository_objects() {
        let window = shown_window(FRAMELESS);
        assert!(find(&window, "Repository: orbit-api").is_some());
        let main = find(&window, MAIN_ROW).expect("checked-out branch");
        assert_eq!(main.accessible_item_selected(), Some(true));
        assert!(find(&window, "Branches (4)").is_some());
        assert!(
            find(
                &window,
                "feature/agent-panel, 3 commits ahead of and 1 behind the upstream branch"
            )
            .is_some()
        );
        // Pull requests need a hosting service and are not listed.
        assert!(find(&window, "Pull requests (0)").is_none());
        // Collapsed sections list no items.
        assert!(find(&window, "Remotes (3)").is_some());
        assert!(find(&window, "Tags (2)").is_some());
        assert!(find(&window, "v2.4.0, 2026-11-14").is_none());
    }

    /// Widths of the ahead and behind pills of the sidebar row labelled
    /// `label`, as drawn.
    fn upstream_pill_widths(window: &MainWindow, label: &str) -> Vec<f32> {
        find(window, label)
            .unwrap_or_else(|| panic!("no row labelled {label:?}"))
            .query_descendants()
            .match_type_name("UpstreamPill")
            .find_all()
            .iter()
            .map(|pill| pill.size().width)
            .collect()
    }

    #[test]
    fn sidebar_branches_show_ahead_and_behind_pills_only_when_out_of_sync() {
        let window = shown_window(FRAMELESS);
        let diverged = upstream_pill_widths(
            &window,
            "feature/agent-panel, 3 commits ahead of and 1 behind the upstream branch",
        );
        assert_eq!(diverged.len(), 2);
        assert!(diverged.iter().all(|width| *width > 0.0), "{diverged:?}");

        let ahead_only = upstream_pill_widths(&window, MAIN_ROW);
        assert!(ahead_only[0] > 0.0, "ahead pill shown: {ahead_only:?}");
        assert!(ahead_only[1].abs() < f32::EPSILON, "no behind pill");

        // No upstream, or a gone one: nothing to show.
        for label in ["release/2.4", "fix/rebase-conflict"] {
            let widths = upstream_pill_widths(&window, label);
            assert!(
                widths.iter().all(|width| width.abs() < f32::EPSILON),
                "{label}: {widths:?}"
            );
        }
    }

    /// Asserts the ahead pill of the `main` row hugs the row's end edge
    /// (right, or left when mirrored), inside the row's 8px end padding.
    fn assert_upstream_pill_at_row_end(window: &MainWindow, rtl: bool) {
        let row = find(window, MAIN_ROW).expect("main branch row");
        let row_x = row.absolute_position().x;
        let row_width = row.size().width;
        let pills = row
            .query_descendants()
            .match_type_name("UpstreamPill")
            .find_all();
        let pill = &pills[0];
        let pill_x = pill.absolute_position().x;
        let pill_width = pill.size().width;
        assert!(pill_width > 0.0, "ahead pill shown");
        let gap = if rtl {
            pill_x - row_x
        } else {
            row_x + row_width - (pill_x + pill_width)
        };
        assert!((gap - 8.0).abs() <= 0.5, "pill {gap}px from the row end");
    }

    #[test]
    fn sidebar_upstream_pill_sits_at_the_row_end() {
        let window = shown_window(FRAMELESS);
        assert_upstream_pill_at_row_end(&window, false);
    }

    #[test]
    fn sidebar_upstream_pill_sits_at_the_row_end_when_mirrored() {
        let window = shown_window(FRAMELESS);
        window.global::<Locale>().set_rtl(true);
        settle(&window);
        assert_upstream_pill_at_row_end(&window, true);
    }

    #[test]
    fn sidebar_upstream_pill_grows_in_when_a_branch_falls_behind() {
        let window = shown_window(FRAMELESS);
        let sections = window.get_sidebar().sections;
        let (items, index, mut item) = slint::Model::iter(&sections)
            .find_map(|section| {
                slint::Model::iter(&section.items)
                    .position(|item| item.label == "main")
                    .and_then(|index| {
                        slint::Model::row_data(&section.items, index)
                            .map(|item| (section.items.clone(), index, item))
                    })
            })
            .expect("main branch row");
        // Level with the upstream on that side: no behind pill. Reading it
        // evaluates the bindings so the change below animates.
        let level = MAIN_ROW;
        assert!(upstream_pill_widths(&window, level)[1].abs() < f32::EPSILON);
        item.behind = 2;
        slint::Model::set_row_data(&items, index, item);

        let label = "main, 1 commits ahead of and 2 behind the upstream branch, Uncommitted changes: 3 files, 42 lines added, 7 lines deleted";
        advance(&window, 0);
        assert!(upstream_pill_widths(&window, label)[1].abs() < f32::EPSILON);
        advance(&window, 100);
        let midway = upstream_pill_widths(&window, label)[1];
        advance(&window, 1000);
        let full = upstream_pill_widths(&window, label)[1];
        assert!(
            midway > 0.0 && midway < full,
            "midway {midway}, full {full}"
        );
    }

    /// Width of the working-tree stats of the sidebar row labelled `label`,
    /// as drawn.
    fn working_stats_width(window: &MainWindow, label: &str) -> f32 {
        find(window, label)
            .unwrap_or_else(|| panic!("no row labelled {label:?}"))
            .query_descendants()
            .match_type_name("WorkingTreeStats")
            .find_first()
            .expect("stats element")
            .size()
            .width
    }

    #[test]
    fn sidebar_shows_working_tree_stats_only_on_the_checked_out_branch() {
        let window = shown_window(FRAMELESS);
        assert!(working_stats_width(&window, MAIN_ROW) > 0.0);
        for label in ["release/2.4", "fix/rebase-conflict"] {
            assert!(
                working_stats_width(&window, label).abs() < f32::EPSILON,
                "{label} has no stats"
            );
        }
    }

    /// Asserts the `main` row's working-tree stats come just before its
    /// upstream pill in reading order, and the pill still ends the row.
    fn assert_working_stats_before_upstream_pill(window: &MainWindow, rtl: bool) {
        let row = find(window, MAIN_ROW).expect("main row");
        let stats = row
            .query_descendants()
            .match_type_name("WorkingTreeStats")
            .find_first()
            .expect("stats");
        let pill = &row
            .query_descendants()
            .match_type_name("UpstreamPill")
            .find_all()[0];
        let (stats_x, pill_x) = (stats.absolute_position().x, pill.absolute_position().x);
        if rtl {
            assert!(stats_x > pill_x, "stats {stats_x} after pill {pill_x}");
        } else {
            assert!(stats_x < pill_x, "stats {stats_x} before pill {pill_x}");
        }
        assert_upstream_pill_at_row_end(window, rtl);
    }

    #[test]
    fn sidebar_working_tree_stats_sit_before_the_upstream_pills() {
        let window = shown_window(FRAMELESS);
        assert_working_stats_before_upstream_pill(&window, false);
    }

    #[test]
    fn sidebar_working_tree_stats_sit_before_the_upstream_pills_when_mirrored() {
        let window = shown_window(FRAMELESS);
        window.global::<Locale>().set_rtl(true);
        settle(&window);
        assert_working_stats_before_upstream_pill(&window, true);
    }

    #[test]
    fn sidebar_working_tree_stats_fade_out_when_the_tree_turns_clean() {
        let window = shown_window(FRAMELESS);
        let sections = window.get_sidebar().sections;
        let (items, index, mut item) = slint::Model::iter(&sections)
            .find_map(|section| {
                slint::Model::iter(&section.items)
                    .position(|item| item.label == "main")
                    .and_then(|index| {
                        slint::Model::row_data(&section.items, index)
                            .map(|item| (section.items.clone(), index, item))
                    })
            })
            .expect("main branch row");
        // Reading it evaluates the bindings so the change below animates.
        let full = working_stats_width(&window, MAIN_ROW);
        assert!(full > 0.0);
        item.changed_files = 0;
        item.added_lines = 0;
        item.deleted_lines = 0;
        slint::Model::set_row_data(&items, index, item);

        let label = "main, 1 commits ahead of and 0 behind the upstream branch";
        advance(&window, 0);
        advance(&window, 100);
        let midway = working_stats_width(&window, label);
        advance(&window, 1000);
        let end = working_stats_width(&window, label);
        assert!(
            midway > 0.0 && midway < full,
            "midway {midway}, full {full}"
        );
        assert!(end.abs() < f32::EPSILON, "collapsed: {end}");
    }

    #[test]
    fn clicking_a_section_header_expands_and_collapses_it() {
        let window = shown_window(FRAMELESS);
        let tag = "v2.4.0, 2026-11-14";
        assert!(find(&window, tag).is_none());

        click_at(&window, center_of(&window, "Tags (2)"));
        assert_eq!(
            find(&window, "Tags (2)").and_then(|header| header.accessible_expanded()),
            Some(true)
        );
        advance(&window, 1000);
        assert!(find(&window, tag).is_some(), "Tags expanded");

        click_at(&window, center_of(&window, "Tags (2)"));
        advance(&window, 60);
        // Items slide closed before they are removed.
        assert!(find(&window, tag).is_some(), "Tags collapsing");
        advance(&window, 1000);
        assert!(find(&window, tag).is_none(), "Tags collapsed");

        click_at(&window, center_of(&window, "Branches (4)"));
        advance(&window, 1000);
        assert!(
            find(
                &window,
                "feature/agent-panel, 3 commits ahead of and 1 behind the upstream branch"
            )
            .is_none()
        );
    }

    #[test]
    fn expanding_a_section_slides_its_items_open() {
        let window = shown_window(FRAMELESS);
        let tag = "v2.4.0, 2026-11-14";
        let (_, header_top, _, header_height) = bounds(&window, "Tags (2)");
        let stashes_top = |window: &MainWindow| bounds(window, "Stashes (2)").1;
        let collapsed = stashes_top(&window);

        click_at(&window, center_of(&window, "Tags (2)"));
        advance(&window, 60);
        let midway = stashes_top(&window);
        advance(&window, 1000);
        let expanded = stashes_top(&window);

        assert!(
            collapsed < midway && midway < expanded,
            "{collapsed} {midway} {expanded}"
        );
        // Two rows of 28px, each after a 1px gap.
        assert!((expanded - collapsed - 58.0).abs() < 0.5);
        let (_, tag_top, _, _) = bounds(&window, tag);
        assert!(tag_top >= header_top + header_height);
    }

    // ── Welcome screen and repository menu ──────────────────────────────

    /// A shown window with no repository open (Welcome screen), whose
    /// folder picker answers with `picked`.
    /// Cloner refusing every clone.
    struct NoCloner;

    impl cherry_git_application::RepositoryCloner for NoCloner {
        fn clone_repository(
            &self,
            _: &cherry_git_domain::RemoteUrl,
            _: &std::path::Path,
            _: &cherry_git_application::CancellationToken,
        ) -> Result<(), cherry_git_application::GitError> {
            Err(cherry_git_application::GitError::GitNotFound)
        }
    }

    fn welcome_window(
        recent: RecentRepositories,
        picked: Option<std::path::PathBuf>,
    ) -> (MainWindow, Rc<RepositoryController>, Rc<SettingsWriter>) {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, _) = recording_writer();
        let writer = Rc::new(writer);
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::clone(&writer));
        let toolbar = wire_toolbar(&window, |_| {});
        let picker = Rc::new(FakePicker::default());
        *picker.answer.borrow_mut() = picked;
        let controller = RepositoryController::new(ControllerParts {
            window: window.as_weak(),
            services: services(std::sync::Arc::new(FixtureGit::default())),
            worker: Rc::new(RepositoryWorker::inline()),
            folder_picker: picker,
            spawn: immediate_spawner(),
            clock: Rc::new(|| SystemTime::UNIX_EPOCH),
            state: RepositoryState::new(recent),
            toolbar,
            title_bar: Rc::clone(&ui_settings.title_bar),
            avatars: no_avatars(),
        });
        wire_repository(&window, &controller);
        let clones = CloneController::new(CloneParts {
            window: window.as_weak(),
            clone: cherry_git_application::CloneRepository::new(Arc::new(NoCloner)),
            folder_picker: Rc::new(FakePicker::default()),
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
            repository: Rc::clone(&controller),
            toasts: ToastController::new(&window),
        });
        wire_clone(&window, &clones);
        controller.start(false);
        let _refresh = wire_greeting(
            &window,
            greeting_services(Some("Ada"), Arc::new(FakeClock(AtomicU8::new(9)))),
            &RepositoryWorker::inline(),
            &immediate_spawner(),
        );
        apply_app_version(&window);
        apply_window_frame(&window, FRAMELESS);
        window.show().unwrap();
        window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        (window, controller, writer)
    }

    /// Triggers the default accessible action of the element labelled
    /// `label` (popup content reports popup-relative positions, so it cannot
    /// be clicked by coordinates in tests).
    fn activate(window: &MainWindow, label: &str) {
        find(window, label)
            .unwrap_or_else(|| panic!("no element labelled {label:?}"))
            .invoke_accessible_default_action();
    }

    #[test]
    fn welcome_screen_replaces_history_and_inspector() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        assert!(find(&window, "Welcome").is_some());
        assert!(has_label(&window, "Good Morning, Ada!"));
        assert!(find(&window, "Inspector").is_none());
        assert!(find(&window, "Terminal panel").is_none());
        assert!(find(&window, "No repository").is_some());
        assert_eq!(window.get_repo_name(), "");
        assert!(!window.get_repository_open());
        let (welcome_x, _, welcome_width, _) = bounds(&window, "Welcome");
        assert_eq!(welcome_x, 244.0);
        assert_eq!(welcome_x + welcome_width, 1240.0);
    }

    #[test]
    fn welcome_screen_shows_the_logo_above_the_greeting() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        let logo =
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, "Cherry Git")
                .find(|element| {
                    element.accessible_role()
                        == Some(i_slint_backend_testing::AccessibleRole::Image)
                })
                .expect("welcome logo");
        let logo_position = logo.absolute_position();
        let logo_size = logo.size();
        let (_, greeting_top, _, _) = bounds(&window, "Good Morning, Ada!");
        assert!(logo_size.height > 0.0);
        assert!(logo_position.y + logo_size.height <= greeting_top);
        // Centered horizontally in the Welcome screen.
        let (welcome_x, _, welcome_width, _) = bounds(&window, "Welcome");
        let logo_center = logo_position.x + logo_size.width / 2.0;
        assert!((logo_center - (welcome_x + welcome_width / 2.0)).abs() < 1.0);
    }

    #[test]
    fn greeting_fades_in_once_the_name_is_known() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        // Back to the state before the lookup finished.
        window.set_greeting(crate::ui::GreetingData {
            ready: false,
            ..window.get_greeting()
        });
        advance(&window, 1000);
        assert!(window.get_greeting_opacity().abs() < f32::EPSILON);

        crate::bindings::apply_greeting_name(&window, Some("Ada"));
        advance(&window, 150);
        let midway = window.get_greeting_opacity();
        assert!(midway > 0.0 && midway < 1.0, "midway opacity {midway}");
        advance(&window, 300);
        assert!((window.get_greeting_opacity() - 1.0).abs() < f32::EPSILON);
        assert!(has_label(&window, "Good Morning, Ada!"));
    }

    #[test]
    fn greeting_follows_the_period_and_omits_a_missing_name() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        crate::bindings::apply_greeting_name(&window, None);
        let cases = [
            (cherry_git_domain::DayPeriod::Morning, "Good Morning!"),
            (cherry_git_domain::DayPeriod::Afternoon, "Good Afternoon!"),
            (cherry_git_domain::DayPeriod::Evening, "Good Evening!"),
            (cherry_git_domain::DayPeriod::Night, "Good Night!"),
        ];
        for (period, text) in cases {
            crate::bindings::apply_greeting_period(&window, period);
            assert!(has_label(&window, text), "{period:?}: {text}");
        }
    }

    #[test]
    fn greeting_is_translated() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        apply_language(&window, Language::Hebrew);
        assert!(has_label(&window, "בוקר טוב, Ada!"));
        assert!(!has_label(&window, "Good Morning, Ada!"));
    }

    #[test]
    fn repository_actions_are_disabled_without_a_repository() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        let fetch = find(&window, "Fetch").expect("fetch button");
        assert_eq!(fetch.accessible_enabled(), Some(false));
        let terminal = find(&window, "Terminal").expect("terminal toggle");
        assert_eq!(terminal.accessible_enabled(), Some(true));
    }

    #[test]
    fn repository_card_opens_menu_with_recent_and_actions() {
        let recent = RecentRepositories::from_paths([fixture_snapshot().root]);
        let (window, _, _) = welcome_window(recent, None);
        click_at(&window, center_of(&window, "No repository"));
        assert!(
            find(&window, "orbit-api, main").is_some(),
            "recent entry with branch"
        );
        let open = find(&window, "Open repository…").expect("open item");
        assert_eq!(open.accessible_enabled(), Some(true));
        let clone = find(&window, "Clone…").expect("clone item");
        assert_eq!(clone.accessible_enabled(), Some(true));
    }

    #[test]
    fn clone_item_opens_the_clone_dialog() {
        let recent = RecentRepositories::from_paths([fixture_snapshot().root]);
        let (window, _, _) = welcome_window(recent, None);
        click_at(&window, center_of(&window, "No repository"));
        activate(&window, "Clone…");
        assert!(window.global::<CloneBridge>().get_open());
        assert!(find(&window, "Repository URL").is_some());
        assert!(find(&window, "Folder name").is_some());
        assert_eq!(
            window.global::<CloneBridge>().get_location(),
            fixture_snapshot()
                .root
                .parent()
                .unwrap()
                .display()
                .to_string()
        );
    }

    #[test]
    fn choosing_a_recent_repository_from_the_menu_opens_it() {
        let recent = RecentRepositories::from_paths([fixture_snapshot().root]);
        let (window, _, _) = welcome_window(recent, None);
        click_at(&window, center_of(&window, "No repository"));
        activate(&window, "orbit-api, main");
        assert!(window.get_sidebar().has_repository);
        assert_eq!(window.get_repo_name(), "orbit-api");
        assert!(find(&window, "Commit history").is_some());
    }

    #[test]
    fn welcome_screen_picked_with_a_repository_open_fades_in_and_out() {
        use crate::ui::{ActiveView, ChangesBridge};
        let recent = RecentRepositories::from_paths([fixture_snapshot().root]);
        let (window, controller, _) = welcome_window(recent, None);
        controller.open(fixture_snapshot().root);
        assert!(find(&window, "Welcome").is_none());

        let bridge = window.global::<ChangesBridge>();
        bridge.set_active_view(ActiveView::Welcome);
        advance(&window, 1);
        assert!(find(&window, "Welcome").is_some(), "fading in");
        advance(&window, 400);
        assert!(find(&window, "Welcome").is_some());
        assert!(find(&window, "Inspector").is_none());

        bridge.set_active_view(ActiveView::History);
        advance(&window, 50);
        assert!(find(&window, "Welcome").is_some(), "kept while fading out");
        advance(&window, 400);
        assert!(find(&window, "Welcome").is_none(), "removed once faded out");
    }

    #[test]
    fn open_repository_item_opens_the_chosen_folder() {
        let (window, _, _) =
            welcome_window(RecentRepositories::default(), Some(fixture_snapshot().root));
        click_at(&window, center_of(&window, "No repository"));
        activate(&window, "Open repository…");
        assert!(window.get_repository_open());
        assert_eq!(window.get_branch_name(), "main");
        assert_eq!(window.get_status_changed_files(), 3);
    }

    #[test]
    fn welcome_start_column_offers_open_clone_and_initialize() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        let open = find(&window, "Open local repository…").expect("open link");
        assert_eq!(open.accessible_enabled(), Some(true));
        let clone = find(&window, "Clone a repository…").expect("clone link");
        assert_eq!(clone.accessible_enabled(), Some(true));
        let init = find(&window, "Initialize a new repository").expect("init link");
        assert_eq!(init.accessible_enabled(), Some(true));
    }

    #[test]
    fn welcome_columns_sit_below_the_greeting_and_follow_reading_direction() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        let (_, greeting_top, _, greeting_height) = bounds(&window, "Good Morning, Ada!");
        let (start_x, start_top, start_width, _) = bounds(&window, "Start");
        let (recent_x, recent_top, _, _) = bounds(&window, "Recent");
        assert!(start_top >= greeting_top + greeting_height);
        assert_eq!(start_top, recent_top);
        assert!(start_x + start_width <= recent_x, "Start before Recent");
        // Centered as a pair in the Welcome screen.
        let (welcome_x, _, welcome_width, _) = bounds(&window, "Welcome");
        let (_, _, recent_width, _) = bounds(&window, "Recent");
        let pair_center = (start_x + recent_x + recent_width) / 2.0;
        assert!((pair_center - (welcome_x + welcome_width / 2.0)).abs() < 1.0);

        apply_language(&window, Language::Hebrew);
        let (start_x, _, _, _) = bounds(&window, "התחלה");
        let (recent_x, _, recent_width, _) = bounds(&window, "אחרונים");
        assert!(recent_x + recent_width <= start_x, "mirrored");
    }

    #[test]
    fn welcome_columns_shrink_in_a_narrow_pane() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        window
            .window()
            .set_size(slint::LogicalSize::new(900.0, 760.0));
        let (welcome_x, _, welcome_width, _) = bounds(&window, "Welcome");
        let (start_x, _, _, _) = bounds(&window, "Start");
        let (recent_x, _, recent_width, _) = bounds(&window, "Recent");
        assert!(start_x >= welcome_x);
        assert!(recent_x + recent_width <= welcome_x + welcome_width);
    }

    #[test]
    fn welcome_shows_the_app_version_centered_under_the_columns() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        let label = format!("Version {}", env!("CARGO_PKG_VERSION"));
        let (version_x, version_top, version_width, _) = bounds(&window, &label);
        let (_, start_top, _, start_height) = bounds(&window, "Start");
        // Set apart from the columns by `Theme.welcome-version-gap`.
        assert!(
            version_top >= start_top + start_height + 48.0,
            "well below the columns"
        );
        let (welcome_x, _, welcome_width, _) = bounds(&window, "Welcome");
        let version_center = version_x + version_width / 2.0;
        assert!((version_center - (welcome_x + welcome_width / 2.0)).abs() < 1.0);

        apply_language(&window, Language::Russian);
        assert!(has_label(
            &window,
            &format!("Версия {}", env!("CARGO_PKG_VERSION"))
        ));
    }

    #[test]
    fn welcome_clone_link_opens_the_clone_dialog() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        assert!(!window.global::<CloneBridge>().get_open());
        click_at(&window, center_of(&window, "Clone a repository…"));
        assert!(window.global::<CloneBridge>().get_open());
        assert!(find(&window, "Repository URL").is_some());
    }

    #[test]
    fn welcome_open_link_opens_the_chosen_folder() {
        let (window, _, _) =
            welcome_window(RecentRepositories::default(), Some(fixture_snapshot().root));
        click_at(&window, center_of(&window, "Open local repository…"));
        assert!(window.get_repository_open());
        assert!(find(&window, "Welcome").is_none());
    }

    #[test]
    fn welcome_initialize_link_creates_and_opens_the_chosen_folder() {
        let (window, _, _) =
            welcome_window(RecentRepositories::default(), Some(fixture_snapshot().root));
        click_at(&window, center_of(&window, "Initialize a new repository"));
        assert!(window.get_repository_open());
        assert!(find(&window, "Welcome").is_none());
    }

    #[test]
    fn initialize_repository_request_opens_the_new_repository() {
        let (window, _, _) =
            welcome_window(RecentRepositories::default(), Some(fixture_snapshot().root));
        // What File > Initialize a new repository… sends.
        window.invoke_initialize_repository_requested();
        assert!(window.get_repository_open());
        assert_eq!(window.get_branch_name(), "main");
    }

    #[test]
    fn welcome_recent_column_lists_repositories_and_opens_them() {
        let root = fixture_snapshot().root;
        let (window, _, _) = welcome_window(RecentRepositories::from_paths([root.clone()]), None);
        assert!(find(&window, "No recent repositories").is_none());
        let entry = find(&window, "orbit-api, main").expect("recent link with branch");
        assert_eq!(
            entry.accessible_description().as_deref(),
            Some(root.display().to_string().as_str())
        );
        click_at(&window, center_of(&window, "orbit-api, main"));
        assert!(window.get_sidebar().has_repository);
        assert_eq!(window.get_repo_name(), "orbit-api");
    }

    #[test]
    fn welcome_recent_column_says_when_empty() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        assert!(find(&window, "No recent repositories").is_some());
    }

    #[test]
    fn welcome_columns_hide_while_a_repository_opens() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        window.set_sidebar(crate::ui::SidebarData {
            loading: true,
            ..window.get_sidebar()
        });
        assert!(has_label(&window, "Opening repository…"));
        assert!(find(&window, "Open local repository…").is_none());
        assert!(find(&window, "Recent").is_none());
    }

    #[test]
    fn welcome_columns_fade_in_with_the_greeting() {
        let (window, _, _) = welcome_window(RecentRepositories::default(), None);
        window.set_greeting(crate::ui::GreetingData {
            ready: false,
            ..window.get_greeting()
        });
        advance(&window, 1000);
        let start = find(&window, "Start").expect("start column");
        assert!(start.computed_opacity() < f32::EPSILON);
        crate::bindings::apply_greeting_name(&window, Some("Ada"));
        advance(&window, 150);
        let midway = start.computed_opacity();
        assert!(midway > 0.0 && midway < 1.0, "midway opacity {midway}");
        advance(&window, 300);
        assert!((start.computed_opacity() - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn folder_that_is_not_a_repository_shows_an_error_note() {
        let (window, _, _) =
            welcome_window(RecentRepositories::default(), Some("/tmp/plain".into()));
        window.invoke_open_repository_requested();
        assert!(!window.get_sidebar().has_repository);
        assert!(find(&window, "Not a Git repository: /tmp/plain").is_some());
    }

    #[test]
    fn clicking_history_rows_and_files_updates_the_inspector() {
        let window = shown_window(FRAMELESS);
        window.invoke_toggle_agent_requested();
        window.invoke_commit_selected(1);
        assert_eq!(window.get_commit_detail().sha, "5d02e7a", "fixture details");
        let rows = window.get_commits();
        assert!(slint::Model::row_data(&rows, 1).unwrap().selected);
        window.invoke_file_selected(2);
        assert_eq!(window.get_commit_detail().diff_path, "Cargo.toml");
        // Negative indexes from the UI are ignored.
        window.invoke_commit_selected(-1);
        window.invoke_file_selected(-1);
        window.invoke_recent_repository_selected(-1);
        assert!(slint::Model::row_data(&rows, 1).unwrap().selected);
    }

    #[test]
    fn clicking_a_sidebar_stash_shows_it_in_the_inspector() {
        let window = shown_window(FRAMELESS);
        window.invoke_sidebar_section_toggled(crate::ui::SidebarSectionKind::Stashes);
        advance(&window, 1000);
        click_at(&window, center_of(&window, "spike markdown"));
        assert!(window.get_details_open());
        let detail = window.get_commit_detail();
        assert!(detail.stash);
        assert!(!detail.merge);
        assert!(!slint::Model::iter(&window.get_commits()).any(|row| row.selected));
        let highlighted: Vec<_> = slint::Model::iter(&window.get_sidebar().sections)
            .flat_map(|section| slint::Model::iter(&section.items).collect::<Vec<_>>())
            .filter(|item| item.selected)
            .map(|item| item.label.to_string())
            .collect();
        assert_eq!(highlighted, ["spike markdown"]);
    }

    #[test]
    fn clicking_a_sidebar_tag_selects_it_and_its_commit() {
        let window = shown_window(FRAMELESS);
        window.invoke_sidebar_section_toggled(crate::ui::SidebarSectionKind::Tags);
        advance(&window, 1000);
        let tags_section = |window: &MainWindow| {
            slint::Model::iter(&window.get_sidebar().sections)
                .find(|section| section.kind == crate::ui::SidebarSectionKind::Tags)
                .expect("tags section")
        };
        let shown_items = tags_section(&window).items;
        click_at(&window, center_of(&window, "v2.3.1, 2026-11-06"));
        // The item rows are updated in place (so the highlight animates).
        assert!(tags_section(&window).items == shown_items);

        let rows = window.get_commits();
        let selected: Vec<_> = slint::Model::iter(&rows)
            .filter(|row| row.selected)
            .map(|row| row.sha.to_string())
            .collect();
        assert_eq!(selected, ["0c9e3d5"]);
        let highlighted: Vec<_> = slint::Model::iter(&tags_section(&window).items)
            .filter(|item| item.selected)
            .map(|item| item.label.to_string())
            .collect();
        assert_eq!(highlighted, ["v2.3.1"]);

        // Items of sections without a target, and bad indexes, select
        // nothing.
        window.invoke_sidebar_item_selected(crate::ui::SidebarSectionKind::Submodules, 0);
        window.invoke_sidebar_item_selected(crate::ui::SidebarSectionKind::Tags, -1);
        window.invoke_sidebar_item_selected(crate::ui::SidebarSectionKind::Branches, -1);
        assert!(
            slint::Model::iter(&window.get_commits())
                .any(|row| row.selected && row.sha == "0c9e3d5")
        );
    }

    fn highlighted_sidebar_items(window: &MainWindow) -> Vec<String> {
        slint::Model::iter(&window.get_sidebar().sections)
            .flat_map(|section| slint::Model::iter(&section.items).collect::<Vec<_>>())
            .filter(|item| item.selected)
            .map(|item| item.label.to_string())
            .collect()
    }

    fn selected_commits(window: &MainWindow) -> Vec<String> {
        slint::Model::iter(&window.get_commits())
            .filter(|row| row.selected)
            .map(|row| row.sha.to_string())
            .collect()
    }

    #[test]
    fn clicking_a_sidebar_branch_selects_it_and_its_tip() {
        let window = shown_window(FRAMELESS);
        // The checked-out branch starts highlighted.
        assert_eq!(highlighted_sidebar_items(&window), ["main"]);

        click_at(&window, center_of(&window, "fix/rebase-conflict"));
        assert_eq!(highlighted_sidebar_items(&window), ["fix/rebase-conflict"]);
        assert_eq!(selected_commits(&window), ["9f2b6d3"]);

        // Remote-tracking branches are picked the same way.
        window.invoke_sidebar_item_selected(crate::ui::SidebarSectionKind::Remotes, 2);
        assert_eq!(highlighted_sidebar_items(&window), ["origin/main"]);
        assert_eq!(selected_commits(&window), ["5d02e7a"]);
    }

    fn remote_labels(window: &MainWindow) -> Vec<(String, bool)> {
        let sections = window.get_sidebar().sections;
        let remotes = slint::Model::iter(&sections)
            .find(|section| section.kind == crate::ui::SidebarSectionKind::Remotes)
            .expect("Remotes section");
        slint::Model::iter(&remotes.items)
            .map(|item| (item.label.to_string(), item.hidden))
            .collect()
    }

    #[test]
    fn branch_folders_setting_also_groups_remote_branches() {
        use crate::ui::BranchLayoutChoice as SlintBranchLayoutChoice;
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, _store) = recording_writer();
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::new(writer));
        let controller = wire_fixture_repository(&window, &ui_settings);
        wire_branch_layout(&window, &ui_settings, &controller);
        assert_eq!(remote_labels(&window)[0].0, "origin/develop");

        window.invoke_branch_layout_choice_selected(SlintBranchLayoutChoice::Folders);
        let label = |text: &str, hidden| (text.to_owned(), hidden);
        assert_eq!(
            remote_labels(&window),
            [
                label("origin", false),
                label("feature", true),
                label("agent-panel", true),
                label("develop", true),
                label("main", true),
            ]
        );

        // The remote folder opens; its branches are picked by their row.
        let remotes = crate::ui::SidebarSectionKind::Remotes;
        window.invoke_sidebar_item_selected(remotes, 0);
        assert!(!remote_labels(&window)[4].1, "origin/main shown");
        assert!(remote_labels(&window)[2].1, "origin/feature still closed");
        window.invoke_sidebar_item_selected(remotes, 4);
        assert_eq!(highlighted_sidebar_items(&window), ["main"]);
        assert_eq!(selected_commits(&window), ["5d02e7a"]);
        window.invoke_sidebar_item_selected(remotes, 0);
        assert!(remote_labels(&window)[4].1, "origin closed again");

        // Back to flat: full names again.
        window.invoke_branch_layout_choice_selected(SlintBranchLayoutChoice::Flat);
        assert_eq!(remote_labels(&window)[2], label("origin/main", false));
    }

    /// History row 3 of the fixture (row 2 starts selected).
    const ROW_3_LABEL: &str = "Commit 9f2b6d3: Handle detached HEAD during interactive rebase";

    #[test]
    fn left_clicking_a_commit_row_selects_it_under_its_context_menu_area() {
        let window = shown_window(FRAMELESS);
        click_at(&window, center_of(&window, ROW_3_LABEL));
        let rows = window.get_commits();
        assert!(slint::Model::row_data(&rows, 3).unwrap().selected);
    }

    /// Presses `key` with ⌘ (macOS) or Ctrl (elsewhere) held. Slint
    /// reports ⌘ as Control on macOS (its winit backend swaps the two), and
    /// the testing backend does no swapping, so Control stands for both.
    fn press_command_chord(window: &MainWindow, key: &str) {
        use slint::platform::WindowEvent;
        let modifier: slint::SharedString = slint::platform::Key::Control.into();
        let slint_window = window.window();
        slint_window.dispatch_event(WindowEvent::KeyPressed {
            text: modifier.clone(),
        });
        slint_window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        slint_window.dispatch_event(WindowEvent::KeyReleased { text: key.into() });
        slint_window.dispatch_event(WindowEvent::KeyReleased { text: modifier });
    }

    /// Presses ⌘⇧`key` (Ctrl+Shift+`key` elsewhere): the testing backend
    /// reports ⌘ as Control on every OS.
    fn press_command_shift_chord(window: &MainWindow, key: &str) {
        use slint::platform::{Key, WindowEvent};
        let control: slint::SharedString = Key::Control.into();
        let shift: slint::SharedString = Key::Shift.into();
        let slint_window = window.window();
        for modifier in [&control, &shift] {
            slint_window.dispatch_event(WindowEvent::KeyPressed {
                text: modifier.clone(),
            });
        }
        slint_window.dispatch_event(WindowEvent::KeyPressed { text: key.into() });
        slint_window.dispatch_event(WindowEvent::KeyReleased { text: key.into() });
        for modifier in [shift, control] {
            slint_window.dispatch_event(WindowEvent::KeyReleased { text: modifier });
        }
    }

    fn selected_rows(window: &MainWindow) -> Vec<usize> {
        let rows = window.get_commits();
        slint::Model::iter(&rows)
            .enumerate()
            .filter_map(|(index, row)| row.selected.then_some(index))
            .collect()
    }

    /// A shown window with the terminal and agent closed, as at startup
    /// (nothing has been clicked).
    fn startup_window() -> MainWindow {
        let window = test_window();
        window.show().unwrap();
        window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        settle(&window);
        window
    }

    #[test]
    fn arrow_keys_move_the_history_selection_without_clicking_first() {
        use slint::platform::Key;
        let window = startup_window();
        assert_eq!(selected_rows(&window), [FIXTURE_SELECTED_ROW]);
        press_key(&window, Key::DownArrow);
        assert_eq!(selected_rows(&window), [FIXTURE_SELECTED_ROW + 1]);
        press_key(&window, Key::UpArrow);
        assert_eq!(selected_rows(&window), [FIXTURE_SELECTED_ROW]);
        for _ in 0..10 {
            press_key(&window, Key::UpArrow);
        }
        assert_eq!(selected_rows(&window), [0], "stops at the top");
    }

    #[test]
    fn arrow_keys_move_the_history_selection_after_clicking_a_row() {
        use slint::platform::Key;
        let window = shown_window(FRAMELESS);
        click_at(&window, center_of(&window, ROW_3_LABEL));
        assert_eq!(selected_rows(&window), [3]);
        press_key(&window, Key::DownArrow);
        assert_eq!(selected_rows(&window), [4]);
        press_key(&window, Key::UpArrow);
        press_key(&window, Key::UpArrow);
        assert_eq!(selected_rows(&window), [2]);
    }

    #[test]
    fn arrow_keys_leave_the_history_alone_on_other_screens() {
        use slint::platform::Key;
        let window = startup_window();
        window
            .global::<ChangesBridge>()
            .set_active_view(crate::ui::ActiveView::Dashboard);
        settle(&window);
        press_key(&window, Key::DownArrow);
        assert_eq!(selected_rows(&window), [FIXTURE_SELECTED_ROW]);
    }

    #[test]
    fn command_j_shows_and_hides_the_terminal_without_clicking_first() {
        let window = startup_window();
        assert!(!window.get_terminal_open());
        press_command_chord(&window, "j");
        assert!(window.get_terminal_open());
        settle(&window);
        // Pressed again while the terminal has the focus.
        press_command_chord(&window, "j");
        assert!(!window.get_terminal_open());
        settle(&window);
        // The focus left with the terminal and came back to the window.
        press_command_chord(&window, "j");
        assert!(window.get_terminal_open());
    }

    #[test]
    fn command_i_reaches_the_agent_shortcut_without_clicking_first() {
        let window = startup_window();
        let pressed = Rc::new(Cell::new(0));
        let count = Rc::clone(&pressed);
        window.on_agent_shortcut(move || count.set(count.get() + 1));
        press_command_chord(&window, "i");
        assert_eq!(pressed.get(), 1);
    }

    #[test]
    fn about_dialog_shows_the_version_and_links_and_closes_on_escape_or_its_button() {
        use slint::platform::Key;
        use slint::{ModelRc, VecModel};

        use crate::ui::{AboutLinkData, AboutLinkKind};
        let window = startup_window();
        let bridge = window.global::<AboutBridge>();
        let opened = Rc::new(RefCell::new(Vec::<String>::new()));
        let record = Rc::clone(&opened);
        bridge.on_link_clicked(move |url| record.borrow_mut().push(url.into()));
        bridge.set_version("1.2.3".into());
        bridge.set_links(ModelRc::new(VecModel::from(vec![
            AboutLinkData {
                kind: AboutLinkKind::Repository,
                url: "https://github.com/developer82/cherry-git".into(),
                display: "github.com/developer82/cherry-git".into(),
            },
            AboutLinkData {
                kind: AboutLinkKind::Website,
                url: "http://cherrygit.susita.com".into(),
                display: "cherrygit.susita.com".into(),
            },
        ])));
        assert!(
            find(&window, "Source code on GitHub").is_none(),
            "closed at startup"
        );

        window.set_about_open(true);
        settle(&window);
        assert!(find(&window, "About Cherry Git").is_some());
        assert!(has_label(&window, "Version 1.2.3"));
        // A boxed close button at the end of the header bar.
        let (card_x, card_top, card_width, _) = bounds(&window, "About Cherry Git");
        let (close_x, close_top, close_width, close_height) = bounds(&window, "Close About");
        assert!(close_top - card_top < 30.0, "in the header");
        assert!(
            card_x + card_width - (close_x + close_width) < 30.0,
            "at the right"
        );
        assert!(close_width <= 32.0 && close_height <= 32.0, "small");
        click_at(&window, center_of(&window, "Source code on GitHub"));
        click_at(&window, center_of(&window, "Website"));
        assert_eq!(
            *opened.borrow(),
            [
                "https://github.com/developer82/cherry-git",
                "http://cherrygit.susita.com"
            ]
        );

        press_key(&window, Key::Escape);
        assert!(!window.get_about_open());
        settle(&window);
        assert!(
            find(&window, "Source code on GitHub").is_none(),
            "gone after fading out"
        );

        // The close button closes it too.
        window.set_about_open(true);
        settle(&window);
        click_at(&window, center_of(&window, "Close About"));
        assert!(!window.get_about_open());
    }

    #[test]
    fn escape_closes_the_commit_details_and_keeps_the_selection() {
        use slint::platform::Key;
        let window = startup_window();
        press_key(&window, Key::Escape);
        assert!(!window.get_details_open(), "nothing to close");
        window.invoke_commit_selected(2);
        assert!(window.get_details_open());
        press_key(&window, Key::Escape);
        assert!(!window.get_details_open());
        assert_eq!(selected_rows(&window), [2], "selection stays");
        // The arrow keys open them again with the next row.
        press_key(&window, Key::DownArrow);
        assert!(window.get_details_open());
    }

    #[test]
    fn command_c_copies_the_selected_commit_id() {
        use crate::repository_controller::tests::RecordingClipboard;
        use slint::platform::Key;
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, _) = recording_writer();
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::new(writer));
        let clipboard = Arc::new(RecordingClipboard::default());
        let services = crate::repository_controller::RepositoryServices {
            clipboard: Arc::clone(&clipboard) as _,
            ..services(Arc::new(FixtureGit::default()))
        };
        wire_fixture_repository_with(&window, &ui_settings, services);
        window.show().unwrap();
        settle(&window);
        window.invoke_commit_selected(2);
        press_command_chord(&window, "c");
        assert_eq!(*clipboard.written.lock().unwrap(), ["5d02e7a"]);
        // Plain "c" is not the shortcut.
        press_key(&window, Key::DownArrow);
        type_text(&window, "c");
        assert_eq!(clipboard.written.lock().unwrap().len(), 1);
    }

    #[test]
    fn right_clicking_a_commit_row_offers_copy_without_selecting() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let window = shown_window(FRAMELESS);
        assert!(find(&window, "Copy").is_none(), "menu closed at first");
        let position = center_of(&window, ROW_3_LABEL);
        let slint_window = window.window();
        slint_window.dispatch_event(WindowEvent::PointerMoved { position });
        slint_window.dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Right,
        });
        slint_window.dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Right,
        });
        assert!(find(&window, "Copy").is_some(), "context menu shown");
        let rows = window.get_commits();
        assert!(!slint::Model::row_data(&rows, 3).unwrap().selected);
        // Negative indexes from the UI are ignored.
        window.invoke_commit_copy_requested(-1);
    }

    fn branch_labels(window: &MainWindow) -> Vec<(String, bool)> {
        let sections = window.get_sidebar().sections;
        let branches = slint::Model::row_data(&sections, 0).unwrap();
        assert_eq!(branches.kind, crate::ui::SidebarSectionKind::Branches);
        slint::Model::iter(&branches.items)
            .map(|item| (item.label.to_string(), item.hidden))
            .collect()
    }

    #[test]
    fn branch_layout_choice_lists_sidebar_branches_in_folders_and_is_saved() {
        use crate::ui::BranchLayoutChoice as SlintBranchLayoutChoice;
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, store) = recording_writer();
        let writer = Rc::new(writer);
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::clone(&writer));
        let controller = wire_fixture_repository(&window, &ui_settings);
        wire_branch_layout(&window, &ui_settings, &controller);
        apply_window_frame(&window, FRAMELESS);
        window.show().unwrap();
        window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        settle(&window);
        assert_eq!(
            window.get_branch_layout_choice(),
            SlintBranchLayoutChoice::Flat
        );
        assert_eq!(branch_labels(&window)[0].0, "feature/agent-panel");

        window.invoke_branch_layout_choice_selected(SlintBranchLayoutChoice::Folders);
        assert_eq!(
            window.get_branch_layout_choice(),
            SlintBranchLayoutChoice::Folders
        );
        assert_eq!(
            last_saved(&writer, &store).map(|settings| settings.branch_layout),
            Some(BranchLayout::Folders)
        );
        let label = |text: &str, hidden| (text.to_owned(), hidden);
        assert_eq!(
            branch_labels(&window),
            [
                label("feature", false),
                label("agent-panel", true),
                label("fix", false),
                label("rebase-conflict", true),
                label("release", false),
                label("2.4", true),
                label("main", false),
            ]
        );
        let header = slint::Model::row_data(&window.get_sidebar().sections, 0).unwrap();
        assert_eq!(header.count, 4, "the header counts branches, not folders");
        assert_eq!(highlighted_sidebar_items(&window), ["main"]);
        settle(&window);

        // Opening a folder slides its rows open, moving the rows below.
        let main_y = |window: &MainWindow| {
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, MAIN_ROW)
                .next()
                .expect("main row")
                .absolute_position()
                .y
        };
        let closed = main_y(&window);
        click_at(&window, center_of(&window, "Folder fix, 1 branches"));
        assert!(!branch_labels(&window)[3].1, "rebase-conflict shown");
        advance(&window, 90);
        let halfway = main_y(&window);
        assert!(halfway > closed, "moving: {closed} → {halfway}");
        settle(&window);
        let open = main_y(&window);
        assert!((open - closed - 29.0).abs() < 0.5, "one row lower: {open}");
        assert!(halfway < open);

        // A branch in a folder is picked like any other.
        click_at(&window, center_of(&window, "rebase-conflict"));
        assert_eq!(highlighted_sidebar_items(&window), ["rebase-conflict"]);
        assert_eq!(selected_commits(&window), ["9f2b6d3"]);

        // Back to flat: full names again.
        window.invoke_branch_layout_choice_selected(SlintBranchLayoutChoice::Flat);
        assert_eq!(branch_labels(&window)[1].0, "fix/rebase-conflict");
    }

    #[test]
    fn startup_choice_is_shown_and_saved() {
        let (window, writer, store) = settings_window(UserSettings::default());
        assert_eq!(
            window.get_startup_choice(),
            SlintStartupChoice::WelcomeScreen
        );
        window.invoke_startup_choice_selected(SlintStartupChoice::LatestRepository);
        assert_eq!(
            window.get_startup_choice(),
            SlintStartupChoice::LatestRepository
        );
        assert_eq!(
            last_saved(&writer, &store).map(|settings| settings.startup),
            Some(StartupView::LatestRepository)
        );
    }

    // ── Author photos and storage ───────────────────────────────────────

    /// Cache directory stand-in: a fixed size, recording clears.
    #[derive(Default)]
    struct FakeAppCache {
        cleared: std::sync::Mutex<u32>,
    }

    impl cherry_git_application::AppCache for FakeAppCache {
        fn size(
            &self,
            _: cherry_git_application::CacheCategory,
        ) -> Result<u64, cherry_git_application::AppCacheError> {
            Ok(2048)
        }

        fn clear(
            &self,
            _: cherry_git_application::CacheCategory,
        ) -> Result<(), cherry_git_application::AppCacheError> {
            *self.cleared.lock().unwrap() += 1;
            Ok(())
        }

        fn clear_all(&self) -> Result<(), cherry_git_application::AppCacheError> {
            *self.cleared.lock().unwrap() += 1;
            Ok(())
        }
    }

    #[test]
    fn status_bar_size_switches_save_and_follow_the_repository() {
        use crate::repository_size_controller::tests::FakeDiskUsage;
        use crate::ui::SizeMetricState;

        let (window, writer, store) = settings_window(UserSettings::default());
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::clone(&writer));
        let controller = RepositoryController::new(ControllerParts {
            window: window.as_weak(),
            services: services(Arc::new(FixtureGit::default())),
            worker: Rc::new(RepositoryWorker::inline()),
            folder_picker: Rc::new(FakePicker::default()),
            spawn: immediate_spawner(),
            clock: Rc::new(|| SystemTime::UNIX_EPOCH),
            state: RepositoryState::default(),
            toolbar: wire_toolbar(&window, |_| {}),
            title_bar: Rc::clone(&ui_settings.title_bar),
            avatars: crate::repository_controller::tests::no_avatars(),
        });
        let disk = Arc::new(FakeDiskUsage::with_sizes(2048, 4096));
        let sizes = RepositorySizeController::new(
            window.as_weak(),
            LoadRepositorySize::new(Arc::clone(&disk) as _),
            Rc::new(RepositoryWorker::inline()),
            immediate_spawner(),
            shown_metrics(&UserSettings::default()),
        );
        wire_repository_sizes(&window, &ui_settings, &controller, &sizes);
        assert!(window.get_show_repository_size());
        assert!(window.get_show_directory_size());
        assert!(disk.calls().is_empty(), "nothing open yet");

        // Opening measures each size once.
        controller.open(fixture_snapshot().root);
        let root = fixture_snapshot().root.display().to_string();
        assert_eq!(
            window.get_status_repository_size().state,
            SizeMetricState::Known
        );
        assert_eq!(window.get_status_directory_size().size, "4.0");
        let opened = disk.calls().len();
        assert_eq!(
            disk.calls(),
            [format!("git {root}"), format!("directory {root}")]
        );
        // Selecting rows renders without measuring again.
        controller.select_row(0);
        assert_eq!(disk.calls().len(), opened);
        // A reload measures again, a while after the last measurement.
        controller.open(fixture_snapshot().root);
        assert_eq!(disk.calls().len(), opened);
        i_slint_backend_testing::mock_elapsed_time(
            crate::repository_size_controller::RELOAD_INTERVAL
                + std::time::Duration::from_millis(1),
        );
        assert!(disk.calls().len() > opened);

        // Off: hidden and saved.
        window.set_show_directory_size(false);
        window.invoke_show_directory_size_toggled(false);
        assert_eq!(
            window.get_status_directory_size().state,
            SizeMetricState::Hidden
        );
        assert!(!ui_settings.settings.borrow().status_directory_size);
        window.set_show_repository_size(false);
        window.invoke_show_repository_size_toggled(false);
        assert_eq!(
            window.get_status_repository_size().state,
            SizeMetricState::Hidden
        );
        let measured = disk.calls().len();
        controller.open(fixture_snapshot().root);
        assert_eq!(
            disk.calls().len(),
            measured,
            "hidden sizes are not measured"
        );

        // On again: measured at once.
        window.set_show_repository_size(true);
        window.invoke_show_repository_size_toggled(true);
        assert_eq!(disk.calls().last(), Some(&format!("git {root}")));
        assert_eq!(window.get_status_repository_size().size, "2.0");

        let saved = last_saved(&writer, &store).unwrap();
        assert!(saved.status_repository_size);
        assert!(!saved.status_directory_size);
    }

    #[test]
    fn auto_stage_switch_saves_the_choice_and_tells_the_listeners() {
        let (window, writer, store) = settings_window(UserSettings::default());
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::clone(&writer));
        let heard = Rc::new(Cell::new(None));
        let listener = Rc::clone(&heard);
        ui_settings
            .changed
            .borrow_mut()
            .push(Box::new(move |settings| {
                listener.set(Some(settings.auto_stage))
            }));
        wire_auto_stage(&window, &ui_settings);
        assert!(!window.get_auto_stage());

        window.set_auto_stage(true);
        window.invoke_auto_stage_toggled(true);
        assert!(ui_settings.settings.borrow().auto_stage);
        assert!(window.get_auto_stage());
        assert_eq!(heard.get(), Some(true));
        assert_eq!(
            last_saved(&writer, &store).map(|settings| settings.auto_stage),
            Some(true)
        );
    }

    /// A repository controller for the switch tests (no repository open).
    fn switch_controller(
        window: &MainWindow,
        ui_settings: &UiSettings,
    ) -> Rc<RepositoryController> {
        RepositoryController::new(ControllerParts {
            window: window.as_weak(),
            services: services(Arc::new(FixtureGit::default())),
            worker: Rc::new(RepositoryWorker::inline()),
            folder_picker: Rc::new(FakePicker::default()),
            spawn: immediate_spawner(),
            clock: Rc::new(|| SystemTime::UNIX_EPOCH),
            state: RepositoryState::default(),
            toolbar: wire_toolbar(window, |_| {}),
            title_bar: Rc::clone(&ui_settings.title_bar),
            avatars: no_avatars(),
        })
    }

    #[test]
    fn dashboard_switch_saves_the_choice_and_leaves_the_dashboard() {
        let (window, writer, store) = settings_window(UserSettings::default());
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::clone(&writer));
        let controller = switch_controller(&window, &ui_settings);
        let views = Rc::clone(&controller);
        window
            .global::<ChangesBridge>()
            .on_view_selected(move |view| {
                views.set_active_view(crate::bindings::active_view_from_slint(view));
            });
        wire_show_dashboard(&window, &ui_settings, &controller);
        assert!(window.get_show_dashboard());
        assert!(controller.dashboard_offered());

        controller.set_active_view(crate::view_models::WorkspaceKind::Dashboard);
        window.set_show_dashboard(false);
        window.invoke_show_dashboard_toggled(false);
        assert!(!ui_settings.settings.borrow().show_dashboard);
        assert!(!window.get_show_dashboard());
        assert!(!controller.dashboard_offered());
        assert_eq!(
            controller.active_view(),
            crate::view_models::WorkspaceKind::History
        );
        assert_eq!(
            last_saved(&writer, &store).map(|settings| settings.show_dashboard),
            Some(false)
        );

        controller.set_active_view(crate::view_models::WorkspaceKind::Changes);
        window.invoke_show_dashboard_toggled(true);
        assert!(controller.dashboard_offered());
        assert_eq!(
            controller.active_view(),
            crate::view_models::WorkspaceKind::Changes
        );
    }

    #[test]
    fn files_switch_saves_the_choice_and_closes_the_open_tree() {
        let (window, writer, store) = settings_window(UserSettings::default());
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::clone(&writer));
        let controller = switch_controller(&window, &ui_settings);
        let hidden = Rc::new(Cell::new(0));
        let count = Rc::clone(&hidden);
        wire_show_files(&window, &ui_settings, &controller, move || {
            count.set(count.get() + 1);
        });
        assert!(window.get_show_files());

        // The tree is not shown: nothing to close.
        window.invoke_show_files_toggled(false);
        assert_eq!(hidden.get(), 0);
        assert!(!ui_settings.settings.borrow().show_files);
        assert_eq!(
            last_saved(&writer, &store).map(|settings| settings.show_files),
            Some(false)
        );

        window.invoke_show_files_toggled(true);
        assert!(ui_settings.settings.borrow().show_files);
        window.global::<FileExplorerBridge>().set_shown(true);
        window.invoke_show_files_toggled(false);
        assert_eq!(hidden.get(), 1);
        assert!(!window.get_show_files());
    }

    #[test]
    fn readme_switch_saves_the_choice() {
        use crate::repository_controller::tests::NoFiles;

        let (window, writer, store) = settings_window(UserSettings::default());
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::clone(&writer));
        let controller = RepositoryController::new(ControllerParts {
            window: window.as_weak(),
            services: services(Arc::new(FixtureGit::default())),
            worker: Rc::new(RepositoryWorker::inline()),
            folder_picker: Rc::new(FakePicker::default()),
            spawn: immediate_spawner(),
            clock: Rc::new(|| SystemTime::UNIX_EPOCH),
            state: RepositoryState::default(),
            toolbar: wire_toolbar(&window, |_| {}),
            title_bar: Rc::clone(&ui_settings.title_bar),
            avatars: no_avatars(),
        });
        let files: Arc<dyn cherry_git_application::RepositoryFiles> = Arc::new(NoFiles);
        let readme = ReadmeController::new(ReadmeParts {
            window: window.as_weak(),
            services: ReadmeServices {
                find: cherry_git_application::FindReadme::new(Arc::clone(&files)),
                load: cherry_git_application::LoadReadme::new(files),
                open_link: cherry_git_application::OpenLink::new(Arc::new(NoBrowser)),
            },
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
            repository: Rc::clone(&controller),
            toasts: ToastController::new(&window),
            enabled: true,
        });
        wire_show_readme(&window, &ui_settings, &readme);
        assert!(window.get_show_readme());

        window.set_show_readme(false);
        window.invoke_show_readme_toggled(false);
        assert!(!ui_settings.settings.borrow().show_readme);
        assert!(!window.get_show_readme());
        assert_eq!(
            last_saved(&writer, &store).map(|settings| settings.show_readme),
            Some(false)
        );
    }

    /// A browser that is never started.
    struct NoBrowser;

    impl cherry_git_application::UrlOpener for NoBrowser {
        fn open(&self, _: &str) -> Result<(), cherry_git_application::UrlOpenError> {
            Ok(())
        }
    }

    #[test]
    fn author_photos_switch_and_storage_section_work_together() {
        use crate::avatar_loader::tests::{gravatar_with, loader};
        use crate::presenters::fixtures::{FIXTURE_HISTORY, fixture_email};

        let (window, writer, store) = settings_window(UserSettings::default());
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::clone(&writer));
        let author = FIXTURE_HISTORY[FIXTURE_SELECTED_ROW].author;
        let gravatar = gravatar_with(&[fixture_email(author).as_str()]);
        let avatars = loader(&gravatar, immediate_spawner(), true);
        let controller = RepositoryController::new(ControllerParts {
            window: window.as_weak(),
            services: services(Arc::new(FixtureGit::default())),
            worker: Rc::new(RepositoryWorker::inline()),
            folder_picker: Rc::new(FakePicker::default()),
            spawn: immediate_spawner(),
            clock: Rc::new(|| SystemTime::UNIX_EPOCH),
            state: RepositoryState::default(),
            toolbar: wire_toolbar(&window, |_| {}),
            title_bar: Rc::clone(&ui_settings.title_bar),
            avatars: Rc::clone(&avatars),
        });
        wire_repository(&window, &controller);
        wire_author_photos(&window, &ui_settings, &controller, &avatars);
        let cache = Arc::new(FakeAppCache::default());
        wire_storage(
            &window,
            &ui_settings,
            StorageParts {
                services: StorageServices {
                    load_cache_usage: cherry_git_application::LoadCacheUsage::new(
                        Arc::clone(&cache) as _,
                    ),
                    clear_cache: cherry_git_application::ClearCache::new(Arc::clone(&cache) as _),
                },
                worker: Rc::new(RepositoryWorker::inline()),
                spawn: immediate_spawner(),
                controller: Rc::clone(&controller),
                avatars: Rc::clone(&avatars),
            },
        );
        controller.open(fixture_snapshot().root);
        controller.select_row(FIXTURE_SELECTED_ROW);
        assert!(window.get_author_photos());
        assert!(window.get_commit_detail().has_photo);
        let lookups = || gravatar.looked_up.lock().unwrap().len();
        let first_lookups = lookups();

        // Off: initials only, saved.
        window.set_author_photos(false);
        window.invoke_author_photos_toggled(false);
        assert!(!window.get_commit_detail().has_photo);
        assert!(!ui_settings.settings.borrow().author_photos);
        // Toggling to the same state again changes nothing.
        window.invoke_author_photos_toggled(false);

        // On: looked up again.
        window.set_author_photos(true);
        window.invoke_author_photos_toggled(true);
        assert!(window.get_commit_detail().has_photo);
        assert_eq!(lookups(), 2 * first_lookups);

        // Opening the dialog measures the cache.
        window.invoke_settings_requested();
        assert!(!window.get_storage_loading());
        let usage = slint::Model::row_data(&window.get_cache_usage(), 0).unwrap();
        assert_eq!(usage.size, "2.0");

        // Clearing forgets the photos and looks them up again.
        window.invoke_clear_cache_requested(crate::ui::CacheKind::AuthorPhotos);
        window.invoke_clear_all_caches_requested();
        assert_eq!(*cache.cleared.lock().unwrap(), 2);
        assert_eq!(lookups(), 4 * first_lookups);
        assert!(window.get_commit_detail().has_photo);

        // Queued saves are coalesced; the latest choice is the one kept.
        assert_eq!(
            last_saved(&writer, &store).map(|settings| settings.author_photos),
            Some(true)
        );
    }

    // ── Resizable panes ─────────────────────────────────────────────────

    /// Drags the splitter labelled `label` by (`dx`, `dy`), moving the
    /// pointer in two halves so the divider follows it mid-drag.
    fn drag_splitter(window: &MainWindow, label: &str, dx: f32, dy: f32) {
        use slint::platform::{PointerEventButton, WindowEvent};
        let start = center_of(window, label);
        let slint_window = window.window();
        slint_window.dispatch_event(WindowEvent::PointerMoved { position: start });
        slint_window.dispatch_event(WindowEvent::PointerPressed {
            position: start,
            button: PointerEventButton::Left,
        });
        let halfway = slint::LogicalPosition::new(start.x + dx / 2.0, start.y + dy / 2.0);
        slint_window.dispatch_event(WindowEvent::PointerMoved { position: halfway });
        let end = slint::LogicalPosition::new(start.x + dx, start.y + dy);
        slint_window.dispatch_event(WindowEvent::PointerMoved { position: end });
        slint_window.dispatch_event(WindowEvent::PointerReleased {
            position: end,
            button: PointerEventButton::Left,
        });
    }

    fn splitter(window: &MainWindow, label: &str) -> i_slint_backend_testing::ElementHandle {
        find(window, label).unwrap_or_else(|| panic!("no splitter labelled {label:?}"))
    }

    /// Body height between the toolbar and the status bar.
    const BODY_HEIGHT: f32 = BODY_BOTTOM - BODY_TOP;

    #[test]
    fn splitters_are_accessible_sliders_with_pane_size() {
        let window = shown_window(FRAMELESS);
        let sidebar = splitter(&window, "Resize sidebar");
        assert_eq!(
            sidebar.accessible_role(),
            Some(i_slint_backend_testing::AccessibleRole::Slider)
        );
        assert_eq!(sidebar.accessible_value().as_deref(), Some("244"));
        assert_eq!(sidebar.accessible_value_minimum(), Some(180.0));
        assert_eq!(sidebar.accessible_value_maximum(), Some(420.0));
        assert_eq!(sidebar.accessible_value_step(), Some(16.0));

        let inspector = splitter(&window, "Resize inspector");
        assert_eq!(inspector.accessible_value().as_deref(), Some("430"));
        // The history keeps 320px next to the 244px sidebar.
        assert_eq!(
            inspector.accessible_value_maximum(),
            Some(1240.0 - 244.0 - 320.0)
        );

        let terminal = splitter(&window, "Resize terminal panel");
        assert_eq!(terminal.accessible_value().as_deref(), Some("220"));
        assert_eq!(
            terminal.accessible_value_maximum(),
            Some(BODY_HEIGHT - 140.0)
        );
    }

    #[test]
    fn splitters_sit_on_pane_borders() {
        let window = shown_window(FRAMELESS);
        let (x, y, width, height) = bounds(&window, "Resize sidebar");
        assert_eq!((x + width / 2.0, y, height), (244.0, BODY_TOP, BODY_HEIGHT));
        let (x, _, width, _) = bounds(&window, "Resize inspector");
        assert_eq!(x + width / 2.0, 1240.0 - 430.0);
        let (_, y, _, height) = bounds(&window, "Resize terminal panel");
        assert_eq!(y + height / 2.0, bounds(&window, "Terminal panel").1);
    }

    #[test]
    fn dragging_sidebar_splitter_resizes_sidebar_and_history() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize sidebar", 60.0, 0.0);
        assert_eq!(bounds(&window, "Sidebar").2, 304.0);
        let (history_x, _, history_width, _) = bounds(&window, "Commit history");
        assert_eq!(history_x, 304.0);
        assert_eq!(history_x + history_width, 1240.0 - 430.0);
        assert_eq!(bounds(&window, "Inspector").2, 430.0);
    }

    #[test]
    fn sidebar_splitter_clamps_to_limits() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize sidebar", -500.0, 0.0);
        assert_eq!(bounds(&window, "Sidebar").2, 180.0);
        drag_splitter(&window, "Resize sidebar", 1000.0, 0.0);
        assert_eq!(bounds(&window, "Sidebar").2, 420.0);
    }

    #[test]
    fn double_clicking_sidebar_splitter_restores_automatic_width() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize sidebar", 60.0, 0.0);
        double_click_at(&window, center_of(&window, "Resize sidebar"));
        assert_eq!(bounds(&window, "Sidebar").2, 244.0);
        // Automatic again: follows the compact rule when the window narrows.
        resize(&window, 900.0);
        assert_eq!(bounds(&window, "Sidebar").2, 208.0);
    }

    #[test]
    fn dragging_inspector_splitter_left_widens_inspector() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize inspector", -100.0, 0.0);
        let (inspector_x, _, inspector_width, _) = bounds(&window, "Inspector");
        assert_eq!(inspector_width, 530.0);
        assert_eq!(inspector_x + inspector_width, 1240.0);
        let (history_x, _, history_width, _) = bounds(&window, "Commit history");
        assert_eq!(history_x + history_width, inspector_x);
    }

    #[test]
    fn inspector_splitter_keeps_history_minimum_width() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize inspector", -1000.0, 0.0);
        assert_eq!(bounds(&window, "Inspector").2, 1240.0 - 244.0 - 320.0);
        assert_eq!(bounds(&window, "Commit history").2, 320.0);
        drag_splitter(&window, "Resize inspector", 1000.0, 0.0);
        assert_eq!(bounds(&window, "Inspector").2, 320.0);
    }

    #[test]
    fn inspector_splitter_grows_past_default_cap_in_wide_window() {
        let window = shown_window(FRAMELESS);
        resize(&window, 2000.0);
        drag_splitter(&window, "Resize inspector", -2000.0, 0.0);
        assert_eq!(bounds(&window, "Inspector").2, 2000.0 - 244.0 - 320.0);
        assert_eq!(bounds(&window, "Commit history").2, 320.0);
    }

    #[test]
    fn resized_panes_shrink_with_window_to_keep_history() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize inspector", -1000.0, 0.0);
        resize(&window, 900.0);
        assert_eq!(bounds(&window, "Sidebar").2, 208.0);
        assert_eq!(bounds(&window, "Inspector").2, 900.0 - 208.0 - 320.0);
        assert_eq!(bounds(&window, "Commit history").2, 320.0);
    }

    #[test]
    fn accessible_increment_grows_pane_and_decrement_shrinks_it() {
        let window = shown_window(FRAMELESS);
        splitter(&window, "Resize sidebar").invoke_accessible_increment_action();
        assert_eq!(bounds(&window, "Sidebar").2, 244.0 + 16.0);
        splitter(&window, "Resize inspector").invoke_accessible_increment_action();
        assert_eq!(bounds(&window, "Inspector").2, 430.0 + 16.0);
        splitter(&window, "Resize terminal panel").invoke_accessible_decrement_action();
        assert_eq!(bounds(&window, "Terminal panel").3, 220.0 - 16.0);
    }

    #[test]
    fn dragging_terminal_splitter_resizes_bottom_panel() {
        let window = shown_window(FRAMELESS);
        let history_height = bounds(&window, "Commit history").3;
        drag_splitter(&window, "Resize terminal panel", 0.0, -80.0);
        let (_, terminal_y, _, terminal_height) = bounds(&window, "Terminal panel");
        assert_eq!(terminal_height, 300.0);
        assert_eq!(terminal_y + terminal_height, BODY_BOTTOM);
        assert_eq!(bounds(&window, "Commit history").3, history_height - 80.0);
    }

    #[test]
    fn terminal_splitter_clamps_and_keeps_history_minimum_height() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize terminal panel", 0.0, 1000.0);
        assert_eq!(bounds(&window, "Terminal panel").3, 100.0);
        drag_splitter(&window, "Resize terminal panel", 0.0, -1000.0);
        assert_eq!(bounds(&window, "Terminal panel").3, BODY_HEIGHT - 140.0);
        assert_eq!(bounds(&window, "Commit history").3, 140.0);
    }

    #[test]
    fn terminal_height_survives_closing_and_reopening() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize terminal panel", 0.0, -80.0);
        window.invoke_toggle_terminal_requested();
        assert!(find(&window, "Resize terminal panel").is_none());
        settle(&window);
        window.invoke_toggle_terminal_requested();
        settle(&window);
        assert_eq!(bounds(&window, "Terminal panel").3, 300.0);
    }

    #[test]
    fn double_clicking_terminal_splitter_restores_default_height() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize terminal panel", 0.0, -80.0);
        double_click_at(&window, center_of(&window, "Resize terminal panel"));
        assert_eq!(bounds(&window, "Terminal panel").3, 220.0);
    }

    /// A window like [`shown_window`] started with `settings`, with the
    /// writer and store its settings are saved through.
    fn shown_window_with(
        settings: UserSettings,
    ) -> (
        MainWindow,
        Rc<SettingsWriter>,
        std::sync::Arc<RecordingStore>,
    ) {
        let (window, writer, store) = settings_window(settings);
        window.invoke_toggle_terminal_requested();
        window.invoke_toggle_agent_requested();
        settle(&window);
        (window, writer, store)
    }

    #[test]
    fn saved_panel_sizes_are_restored_at_startup() {
        let sizes = cherry_git_domain::PanelSizes {
            sidebar_width: Some(300),
            inspector_width: Some(500),
            bottom_panel_height: Some(260),
            changes_list_width: None,
            stacked_agent_share: None,
        };
        let (window, _, _) = shown_window_with(UserSettings::default().with_panel_sizes(sizes));
        assert_eq!(bounds(&window, "Sidebar").2, 300.0);
        assert_eq!(bounds(&window, "Inspector").2, 500.0);
        assert_eq!(bounds(&window, "Terminal panel").3, 260.0);
    }

    #[test]
    fn saved_panel_sizes_still_fit_a_smaller_window() {
        let sizes = cherry_git_domain::PanelSizes {
            sidebar_width: Some(400),
            inspector_width: Some(900),
            ..cherry_git_domain::PanelSizes::default()
        };
        let (window, _, _) = shown_window_with(UserSettings::default().with_panel_sizes(sizes));
        assert_eq!(bounds(&window, "Sidebar").2, 400.0);
        assert_eq!(bounds(&window, "Inspector").2, 1240.0 - 400.0 - 320.0);
        assert_eq!(bounds(&window, "Commit history").2, 320.0);
    }

    #[test]
    fn ending_a_resize_saves_the_panel_sizes() {
        let (window, writer, store) = shown_window_with(UserSettings::default());
        drag_splitter(&window, "Resize sidebar", 60.0, 0.0);
        drag_splitter(&window, "Resize terminal panel", 0.0, -80.0);
        splitter(&window, "Resize inspector").invoke_accessible_increment_action();
        let saved = last_saved(&writer, &store).expect("panel sizes saved");
        assert_eq!(
            saved.panel_sizes,
            cherry_git_domain::PanelSizes {
                sidebar_width: Some(304),
                inspector_width: Some(430 + 16),
                bottom_panel_height: Some(300),
                changes_list_width: None,
                stacked_agent_share: None,
            }
        );
    }

    #[test]
    fn resetting_a_panel_saves_its_automatic_size() {
        let sizes = cherry_git_domain::PanelSizes {
            sidebar_width: Some(300),
            bottom_panel_height: Some(260),
            ..cherry_git_domain::PanelSizes::default()
        };
        let (window, writer, store) =
            shown_window_with(UserSettings::default().with_panel_sizes(sizes));
        double_click_at(&window, center_of(&window, "Resize sidebar"));
        assert_eq!(bounds(&window, "Sidebar").2, 244.0);
        let saved = last_saved(&writer, &store).expect("panel sizes saved");
        assert_eq!(
            saved.panel_sizes,
            cherry_git_domain::PanelSizes {
                bottom_panel_height: Some(260),
                ..cherry_git_domain::PanelSizes::default()
            }
        );
    }

    #[test]
    fn unchanged_panel_sizes_are_not_saved_again() {
        let (window, writer, store) = shown_window_with(UserSettings::default());
        // Pressing and releasing without moving ends a resize with no change.
        drag_splitter(&window, "Resize sidebar", 0.0, 0.0);
        assert_eq!(last_saved(&writer, &store), None);
    }

    #[test]
    fn changes_file_list_width_survives_reopening_and_is_saved() {
        use crate::ui::ActiveView;
        let (window, writer, store) = shown_window_with(UserSettings::default());
        let bridge = window.global::<ChangesBridge>();
        bridge.set_active_view(ActiveView::Changes);
        settle(&window);
        let default = splitter(&window, "Resize file list")
            .accessible_value()
            .and_then(|value| value.parse::<f32>().ok())
            .expect("file list width");
        drag_splitter(&window, "Resize file list", 40.0, 0.0);
        bridge.set_active_view(ActiveView::History);
        settle(&window);
        assert!(find(&window, "Resize file list").is_none());
        bridge.set_active_view(ActiveView::Changes);
        settle(&window);
        let width = default + 40.0;
        assert_eq!(
            splitter(&window, "Resize file list")
                .accessible_value()
                .as_deref(),
            Some(format!("{width}").as_str())
        );
        let saved = last_saved(&writer, &store).expect("panel sizes saved");
        assert_eq!(saved.panel_sizes.changes_list_width, Some(width as u32));
    }

    // ── Resizable history columns ───────────────────────────────────────
    //
    // At the default window size the history spans 244..810 (566px): 12px
    // side padding, Graph 84, Description 160, Author 136, Date 92, Commit
    // 70. The Description column keeps at least 120px.

    /// Left edge and width of the history column header `header`.
    fn column(window: &MainWindow, header: &str) -> (f32, f32) {
        let (x, _, width, _) = bounds(window, header);
        (x, width)
    }

    #[test]
    fn column_splitters_sit_on_header_column_borders() {
        let window = shown_window(FRAMELESS);
        let borders = [
            ("Resize Graph column", 244.0 + 12.0 + 84.0),
            ("Resize Author column", column(&window, "AUTHOR").0),
            ("Resize Date column", column(&window, "DATE").0),
            ("Resize Commit column", column(&window, "COMMIT").0),
        ];
        for (label, border) in borders {
            let (x, y, width, height) = bounds(&window, label);
            assert_eq!(x + width / 2.0, border, "{label:?}");
            assert_eq!((y, height), (BODY_TOP, 30.0), "{label:?}");
        }
        assert_eq!(column(&window, "COMMIT").0, 810.0 - 12.0 - 70.0);
    }

    #[test]
    fn column_splitters_are_accessible_sliders_with_column_width() {
        let window = shown_window(FRAMELESS);
        let graph = splitter(&window, "Resize Graph column");
        assert_eq!(
            graph.accessible_role(),
            Some(i_slint_backend_testing::AccessibleRole::Slider)
        );
        assert_eq!(graph.accessible_value().as_deref(), Some("84"));
        assert_eq!(graph.accessible_value_minimum(), Some(40.0));
        // Description can give up 160 - 120 = 40px.
        assert_eq!(graph.accessible_value_maximum(), Some(84.0 + 40.0));
    }

    #[test]
    fn dragging_graph_splitter_widens_graph_and_narrows_description() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize Graph column", 30.0, 0.0);
        assert_eq!(column(&window, "GRAPH").1, 114.0);
        assert_eq!(column(&window, "DESCRIPTION"), (370.0, 130.0));
        assert_eq!(column(&window, "AUTHOR").0, 500.0);
    }

    #[test]
    fn dragging_author_splitter_left_widens_author() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize Author column", -30.0, 0.0);
        assert_eq!(column(&window, "AUTHOR"), (470.0, 166.0));
        assert_eq!(column(&window, "DESCRIPTION").1, 130.0);
        assert_eq!(column(&window, "DATE"), (636.0, 92.0));
    }

    #[test]
    fn dragging_commit_splitter_right_narrows_commit() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize Commit column", 20.0, 0.0);
        assert_eq!(column(&window, "COMMIT"), (748.0, 50.0));
        assert_eq!(column(&window, "DATE").0, 656.0);
        assert_eq!(column(&window, "DESCRIPTION").1, 180.0);
    }

    #[test]
    fn column_splitters_clamp_and_keep_description_minimum_width() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize Date column", -1000.0, 0.0);
        assert_eq!(column(&window, "DATE").1, 92.0 + 40.0);
        assert_eq!(column(&window, "DESCRIPTION").1, 120.0);
        drag_splitter(&window, "Resize Graph column", -1000.0, 0.0);
        assert_eq!(column(&window, "GRAPH").1, 40.0);
        drag_splitter(&window, "Resize Commit column", 1000.0, 0.0);
        assert_eq!(column(&window, "COMMIT").1, 48.0);
    }

    #[test]
    fn double_clicking_column_splitter_restores_default_width() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize Date column", -30.0, 0.0);
        assert_eq!(column(&window, "DATE").1, 122.0);
        double_click_at(&window, center_of(&window, "Resize Date column"));
        assert_eq!(column(&window, "DATE").1, 92.0);
    }

    #[test]
    fn narrower_history_gives_back_widened_column_width() {
        let window = shown_window(FRAMELESS);
        // Narrowest inspector: the history is 676px, Description 270px.
        drag_splitter(&window, "Resize inspector", 1000.0, 0.0);
        drag_splitter(&window, "Resize Graph column", 100.0, 0.0);
        assert_eq!(column(&window, "GRAPH").1, 184.0);
        // Back to 566px: only 40px of the extra 100px fits.
        drag_splitter(&window, "Resize inspector", -110.0, 0.0);
        assert_eq!(column(&window, "GRAPH").1, 124.0);
        assert_eq!(column(&window, "DESCRIPTION").1, 120.0);
        // The dragged width returns when there is room again.
        drag_splitter(&window, "Resize inspector", 110.0, 0.0);
        assert_eq!(column(&window, "GRAPH").1, 184.0);
    }

    #[test]
    fn resizing_columns_does_not_hide_author_or_date() {
        let window = shown_window(FRAMELESS);
        drag_splitter(&window, "Resize Graph column", 1000.0, 0.0);
        assert!(find(&window, "AUTHOR").is_some());
        assert!(find(&window, "DATE").is_some());
        // Hidden columns have no splitter.
        resize(&window, 900.0);
        assert!(find(&window, "Resize Author column").is_none());
        assert!(find(&window, "Resize Date column").is_none());
        assert!(find(&window, "Resize Graph column").is_some());
    }

    /// Right-clicks the history column header named `header`.
    fn right_click_header(window: &MainWindow, header: &str) {
        use slint::platform::{PointerEventButton, WindowEvent};
        let position = center_of(window, header);
        let slint_window = window.window();
        slint_window.dispatch_event(WindowEvent::PointerMoved { position });
        slint_window.dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Right,
        });
        slint_window.dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Right,
        });
    }

    /// Opens the header's context menu and chooses the column `item` with
    /// the keyboard.
    fn toggle_column(window: &MainWindow, item: &str) {
        // Keyboard navigation skips the divider before Driver View.
        let items = [
            "Branch / Tag",
            "Graph",
            "Description",
            "Author",
            "Date",
            "Commit",
            "Driver View",
        ];
        let index = items.iter().position(|name| *name == item).unwrap();
        right_click_header(window, "DESCRIPTION");
        for _ in 0..=index {
            press_key(window, slint::platform::Key::DownArrow);
        }
        press_key(window, slint::platform::Key::Return);
        settle(window);
    }

    #[test]
    fn right_clicking_the_header_lists_the_column_names() {
        let window = shown_window(FRAMELESS);
        assert!(find(&window, "Author").is_none(), "menu closed at first");
        right_click_header(&window, "DATE");
        for item in [
            "Branch / Tag",
            "Graph",
            "Description",
            "Author",
            "Date",
            "Commit",
            "Driver View",
        ] {
            assert!(find(&window, item).is_some(), "{item:?} in the menu");
        }
    }

    #[test]
    fn choosing_a_column_in_the_header_menu_hides_and_shows_it() {
        let window = shown_window(FRAMELESS);
        toggle_column(&window, "Author");
        assert!(find(&window, "AUTHOR").is_none(), "header hidden");
        assert!(find(&window, "Resize Author column").is_none());
        // Description takes the Author column's 136px.
        assert_eq!(column(&window, "DESCRIPTION").1, 160.0 + 136.0);
        assert_eq!(column(&window, "DATE").0, 810.0 - 12.0 - 70.0 - 92.0);

        toggle_column(&window, "Author");
        assert_eq!(column(&window, "AUTHOR"), (500.0, 136.0));
        assert_eq!(column(&window, "DESCRIPTION").1, 160.0);
    }

    #[test]
    fn hiding_graph_and_commit_columns_widens_description() {
        let window = shown_window(FRAMELESS);
        toggle_column(&window, "Graph");
        toggle_column(&window, "Commit");
        assert!(find(&window, "GRAPH").is_none());
        assert!(find(&window, "COMMIT").is_none());
        assert!(find(&window, "Resize Graph column").is_none());
        assert!(find(&window, "Resize Commit column").is_none());
        assert_eq!(column(&window, "DESCRIPTION"), (256.0, 160.0 + 84.0 + 70.0));
        assert_eq!(column(&window, "DATE").0, 810.0 - 12.0 - 92.0);
    }

    #[test]
    fn branch_tag_column_is_hidden_until_chosen_first_in_the_header_menu() {
        let window = shown_window(FRAMELESS);
        assert!(find(&window, "BRANCH / TAG").is_none(), "hidden by default");
        assert!(find(&window, "Resize Branch / Tag column").is_none());

        toggle_column(&window, "Branch / Tag");
        // Before the graph, which moves over by the column's 120px.
        assert_eq!(column(&window, "BRANCH / TAG"), (256.0, 120.0));
        assert_eq!(column(&window, "GRAPH"), (376.0, 84.0));
        assert_eq!(
            center_of(&window, "Resize Branch / Tag column").x,
            256.0 + 120.0
        );
        assert_eq!(
            center_of(&window, "Resize Graph column").x,
            256.0 + 120.0 + 84.0
        );
        // Too narrow for Author and Date next to it: Description keeps
        // more than its minimum.
        assert!(find(&window, "AUTHOR").is_none());
        assert!(find(&window, "DATE").is_none());
        assert_eq!(
            column(&window, "DESCRIPTION").1,
            566.0 - 24.0 - 120.0 - 84.0 - 70.0
        );

        toggle_column(&window, "Branch / Tag");
        assert!(find(&window, "BRANCH / TAG").is_none());
        assert_eq!(column(&window, "GRAPH"), (256.0, 84.0));
        assert_eq!(column(&window, "DESCRIPTION").1, 160.0);
    }

    #[test]
    fn branch_tag_column_labels_the_rows_that_start_a_branch_run() {
        let window = shown_window(FRAMELESS);
        assert!(find(&window, "Branch or tag: main, origin/main").is_none());
        toggle_column(&window, "Branch / Tag");
        assert!(find(&window, "Branch or tag: main, origin/main").is_some());
    }

    #[test]
    fn branch_tag_column_resizes_and_restores_its_default_width() {
        let window = shown_window(FRAMELESS);
        toggle_column(&window, "Branch / Tag");
        drag_splitter(&window, "Resize Branch / Tag column", -1000.0, 0.0);
        assert_eq!(column(&window, "BRANCH / TAG").1, 60.0);
        double_click_at(&window, center_of(&window, "Resize Branch / Tag column"));
        assert_eq!(column(&window, "BRANCH / TAG").1, 120.0);
    }

    /// Driver View avatar nodes drawn in the history graph now.
    fn driver_avatars(window: &MainWindow) -> Vec<i_slint_backend_testing::ElementHandle> {
        i_slint_backend_testing::ElementHandle::find_by_element_id(
            window,
            "CommitGraphCell::avatar-node",
        )
        .collect()
    }

    #[test]
    fn driver_view_is_off_by_default_and_toggles_author_avatars_in_the_graph() {
        let window = shown_window(FRAMELESS);
        assert!(driver_avatars(&window).is_empty(), "off by default");

        toggle_column(&window, "Driver View");
        let avatars = driver_avatars(&window);
        assert!(!avatars.is_empty(), "commit nodes show avatars");
        // 22px circle, edged by a lane-colored ring, centered on its lane's
        // node: 12px into the Graph column, then every 14px.
        let graph_x = column(&window, "GRAPH").0;
        for node in &avatars {
            let size = node.size();
            assert_eq!((size.width, size.height), (22.0, 22.0));
            let center = node.absolute_position().x + size.width / 2.0 - graph_x;
            assert_eq!((center - 12.0) % 14.0, 0.0, "on a lane, got {center}");
            // The avatar fills the whole circle (regression: it stretched
            // to another size and was not round).
            let avatar = node
                .query_descendants()
                .match_inherits("Avatar")
                .find_first()
                .expect("avatar in the node");
            assert_eq!(avatar.size(), size);
            assert_eq!(avatar.absolute_position(), node.absolute_position());
        }

        toggle_column(&window, "Driver View");
        assert!(driver_avatars(&window).is_empty(), "removed once faded out");
    }

    #[test]
    fn driver_view_leaves_the_uncommitted_changes_node_a_dot() {
        let window = shown_window(FRAMELESS);
        let commits = slint::Model::iter(&window.get_commits())
            .filter(|row| !row.working_tree)
            .count();
        toggle_column(&window, "Driver View");
        // Rows are virtualized: at most every commit row has an avatar.
        let avatars = driver_avatars(&window).len();
        assert!(avatars > 0 && avatars <= commits);
    }

    #[test]
    fn description_column_cannot_be_hidden() {
        let window = shown_window(FRAMELESS);
        toggle_column(&window, "Description");
        assert_eq!(column(&window, "DESCRIPTION").1, 160.0);
    }

    #[test]
    fn hebrew_mirrors_column_splitters() {
        let window = shown_window(FRAMELESS);
        window.invoke_language_choice_selected(SlintLanguageChoice::Hebrew);
        // Mirrored: the inspector is on the left (0..430) and the history's
        // Graph column ends 12 + 84px from its right edge.
        let label = "שינוי גודל עמודת הגרף";
        assert_eq!(center_of(&window, label).x, 430.0 + 566.0 - 12.0 - 84.0);
        // Dragging left widens the Graph column when mirrored.
        drag_splitter(&window, label, -30.0, 0.0);
        assert_eq!(
            splitter(&window, label).accessible_value().as_deref(),
            Some("114")
        );
    }

    #[test]
    fn floating_agent_stays_above_resized_terminal() {
        let window = shown_window(FRAMELESS);
        window.invoke_layout_selected(SlintLayoutMode::Floating);
        drag_splitter(&window, "Resize terminal panel", 0.0, -80.0);
        let terminal_top = bounds(&window, "Terminal panel").1;
        let (_, agent_y, _, agent_height) = bounds(&window, "Agent panel");
        assert!((agent_y + agent_height - (terminal_top - 16.0)).abs() <= 0.5);
    }

    #[test]
    fn agent_splitter_exists_only_in_stacked_layout() {
        let window = shown_window(FRAMELESS);
        assert!(find(&window, "Resize agent panel").is_none(), "tabs layout");
        window.invoke_layout_selected(SlintLayoutMode::Floating);
        assert!(find(&window, "Resize agent panel").is_none(), "floating");
        window.invoke_layout_selected(SlintLayoutMode::Stacked);
        assert!(find(&window, "Resize agent panel").is_some(), "stacked");
        window.invoke_toggle_agent_requested();
        assert!(
            find(&window, "Resize agent panel").is_none(),
            "agent closed"
        );
    }

    #[test]
    fn dragging_agent_splitter_resizes_stacked_panes() {
        let window = shown_window(FRAMELESS);
        window.invoke_layout_selected(SlintLayoutMode::Stacked);
        let agent_height = bounds(&window, "Agent panel").3;
        drag_splitter(&window, "Resize agent panel", 0.0, -50.0);
        let (_, agent_y, _, new_agent_height) = bounds(&window, "Agent panel");
        assert!((new_agent_height - (agent_height + 50.0)).abs() <= 0.5);
        assert!((agent_y + new_agent_height - BODY_BOTTOM).abs() <= 0.5);
        let (_, detail_y, _, detail_height) = bounds(&window, "Commit details");
        assert!(agent_y >= detail_y + detail_height, "details stay above");

        double_click_at(&window, center_of(&window, "Resize agent panel"));
        assert!((bounds(&window, "Agent panel").3 - agent_height).abs() <= 0.5);
    }

    #[test]
    fn stacked_agent_share_survives_reopening_and_is_saved() {
        let (window, writer, store) = shown_window_with(UserSettings::default());
        window.invoke_layout_selected(SlintLayoutMode::Stacked);
        settle(&window);
        drag_splitter(&window, "Resize agent panel", 0.0, -50.0);
        let agent_height = bounds(&window, "Agent panel").3;
        window.invoke_toggle_agent_requested();
        settle(&window);
        assert!(find(&window, "Agent panel").is_none());
        window.invoke_toggle_agent_requested();
        settle(&window);
        assert!((bounds(&window, "Agent panel").3 - agent_height).abs() <= 0.5);
        let share = last_saved(&writer, &store)
            .and_then(|saved| saved.panel_sizes.stacked_agent_share)
            .expect("agent share saved");
        let inspector_height = bounds(&window, "Inspector").3;
        assert!((f32::from(share) / 1000.0 * inspector_height - agent_height).abs() <= 1.0);
    }

    #[test]
    fn agent_splitter_keeps_both_stacked_panes_visible() {
        let window = shown_window(FRAMELESS);
        window.invoke_layout_selected(SlintLayoutMode::Stacked);
        drag_splitter(&window, "Resize agent panel", 0.0, 1000.0);
        assert!((bounds(&window, "Agent panel").3 - 120.0).abs() <= 0.5);
        drag_splitter(&window, "Resize agent panel", 0.0, -1000.0);
        assert!(bounds(&window, "Commit details").3 >= 120.0 - 1.0 - 0.5);
    }

    // ── Settings dialog ─────────────────────────────────────────────────

    use crate::settings_writer::tests::RecordingStore;
    use crate::ui::{StartupChoice as SlintStartupChoice, ThemeChoice as SlintThemeChoice};

    /// A shown window wired to `settings`, with the store its saves go to.
    fn settings_window(
        settings: UserSettings,
    ) -> (
        MainWindow,
        Rc<SettingsWriter>,
        std::sync::Arc<RecordingStore>,
    ) {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, store) = recording_writer();
        let writer = Rc::new(writer);
        let ui_settings = wire_settings(&window, settings, Rc::clone(&writer));
        wire_fixture_repository(&window, &ui_settings);
        apply_window_frame(&window, FRAMELESS);
        window.show().unwrap();
        window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        (window, writer, store)
    }

    /// Settings saved so far, after flushing the writer.
    fn last_saved(writer: &SettingsWriter, store: &RecordingStore) -> Option<UserSettings> {
        writer.finish();
        store.saved.lock().unwrap().last().cloned()
    }

    /// Longer than any dialog present/dismiss animation.
    const DIALOG_ANIMATION_MS: u64 = 400;

    /// Opens the settings from the gear and lets the present animation finish.
    fn open_dialog(window: &MainWindow) {
        click_at(window, center_of(window, "Settings"));
        assert!(window.get_settings_open(), "gear opens the settings");
        advance(window, DIALOG_ANIMATION_MS);
    }

    #[test]
    fn settings_dialog_starts_closed_with_saved_theme() {
        let (window, _, _) =
            settings_window(UserSettings::default().with_theme(ThemePreference::Dark));
        assert!(!window.get_settings_open());
        assert!(find(&window, "Settings dialog").is_none());
        assert_eq!(window.get_theme_choice(), SlintThemeChoice::Dark);
    }

    #[test]
    fn gear_button_opens_settings_dialog_below_title_bar() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        let (x, y, width, height) = bounds(&window, "Settings dialog");
        assert_eq!(width, 760.0);
        assert_eq!(height, 540.0);
        assert!((x + width / 2.0 - 620.0).abs() <= 0.5, "card centered");
        assert!(y > 38.0 && y + height < 760.0);
        let theme_selector = i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            &window, "Theme",
        )
        .any(|element| {
            element.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::TabList)
        });
        assert!(theme_selector, "theme selector in the dialog");
    }

    #[test]
    fn gear_button_sits_in_title_bar_after_theme_toggle() {
        let (window, _, _) = settings_window(UserSettings::default());
        let gear = center_of(&window, "Settings");
        let toggle = center_of(&window, "Toggle theme");
        assert!(gear.y < 38.0, "gear is in the title bar");
        assert!((gear.y - toggle.y).abs() <= 0.5, "same row as the toggle");
        assert!(gear.x > toggle.x, "gear follows the theme toggle");
    }

    #[test]
    fn gear_button_precedes_theme_toggle_in_hebrew() {
        let (window, _) =
            window_with_settings(UserSettings::default().with_language(Language::Hebrew));
        let gear = center_of(&window, "הגדרות");
        let toggle = center_of(&window, "החלפת ערכת נושא");
        assert!(gear.x < toggle.x, "mirrored: gear left of the toggle");
    }

    #[test]
    fn close_button_closes_settings_dialog() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        click_at(&window, center_of(&window, "Close settings"));
        assert!(!window.get_settings_open());
        advance(&window, DIALOG_ANIMATION_MS);
        assert!(find(&window, "Settings dialog").is_none());
    }

    #[test]
    fn settings_dialog_appears_at_once_and_stays_while_fading_out() {
        let (window, _, _) = settings_window(UserSettings::default());
        window.invoke_settings_requested();
        assert!(
            find(&window, "Settings dialog").is_some(),
            "present animation starts immediately"
        );
        advance(&window, DIALOG_ANIMATION_MS);

        window.invoke_settings_close_requested();
        advance(&window, 50);
        assert!(
            find(&window, "Settings dialog").is_some(),
            "dialog stays while fading out"
        );
        advance(&window, DIALOG_ANIMATION_MS);
        assert!(find(&window, "Settings dialog").is_none());
    }

    #[test]
    fn reopening_during_dismissal_presents_dialog_again() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        window.invoke_settings_close_requested();
        advance(&window, 50);
        window.invoke_settings_requested();
        advance(&window, DIALOG_ANIMATION_MS);
        assert!(window.get_settings_open());
        assert!(find(&window, "Settings dialog").is_some());
    }

    #[test]
    fn escape_closes_settings_dialog() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        let escape: slint::SharedString = slint::platform::Key::Escape.into();
        window
            .window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed {
                text: escape.clone(),
            });
        window
            .window()
            .dispatch_event(slint::platform::WindowEvent::KeyReleased { text: escape });
        assert!(!window.get_settings_open());
    }

    #[test]
    fn clicking_outside_the_card_closes_settings_dialog() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        let (x, y, _, _) = bounds(&window, "Settings dialog");
        click_at(&window, center_of(&window, "Settings dialog"));
        assert!(
            window.get_settings_open(),
            "clicks on the card keep it open"
        );
        click_at(&window, slint::LogicalPosition::new(x - 20.0, y));
        assert!(!window.get_settings_open());
    }

    /// Opens the settings category labelled `label` from the sidebar.
    fn open_category(window: &MainWindow, label: &str) {
        let tab = i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
            .find(|element| {
                element.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Tab)
            })
            .unwrap_or_else(|| panic!("no category labelled {label:?}"));
        click_element(window, &tab);
    }

    /// The settings category tab labelled `label`.
    fn category_tab(window: &MainWindow, label: &str) -> i_slint_backend_testing::ElementHandle {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
            .find(|element| {
                element.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Tab)
            })
            .unwrap_or_else(|| panic!("no category labelled {label:?}"))
    }

    /// The settings search field.
    fn settings_search(window: &MainWindow) -> i_slint_backend_testing::ElementHandle {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, "Search settings")
            .find(|element| {
                element.accessible_role()
                    == Some(i_slint_backend_testing::AccessibleRole::TextInput)
            })
            .expect("settings search field")
    }

    /// Types `query` into the settings search.
    fn search_settings(window: &MainWindow, query: &str) {
        settings_search(window).set_accessible_value(query);
    }

    /// Whether the element labelled `label` can be found (it is shown).
    fn shown(window: &MainWindow, label: &str) -> bool {
        find(window, label).is_some()
    }

    #[test]
    fn settings_open_on_general_with_its_settings_only() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        assert_eq!(
            category_tab(&window, "General").accessible_item_selected(),
            Some(true)
        );
        assert_eq!(
            category_tab(&window, "AI").accessible_item_selected(),
            Some(false)
        );
        for label in ["Theme", "Language", "On startup"] {
            assert!(shown(&window, label), "{label} shown");
        }
        for label in [
            "AI agent",
            "Hide secrets",
            "Show author photos",
            "Clear all",
        ] {
            assert!(!shown(&window, label), "{label} hidden");
        }
    }

    #[test]
    fn picking_a_category_shows_its_settings() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);

        open_category(&window, "AI");
        assert_eq!(
            category_tab(&window, "AI").accessible_item_selected(),
            Some(true)
        );
        for label in [
            "AI agent",
            "Ask the agent from the terminal",
            "Trigger character",
            "Repository file access",
            "Hide secrets",
        ] {
            assert!(shown(&window, label), "{label} shown");
        }
        assert!(!shown(&window, "Theme"));

        open_category(&window, "Display");
        for label in [
            "Show Dashboard",
            "Show Readme",
            "Show Files",
            "Show author photos",
        ] {
            assert!(shown(&window, label), "{label} shown");
        }
        assert!(!shown(&window, "AI agent"));

        open_category(&window, "Storage");
        assert!(shown(&window, "Clear all"));
        assert!(!shown(&window, "Show author photos"));
    }

    #[test]
    fn controls_in_other_categories_still_apply_settings() {
        let (window, _, _) = settings_window(UserSettings::default());
        let toggled = Rc::new(Cell::new(None));
        let recorded = Rc::clone(&toggled);
        window.on_show_files_toggled(move |shown| recorded.set(Some(shown)));
        open_dialog(&window);
        open_category(&window, "Display");
        let switch =
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, "Show Files")
                .find(|element| element.accessible_checkable() == Some(true))
                .expect("files switch");
        click_element(&window, &switch);
        assert!(!window.get_show_files());
        assert_eq!(toggled.get(), Some(false));
    }

    #[test]
    fn category_indicator_slides_to_the_picked_category() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        let general_y = category_tab(&window, "General").absolute_position().y;
        let display_y = category_tab(&window, "Display").absolute_position().y;
        let indicator = || {
            i_slint_backend_testing::ElementHandle::find_by_element_id(
                &window,
                "SettingsNav::indicator",
            )
            .next()
            .expect("category indicator")
            .absolute_position()
            .y
        };
        assert!((indicator() - general_y).abs() <= 0.5);

        open_category(&window, "Display");
        advance(&window, 90);
        let midway = indicator();
        assert!(
            midway > general_y + 0.5 && midway < display_y - 0.5,
            "{midway}"
        );
        advance(&window, 200);
        assert!((indicator() - display_y).abs() <= 0.5);
    }

    #[test]
    fn arrow_keys_move_between_categories() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        open_category(&window, "General");
        press_key(&window, slint::platform::Key::DownArrow);
        assert_eq!(
            category_tab(&window, "AI").accessible_item_selected(),
            Some(true)
        );
        press_key(&window, slint::platform::Key::End);
        assert_eq!(
            category_tab(&window, "History").accessible_item_selected(),
            Some(true)
        );
        press_key(&window, slint::platform::Key::UpArrow);
        assert_eq!(
            category_tab(&window, "Repository").accessible_item_selected(),
            Some(true)
        );
        press_key(&window, slint::platform::Key::Home);
        assert_eq!(
            category_tab(&window, "General").accessible_item_selected(),
            Some(true)
        );
        assert!(shown(&window, "Theme"));
    }

    // ── Settings: History page ──────────────────────────────────────────

    /// A shown window with the fixture repository open and the History page
    /// wired; the recent list is `orbit-api` (pinned) and `/other` (pinned),
    /// then nothing else.
    fn history_window() -> (MainWindow, Rc<RepositoryController>, Rc<Confirmations>) {
        use crate::recent_history_controller::tests::{IconFiles, Pixels};
        use crate::repository_controller::tests::MemoryRecent;
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, _) = recording_writer();
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::new(writer));
        let controller = wire_fixture_repository(&window, &ui_settings);
        let recent = RecentRepositories::from_entries(
            [fixture_snapshot().root, std::path::PathBuf::from("/other")],
            [],
            None,
        );
        controller.set_recent(recent.clone());
        let confirmations = Confirmations::new(window.as_weak());
        let history = RecentHistoryController::new(RecentHistoryParts {
            window: window.as_weak(),
            services: RecentHistoryServices {
                manage: cherry_git_application::ManageRecentRepositories::new(Arc::new(
                    MemoryRecent::with(recent),
                )),
                load_details: cherry_git_application::LoadRecentRepositoryDetails::new(
                    Arc::new(FixtureGit::default()),
                    cherry_git_application::LoadRepositoryIcon::new(
                        Arc::new(IconFiles),
                        Arc::new(Pixels),
                    ),
                ),
            },
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
            clock: Rc::new(|| SystemTime::UNIX_EPOCH),
            repository: Rc::clone(&controller),
            toasts: ToastController::new(&window),
            confirmations: Rc::clone(&confirmations),
        });
        let settings = Rc::clone(&ui_settings);
        let weak = window.as_weak();
        wire_recent_history(&window, &history, &controller, move || {
            if let Some(window) = weak.upgrade() {
                settings.open(&window, SettingsCategory::History);
            }
        });
        let accept = Rc::clone(&confirmations);
        window.on_confirm_accepted(move |option| accept.accept(option));
        apply_window_frame(&window, FRAMELESS);
        window.show().unwrap();
        window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        (window, controller, confirmations)
    }

    /// Longer than a History row's collapse or appear animation.
    const HISTORY_ROW_MS: u64 = 250;

    /// Lets a History row collapse and send its change (the timer starts
    /// on the first update after the click).
    fn settle_history_row(window: &MainWindow) {
        advance(window, 1);
        advance(window, HISTORY_ROW_MS);
    }

    /// The History page row of the repository named `name`.
    fn history_row(window: &MainWindow, name: &str) -> i_slint_backend_testing::ElementHandle {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, name)
            .find(|element| {
                element.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::ListItem)
            })
            .unwrap_or_else(|| panic!("no History row {name:?}"))
    }

    /// Shown paths of the History page's pinned and other repositories.
    fn history_lists(window: &MainWindow) -> (Vec<String>, Vec<String>) {
        use slint::Model;
        let bridge = window.global::<crate::ui::RecentHistoryBridge>();
        let paths = |rows: slint::ModelRc<crate::ui::RecentHistoryRowData>| {
            rows.iter().map(|row| row.path.to_string()).collect()
        };
        (paths(bridge.get_pinned()), paths(bridge.get_recent()))
    }

    fn orbit() -> String {
        fixture_snapshot().root.display().to_string()
    }

    fn other_path() -> String {
        std::path::Path::new("/other").display().to_string()
    }

    /// Opens the History page from the repository menu's Manage History….
    fn open_history(window: &MainWindow) {
        click_at(window, center_of(window, "Repository: orbit-api"));
        activate(window, "Manage History…");
        advance(window, DIALOG_ANIMATION_MS);
        // The rows exist once looked at; then they grow in.
        assert!(find(window, "PINNED REPOSITORIES").is_some());
        advance(window, 1);
        advance(window, 2);
        advance(window, HISTORY_ROW_MS);
    }

    #[test]
    fn repository_menu_lists_manage_history_above_open_repository() {
        let (window, _, _) = history_window();
        click_at(&window, center_of(&window, "Repository: orbit-api"));
        let (_, manage_y, _, _) = bounds(&window, "Manage History…");
        let (_, open_y, _, _) = bounds(&window, "Open repository…");
        assert!(manage_y < open_y);
        // Pinned entries say so to assistive technology.
        assert!(find(&window, "orbit-api, main, Pinned").is_some());
    }

    #[test]
    fn manage_history_opens_the_settings_on_the_history_page() {
        let (window, _, _) = history_window();
        open_history(&window);
        assert!(window.get_settings_open());
        assert_eq!(
            category_tab(&window, "History").accessible_item_selected(),
            Some(true)
        );
        assert!(shown(&window, "PINNED REPOSITORIES"));
        assert!(shown(&window, "RECENT REPOSITORIES"));
        assert!(!shown(&window, "Theme"));
        let row = history_row(&window, "orbit-api");
        let description = row.accessible_description().unwrap_or_default();
        assert!(description.contains("Pinned"), "{description}");
        assert!(description.contains("Last commit"), "{description}");
        assert!(
            history_row(&window, "other")
                .accessible_description()
                .unwrap_or_default()
                .contains("Not found")
        );
        assert!(shown(&window, "No recent repositories"));

        // Opened from the gear again, the dialog starts on General.
        window.invoke_settings_close_requested();
        advance(&window, DIALOG_ANIMATION_MS);
        open_dialog(&window);
        assert_eq!(
            category_tab(&window, "General").accessible_item_selected(),
            Some(true)
        );
    }

    #[test]
    fn unpinning_collapses_the_row_then_shows_it_among_the_others() {
        let (window, controller, _) = history_window();
        open_history(&window);
        let full = history_row(&window, "other").size().height;
        assert!(full > 40.0, "{full}");
        activate(&window, "Unpin other");
        advance(&window, 90);
        let midway = history_row(&window, "other").size().height;
        assert!(midway > 0.0 && midway < full, "collapsing: {midway}");
        advance(&window, HISTORY_ROW_MS);
        assert_eq!(history_lists(&window), (vec![orbit()], vec![other_path()]));
        assert!(
            !controller
                .recent()
                .is_pinned(std::path::Path::new("/other"))
        );
        // The new row grows in.
        assert!(history_row(&window, "other").size().height < 0.5);
        advance(&window, 1);
        advance(&window, 2);
        advance(&window, 90);
        let appearing = history_row(&window, "other").size().height;
        assert!(
            appearing > 0.0 && appearing < full,
            "appearing: {appearing}"
        );
        advance(&window, HISTORY_ROW_MS);
        assert!((history_row(&window, "other").size().height - full).abs() < 0.5);
        assert!(shown(&window, "Pin other"));
    }

    #[test]
    fn arrows_reorder_the_pinned_repositories() {
        let (window, controller, _) = history_window();
        open_history(&window);
        let up = find(&window, "Move orbit-api up").expect("up arrow");
        assert_eq!(up.accessible_enabled(), Some(false));
        activate(&window, "Move orbit-api down");
        assert_eq!(history_lists(&window).0, [other_path(), orbit()]);
        assert_eq!(
            controller.recent().get(0),
            Some(std::path::Path::new("/other"))
        );
        assert_eq!(
            window.get_sidebar().recent.row_data(0).unwrap().name,
            "other"
        );
    }

    #[test]
    fn dragging_a_pinned_repository_reorders_them() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let (window, _, _) = history_window();
        open_history(&window);
        let row = history_row(&window, "orbit-api");
        let position = row.absolute_position();
        let height = row.size().height;
        // On the drag grip, clear of the buttons.
        let start = slint::LogicalPosition::new(position.x + 10.0, position.y + height / 2.0);
        let end = slint::LogicalPosition::new(start.x, start.y + height);
        let slint_window = window.window();
        slint_window.dispatch_event(WindowEvent::PointerMoved { position: start });
        slint_window.dispatch_event(WindowEvent::PointerPressed {
            position: start,
            button: PointerEventButton::Left,
        });
        slint_window.dispatch_event(WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(start.x, start.y + height / 2.0),
        });
        slint_window.dispatch_event(WindowEvent::PointerMoved { position: end });
        let bridge = window.global::<crate::ui::RecentHistoryBridge>();
        assert_eq!((bridge.get_drag_from(), bridge.get_drag_to()), (0, 1));
        // The other row makes room.
        advance(&window, HISTORY_ROW_MS);
        assert_eq!(
            history_lists(&window).0,
            [orbit(), other_path()],
            "not moved yet"
        );
        slint_window.dispatch_event(WindowEvent::PointerReleased {
            position: end,
            button: PointerEventButton::Left,
        });
        assert_eq!(bridge.get_drag_from(), -1);
        assert_eq!(history_lists(&window).0, [other_path(), orbit()]);
    }

    #[test]
    fn removing_a_repository_collapses_its_row_first() {
        let (window, controller, _) = history_window();
        open_history(&window);
        activate(&window, "Remove other from history");
        assert!(controller.recent().contains(std::path::Path::new("/other")));
        settle_history_row(&window);
        assert!(!controller.recent().contains(std::path::Path::new("/other")));
        assert_eq!(history_lists(&window).0, [orbit()]);
    }

    #[test]
    fn clear_history_asks_before_clearing_the_unpinned_repositories() {
        let (window, controller, _) = history_window();
        open_history(&window);
        activate(&window, "Unpin other");
        settle_history_row(&window);
        let clear = i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            &window,
            "Clear history",
        )
        .find(|element| {
            element.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Button)
        })
        .expect("clear history button");
        click_element(&window, &clear);
        assert!(window.get_confirm_open());
        advance(&window, DIALOG_ANIMATION_MS);
        assert!(has_label(&window, "Clear repository history?"));
        window.invoke_confirm_accepted(false);
        assert_eq!(history_lists(&window), (vec![orbit()], vec![]));
        assert_eq!(controller.recent().len(), 1);
    }

    #[test]
    fn history_page_is_found_by_searching() {
        let (window, _, _) = history_window();
        open_dialog(&window);
        search_settings(&window, "pinned");
        assert!(shown(&window, "PINNED REPOSITORIES"));
        assert!(!shown(&window, "Theme"));
    }

    #[test]
    fn repository_category_opens_the_repository_settings() {
        let (window, _, _) = settings_window(UserSettings::default());
        let opened = Rc::new(std::cell::Cell::new(false));
        let flag = Rc::clone(&opened);
        window
            .global::<RepoSettingsBridge>()
            .on_open_requested(move || flag.set(true));
        open_dialog(&window);
        open_category(&window, "Repository");
        assert!(shown(&window, "Open a repository to change its settings."));
        window
            .global::<RepoSettingsBridge>()
            .set_repo_name("orbit-api".into());
        assert!(shown(&window, "orbit-api: shared settings"));
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(
            &window,
            "Open repository settings",
        )
        .next()
        .expect("button")
        .invoke_accessible_default_action();
        assert!(opened.get());
    }

    /// Bounds (x, y, width, height) of the settings control labelled
    /// `label`, skipping the setting's own title text.
    fn control_bounds(window: &MainWindow, label: &str) -> (f32, f32, f32, f32) {
        let element =
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
                .find(|element| {
                    element.accessible_role() != Some(i_slint_backend_testing::AccessibleRole::Text)
                })
                .unwrap_or_else(|| panic!("no control labelled {label:?}"));
        let position = element.absolute_position();
        let size = element.size();
        (position.x, position.y, size.width, size.height)
    }

    /// Asserts the list-like controls labelled `labels` all have the control
    /// column's width and start at `column_x`.
    fn assert_fill_column(window: &MainWindow, labels: &[&str], column_x: f32) {
        for label in labels {
            let (x, _, width, _) = control_bounds(window, label);
            assert!((width - 220.0).abs() < 0.5, "{label}: width {width}");
            assert!(
                (x - column_x).abs() < 0.5,
                "{label}: x {x}, column {column_x}"
            );
        }
    }

    /// Asserts the compact controls labelled `labels` end at `edge`: the
    /// column's right edge, or its left edge when `mirrored`.
    fn assert_at_column_end(window: &MainWindow, labels: &[&str], edge: f32, mirrored: bool) {
        for label in labels {
            let (x, _, width, _) = control_bounds(window, label);
            let end = if mirrored { x } else { x + width };
            assert!((end - edge).abs() < 0.5, "{label}: end {end}, edge {edge}");
        }
    }

    /// Checks every settings category lays its controls out in one column
    /// of fixed width, at the reading end of the rows.
    fn assert_settings_columns(window: &MainWindow, mirrored: bool) {
        open_dialog(window);
        let (column_x, _, column_width, _) = control_bounds(window, "Theme");
        let column_end = if mirrored {
            column_x
        } else {
            column_x + column_width
        };
        let (dialog_x, _, dialog_width, _) = bounds(window, "Settings dialog");
        let dialog_middle = dialog_x + dialog_width / 2.0;
        assert!(
            if mirrored {
                column_x < dialog_middle
            } else {
                column_x > dialog_middle
            },
            "controls at the reading end"
        );

        assert_fill_column(
            window,
            &[
                "Theme",
                "Inspector layout",
                "Language",
                "Interface font",
                "On startup",
            ],
            column_x,
        );

        open_category(window, "AI");
        assert_fill_column(
            window,
            &["AI agent", "Trigger character", "Repository file access"],
            column_x,
        );
        assert_at_column_end(
            window,
            &["Ask the agent from the terminal", "Hide secrets"],
            column_end,
            mirrored,
        );

        open_category(window, "Display");
        assert_at_column_end(
            window,
            &[
                "Show Dashboard",
                "Show Readme",
                "Show Files",
                "Show author photos",
            ],
            column_end,
            mirrored,
        );

        open_category(window, "Storage");
        let (_, _, clear_all_width, _) = control_bounds(window, "Clear all");
        assert!(
            (clear_all_width - 140.0).abs() < 0.5,
            "button width {clear_all_width}"
        );
        assert_at_column_end(window, &["Clear all"], column_end, mirrored);
    }

    #[test]
    fn settings_controls_share_one_column() {
        let (window, _, _) = settings_window(UserSettings::default());
        assert_settings_columns(&window, false);
    }

    #[test]
    fn settings_controls_share_one_column_when_mirrored() {
        let (window, _, _) = settings_window(UserSettings::default());
        window.global::<Locale>().set_rtl(true);
        assert_settings_columns(&window, true);
    }

    #[test]
    fn search_field_is_focused_when_settings_open() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        type_text(&window, "d");
        type_text(&window, "a");
        assert_eq!(
            settings_search(&window).accessible_value().as_deref(),
            Some("da")
        );
    }

    #[test]
    fn searching_shows_matches_from_every_category() {
        let (window, _, _) = settings_window(UserSettings::default());
        window.set_cache_usage(slint::ModelRc::new(slint::VecModel::from(vec![
            crate::ui::CacheUsageData {
                kind: crate::ui::CacheKind::AuthorPhotos,
                size: "2.0".into(),
                unit: crate::ui::SizeUnit::Megabytes,
            },
        ])));
        open_dialog(&window);
        search_settings(&window, "PHOTO");
        assert!(shown(&window, "Show author photos"));
        assert!(shown(&window, "Clear"), "the author photos cache row");
        for label in ["Theme", "AI agent", "Show repository size", "Clear all"] {
            assert!(!shown(&window, label), "{label} hidden");
        }
        // Categories show how many settings match; none is selected.
        let display = category_tab(&window, "Display");
        assert_eq!(display.accessible_item_selected(), Some(false));
        assert_eq!(
            display.accessible_description().as_deref(),
            Some("Matching settings: 1")
        );
        assert_eq!(
            category_tab(&window, "General")
                .accessible_description()
                .as_deref(),
            Some("Matching settings: 0")
        );
    }

    #[test]
    fn searching_matches_section_and_option_names() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        search_settings(&window, "terminal");
        for label in [
            "Keep terminal sessions",
            "Notify about agents",
            "Ask the agent from the terminal",
            "Trigger character",
        ] {
            assert!(shown(&window, label), "{label} shown");
        }
        // Hide secrets matches too (below the visible part of the list).
        for (category, matches) in [("General", 3), ("AI", 4)] {
            assert_eq!(
                category_tab(&window, category)
                    .accessible_description()
                    .as_deref(),
                Some(format!("Matching settings: {matches}").as_str()),
                "{category}"
            );
        }
        assert!(!shown(&window, "AI agent"));

        search_settings(&window, "claude");
        assert!(shown(&window, "AI agent"), "agent names are searched");
        search_settings(&window, "dark");
        assert!(shown(&window, "Theme"), "option names are searched");
    }

    #[test]
    fn search_without_matches_shows_empty_state() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        search_settings(&window, "zzzz");
        assert!(shown(&window, "No settings match “zzzz”"));
        assert!(!shown(&window, "Theme"));

        search_settings(&window, "");
        assert!(!shown(&window, "No settings match “”"));
        assert!(
            shown(&window, "Theme"),
            "clearing the search shows the category again"
        );
    }

    #[test]
    fn picking_a_category_ends_the_search() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        search_settings(&window, "photo");
        open_category(&window, "AI");
        assert_eq!(
            settings_search(&window).accessible_value().as_deref(),
            Some("")
        );
        assert!(shown(&window, "AI agent"));
        assert!(!shown(&window, "Show author photos"));
    }

    #[test]
    fn escape_clears_the_search_before_closing() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        search_settings(&window, "photo");
        press_key(&window, slint::platform::Key::Escape);
        assert!(
            window.get_settings_open(),
            "first Escape only clears the search"
        );
        assert_eq!(
            settings_search(&window).accessible_value().as_deref(),
            Some("")
        );
        press_key(&window, slint::platform::Key::Escape);
        assert!(!window.get_settings_open());
    }

    #[test]
    fn reopening_the_settings_starts_over() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        open_category(&window, "Storage");
        window.invoke_settings_close_requested();
        advance(&window, DIALOG_ANIMATION_MS);
        open_dialog(&window);
        assert_eq!(
            category_tab(&window, "General").accessible_item_selected(),
            Some(true)
        );

        search_settings(&window, "photo");
        window.invoke_settings_close_requested();
        advance(&window, DIALOG_ANIMATION_MS);
        open_dialog(&window);
        assert_eq!(
            settings_search(&window).accessible_value().as_deref(),
            Some("")
        );
        assert!(shown(&window, "Theme"));
    }

    #[test]
    fn shortcut_focuses_the_settings_search() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        open_category(&window, "AI");
        // ⌘F on macOS, Ctrl+F elsewhere.
        press_command_chord(&window, "f");
        type_text(&window, "x");
        assert_eq!(
            settings_search(&window).accessible_value().as_deref(),
            Some("x")
        );
    }

    #[test]
    fn inspector_layout_is_chosen_in_settings_not_title_bar() {
        let (window, _, _) = settings_window(UserSettings::default());
        assert!(
            !shown(&window, "Inspector layout"),
            "title bar has no layout switcher"
        );
        open_dialog(&window);
        assert!(shown(&window, "Inspector layout"), "row under General");
        click_at(&window, center_of(&window, "Stacked"));
        assert_eq!(window.get_layout_mode(), SlintLayoutMode::Stacked);
        click_at(&window, center_of(&window, "Floating"));
        assert_eq!(window.get_layout_mode(), SlintLayoutMode::Floating);
        assert!(window.get_settings_open(), "choosing keeps the dialog open");
    }

    #[test]
    fn settings_search_finds_inspector_layout_by_option_name() {
        let (window, _, _) = settings_window(UserSettings::default());
        open_dialog(&window);
        search_settings(&window, "floating");
        assert!(shown(&window, "Inspector layout"));
        assert!(!shown(&window, "Theme"), "theme row filtered out");
    }

    #[test]
    fn choosing_light_or_dark_applies_and_saves_explicit_theme() {
        let (window, writer, store) = settings_window(UserSettings::default());
        open_dialog(&window);
        click_at(&window, center_of(&window, "Dark"));
        assert!(window.global::<Theme>().get_dark());
        assert_eq!(window.get_theme_choice(), SlintThemeChoice::Dark);
        assert!(window.get_settings_open(), "choosing keeps the dialog open");

        click_at(&window, center_of(&window, "Light"));
        assert!(!window.global::<Theme>().get_dark());
        assert_eq!(window.get_theme_choice(), SlintThemeChoice::Light);
        assert_eq!(
            last_saved(&writer, &store),
            Some(UserSettings::default().with_theme(ThemePreference::Light))
        );
    }

    #[test]
    fn choosing_system_follows_os_scheme_and_saves_it() {
        let (window, writer, store) =
            settings_window(UserSettings::default().with_theme(ThemePreference::Dark));
        assert!(window.global::<Theme>().get_dark());

        window.invoke_theme_choice_selected(SlintThemeChoice::System);
        assert_eq!(window.get_theme_choice(), SlintThemeChoice::System);
        // The headless test platform reports a light OS scheme.
        assert!(!window.global::<Theme>().get_dark());
        assert_eq!(last_saved(&writer, &store), Some(UserSettings::default()));
    }

    #[test]
    fn title_bar_toggle_updates_settings_choice() {
        let (window, writer, store) = settings_window(UserSettings::default());
        let initial = window.global::<Theme>().get_dark();
        window.invoke_toggle_theme_requested();
        let expected = if initial {
            (SlintThemeChoice::Light, ThemePreference::Light)
        } else {
            (SlintThemeChoice::Dark, ThemePreference::Dark)
        };
        assert_eq!(window.get_theme_choice(), expected.0);
        assert_eq!(
            last_saved(&writer, &store),
            Some(UserSettings::default().with_theme(expected.1))
        );
    }

    #[test]
    fn title_bar_toggle_after_system_choice_flips_visible_theme() {
        let (window, _, _) =
            settings_window(UserSettings::default().with_theme(ThemePreference::Dark));
        window.invoke_theme_choice_selected(SlintThemeChoice::System);
        let following = window.global::<Theme>().get_dark();
        window.invoke_toggle_theme_requested();
        assert_eq!(window.global::<Theme>().get_dark(), !following);
    }

    /// Center x of the first element with the given accessible label.
    fn center_x(window: &MainWindow, label: &str) -> f32 {
        center_of(window, label).x
    }

    fn has_label(window: &MainWindow, label: &str) -> bool {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
            .next()
            .is_some()
    }

    #[test]
    fn english_us_is_left_to_right_by_default() {
        let window = test_window();
        assert!(!window.global::<Locale>().get_rtl());
        assert_eq!(window.get_language_choice(), SlintLanguageChoice::EnglishUs);
        assert!(has_label(&window, "Settings"));
    }

    #[test]
    fn saved_hebrew_is_applied_at_startup() {
        let (window, _) =
            window_with_settings(UserSettings::default().with_language(Language::Hebrew));
        assert!(window.global::<Locale>().get_rtl());
        assert_eq!(window.get_language_choice(), SlintLanguageChoice::Hebrew);
        assert!(
            has_label(&window, "הגדרות"),
            "settings button is translated"
        );
        assert!(!has_label(&window, "Settings"));
    }

    #[test]
    fn selecting_a_language_switches_live_and_saves_it() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, store) = recording_writer();
        let writer = Rc::new(writer);
        let start = UserSettings::default().with_theme(ThemePreference::Dark);
        wire_settings(&window, start.clone(), Rc::clone(&writer));

        window.invoke_language_choice_selected(SlintLanguageChoice::Hebrew);
        assert!(window.global::<Locale>().get_rtl());
        assert_eq!(window.get_language_choice(), SlintLanguageChoice::Hebrew);
        assert!(has_label(&window, "הגדרות"));

        window.invoke_language_choice_selected(SlintLanguageChoice::EnglishUs);
        assert!(!window.global::<Locale>().get_rtl());
        assert_eq!(window.get_language_choice(), SlintLanguageChoice::EnglishUs);
        assert!(has_label(&window, "Settings"));
        writer.finish();

        let saved = store.saved.lock().unwrap();
        assert!(saved.contains(&start.clone().with_language(Language::Hebrew)));
        assert_eq!(
            saved.last(),
            Some(&start.with_language(Language::EnglishUs))
        );
    }

    #[test]
    fn changing_theme_keeps_the_selected_language() {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, store) = recording_writer();
        let writer = Rc::new(writer);
        wire_settings(&window, UserSettings::default(), Rc::clone(&writer));

        window.invoke_language_choice_selected(SlintLanguageChoice::Hebrew);
        window.invoke_theme_choice_selected(crate::ui::ThemeChoice::Light);
        writer.finish();

        assert_eq!(
            store.saved.lock().unwrap().last(),
            Some(
                &UserSettings::default()
                    .with_language(Language::Hebrew)
                    .with_theme(ThemePreference::Light)
            )
        );
    }

    #[test]
    fn hebrew_mirrors_the_window_layout() {
        let window = shown_window(FRAMELESS);
        let width = 1240.0;
        assert!(center_x(&window, "Sidebar") < width / 2.0);
        assert!(center_x(&window, "Inspector") > width / 2.0);
        let fetch = center_x(&window, "Fetch");
        let terminal = center_x(&window, "Terminal");
        assert!(fetch < terminal);

        window.invoke_language_choice_selected(SlintLanguageChoice::Hebrew);
        assert!(
            center_x(&window, "סרגל צד") > width / 2.0,
            "sidebar moves right"
        );
        assert!(
            center_x(&window, "חלונית פרטים") < width / 2.0,
            "inspector moves left"
        );
        assert!(
            center_x(&window, "אחזור") > center_x(&window, "מסוף"),
            "toolbar runs right to left"
        );
    }

    #[test]
    fn hebrew_keeps_traffic_lights_in_their_macos_position() {
        let window = shown_window(WindowFrame::NativeOverlay {
            native_title_bar_height: 28.0,
        });
        let close = center_x(&window, "Close window");
        assert!(close < 100.0, "traffic lights at the left edge: {close}");
        window.invoke_language_choice_selected(SlintLanguageChoice::Hebrew);
        let close_rtl = center_x(&window, "סגירת החלון");
        assert!((close - close_rtl).abs() < 0.5, "{close} vs {close_rtl}");
    }

    #[test]
    fn caption_buttons_sit_at_the_reading_end_edge() {
        let window = shown_window(FRAMELESS);
        let width = 1240.0;
        let half_button = 46.0 / 2.0;
        let minimize = center_x(&window, "Minimize window");
        let maximize = center_x(&window, "Maximize window");
        let close = center_x(&window, "Close window");
        assert!(minimize < maximize && maximize < close);
        assert!(
            (close - (width - half_button)).abs() < 0.5,
            "close at the right edge: {close}"
        );

        // Mirrored like Windows: Close at the left edge.
        window.invoke_language_choice_selected(SlintLanguageChoice::Hebrew);
        settle(&window);
        let minimize_rtl = center_x(&window, "מזעור החלון");
        let close_rtl = center_x(&window, "סגירת החלון");
        assert!(close_rtl < minimize_rtl);
        assert!(
            (close_rtl - half_button).abs() < 0.5,
            "close at the left edge: {close_rtl}"
        );
    }

    #[test]
    fn caption_buttons_run_the_window_actions() {
        let window = shown_window(FRAMELESS);
        let actions = Rc::new(RefCell::new(Vec::new()));
        for (label, name) in [
            ("Minimize window", "minimize"),
            ("Maximize window", "maximize"),
            ("Close window", "close"),
        ] {
            let log = Rc::clone(&actions);
            match name {
                "minimize" => window.on_minimize_requested(move || log.borrow_mut().push(name)),
                "maximize" => {
                    window.on_toggle_maximize_requested(move || log.borrow_mut().push(name));
                }
                _ => window.on_close_requested(move || log.borrow_mut().push(name)),
            }
            click_at(&window, center_of(&window, label));
        }
        assert_eq!(*actions.borrow(), ["minimize", "maximize", "close"]);
    }

    #[test]
    fn traffic_lights_replace_caption_buttons_on_macos() {
        let window = shown_window(WindowFrame::NativeOverlay {
            native_title_bar_height: 28.0,
        });
        let count = |name: &str| {
            i_slint_backend_testing::ElementHandle::find_by_element_type_name(&window, name).count()
        };
        assert_eq!(count("TrafficLights"), 1);
        assert_eq!(count("CaptionButtons"), 0);
        apply_window_frame(&window, FRAMELESS);
        settle(&window);
        assert_eq!(count("TrafficLights"), 0);
        assert_eq!(count("CaptionButtons"), 1);
    }

    /// Opens the title bar menu `title` and picks its entry `entry`
    /// (the entry's accessible label, which includes its shortcut).
    fn pick_title_menu_entry(window: &MainWindow, title: &str, entry: &str) {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, title)
            .find(|label| {
                label.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Button)
            })
            .unwrap_or_else(|| panic!("menu {title:?} in the title bar"))
            .invoke_accessible_default_action();
        advance(window, 10);
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, entry)
            .find(|row| {
                row.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Button)
            })
            .unwrap_or_else(|| panic!("menu entry {entry:?}"))
            .invoke_accessible_default_action();
        advance(window, 10);
    }

    #[test]
    fn title_bar_menus_run_their_actions() {
        let window = shown_window(FRAMELESS);
        let calls = Rc::new(RefCell::new(Vec::new()));
        let log = |name: &'static str| {
            let calls = Rc::clone(&calls);
            move || calls.borrow_mut().push(name)
        };
        window.on_open_repository_requested(log("open"));
        window.on_initialize_repository_requested(log("init"));
        window.on_settings_requested(log("settings"));
        window.on_toggle_theme_requested(log("theme"));
        window.on_toggle_terminal_requested(log("terminal"));
        window.on_toggle_agent_requested(log("agent"));
        window.on_close_requested(log("quit"));
        window.on_check_for_updates_requested(log("updates"));

        pick_title_menu_entry(&window, "File", "Open repository…");
        pick_title_menu_entry(&window, "File", "Initialize a new repository…");
        pick_title_menu_entry(&window, "Edit", "Settings…");
        pick_title_menu_entry(&window, "View", "Terminal, Ctrl+J");
        pick_title_menu_entry(&window, "View", "Agent");
        pick_title_menu_entry(&window, "Help", "Check for updates…");
        pick_title_menu_entry(&window, "File", "Quit Cherry Git");
        assert_eq!(
            *calls.borrow(),
            [
                "open", "init", "settings", "terminal", "agent", "updates", "quit"
            ]
        );

        pick_title_menu_entry(&window, "Help", "About Cherry Git");
        assert!(window.get_about_open());
    }

    #[test]
    fn title_bar_menu_disables_repository_actions_without_a_repository() {
        let window = shown_window(FRAMELESS);
        let actions = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&actions);
        window.on_toolbar_action_requested(move |action| log.borrow_mut().push(action));
        let all = crate::ui::ToolbarActionsData {
            fetch: true,
            pull: true,
            push: true,
            create_branch: true,
            merge: true,
            rebase: true,
            stash: true,
            pop: true,
        };
        window.set_toolbar_actions(all);

        window.set_repository_open(false);
        pick_title_menu_entry(&window, "Repository", "Fetch");
        assert!(actions.borrow().is_empty(), "disabled without a repository");

        window.set_repository_open(true);
        pick_title_menu_entry(&window, "Repository", "Fetch");
        pick_title_menu_entry(&window, "Branch", "Merge…");
        assert_eq!(
            *actions.borrow(),
            [SlintToolbarAction::Fetch, SlintToolbarAction::Merge]
        );
    }

    #[test]
    fn arrow_keys_move_between_title_bar_menus() {
        use slint::platform::Key;
        let window = shown_window(FRAMELESS);
        let checks = Rc::new(Cell::new(0));
        let counted = Rc::clone(&checks);
        window.on_check_for_updates_requested(move || counted.set(counted.get() + 1));
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, "File")
            .find(|label| {
                label.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Button)
            })
            .expect("File menu")
            .invoke_accessible_default_action();
        advance(&window, 10);
        // Four 30px entries, one 9px divider, and 4px padding at each end.
        let list =
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, "File")
                .find(|element| {
                    element.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::List)
                })
                .expect("open File menu");
        assert!(
            (list.size().height - 137.0).abs() < 0.5,
            "{:?}",
            list.size()
        );
        // Left from the first menu wraps to the last one (Help); Down then
        // Return picks its second entry.
        press_key(&window, Key::LeftArrow);
        advance(&window, 10);
        press_key(&window, Key::DownArrow);
        press_key(&window, Key::Return);
        advance(&window, 10);
        assert_eq!(checks.get(), 1);
    }

    /// The title bar label of menu `title`.
    fn title_menu_label(
        window: &MainWindow,
        title: &str,
    ) -> i_slint_backend_testing::ElementHandle {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, title)
            .find(|label| {
                label.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Button)
            })
            .unwrap_or_else(|| panic!("menu {title:?} in the title bar"))
    }

    /// The entry list of menu `title`, when it is open.
    fn open_title_menu_list(
        window: &MainWindow,
        title: &str,
    ) -> Option<i_slint_backend_testing::ElementHandle> {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, title).find(
            |element| {
                element.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::List)
            },
        )
    }

    fn label_center(element: &i_slint_backend_testing::ElementHandle) -> slint::LogicalPosition {
        let position = element.absolute_position();
        let size = element.size();
        slint::LogicalPosition::new(
            position.x + size.width / 2.0,
            position.y + size.height / 2.0,
        )
    }

    #[test]
    fn hovering_another_title_bar_menu_opens_it() {
        let window = shown_window(FRAMELESS);
        check_hover_switches_title_menus(&window, "File", "Edit");
    }

    #[test]
    fn hovering_another_title_bar_menu_opens_it_in_hebrew() {
        let window = shown_window(FRAMELESS);
        window.invoke_language_choice_selected(SlintLanguageChoice::Hebrew);
        settle(&window);
        check_hover_switches_title_menus(&window, "קובץ", "עריכה");
    }

    /// Opens menu `first` with a click, hovers the label of menu `second`,
    /// and checks that `second` opened in place of `first`; then clicks
    /// `second`'s label to close it.
    fn check_hover_switches_title_menus(window: &MainWindow, first: &str, second: &str) {
        use slint::platform::WindowEvent;
        let first_label = title_menu_label(window, first);
        let second_label = title_menu_label(window, second);

        // Without an open menu, hovering does not open one.
        window.window().dispatch_event(WindowEvent::PointerMoved {
            position: label_center(&second_label),
        });
        advance(window, 10);
        assert!(open_title_menu_list(window, second).is_none());

        click_at(window, label_center(&first_label));
        advance(window, 200);
        assert!(
            open_title_menu_list(window, first).is_some(),
            "{first} open"
        );

        // Hovering the open menu's own label keeps it open.
        window.window().dispatch_event(WindowEvent::PointerMoved {
            position: label_center(&first_label),
        });
        advance(window, 10);
        assert!(
            open_title_menu_list(window, first).is_some(),
            "{first} still open"
        );

        window.window().dispatch_event(WindowEvent::PointerMoved {
            position: label_center(&second_label),
        });
        advance(window, 200);
        assert!(
            open_title_menu_list(window, first).is_none(),
            "{first} closed"
        );
        assert!(
            open_title_menu_list(window, second).is_some(),
            "{second} open on hover"
        );

        // Clicking the open menu's label closes it.
        click_at(window, label_center(&second_label));
        advance(window, 200);
        assert!(
            open_title_menu_list(window, second).is_none(),
            "{second} closed"
        );
    }

    #[test]
    fn toolbar_controls_stay_centered_in_hebrew() {
        let window = shown_window(FRAMELESS);
        window.invoke_language_choice_selected(SlintLanguageChoice::Hebrew);
        let expected_center = 38.0 + 49.0 / 2.0;
        for label in ["ענף: main", "אחזור", "מסוף"] {
            let (center, height) = vertical_box(&window, label);
            assert!(
                (center - expected_center).abs() <= 0.5,
                "{label:?} centered at {center}, expected {expected_center}"
            );
            assert!(height <= 37.0, "{label:?} is {height}px tall");
        }
    }

    #[test]
    fn left_to_right_languages_translate_without_mirroring() {
        let window = shown_window(FRAMELESS);
        let sidebar = center_x(&window, "Sidebar");
        let cases = [
            (
                SlintLanguageChoice::Spanish,
                Language::Spanish,
                "Ajustes",
                "Barra lateral",
            ),
            (
                SlintLanguageChoice::ChineseSimplified,
                Language::ChineseSimplified,
                "设置",
                "侧边栏",
            ),
            (
                SlintLanguageChoice::Hindi,
                Language::Hindi,
                "सेटिंग्स",
                "साइडबार",
            ),
            (
                SlintLanguageChoice::Russian,
                Language::Russian,
                "Настройки",
                "Боковая панель",
            ),
        ];
        for (choice, language, settings, sidebar_label) in cases {
            window.invoke_language_choice_selected(choice);
            assert_eq!(window.get_language_choice(), choice);
            assert!(!window.global::<Locale>().get_rtl(), "{language:?}");
            assert!(has_label(&window, settings), "{language:?}");
            assert!(!has_label(&window, "Settings"), "{language:?}");
            assert!((center_x(&window, sidebar_label) - sidebar).abs() < 0.5);
        }
    }

    #[test]
    fn switching_from_hebrew_to_another_language_restores_left_to_right() {
        let window = shown_window(FRAMELESS);
        window.invoke_language_choice_selected(SlintLanguageChoice::Hebrew);
        assert!(window.global::<Locale>().get_rtl());
        window.invoke_language_choice_selected(SlintLanguageChoice::Spanish);
        assert!(!window.global::<Locale>().get_rtl());
        assert!(
            center_x(&window, "Barra lateral") < 620.0,
            "sidebar back on the left"
        );
    }

    #[test]
    fn russian_uses_its_three_plural_forms() {
        let window = test_window();
        window.invoke_language_choice_selected(SlintLanguageChoice::Russian);
        window.set_status_staged_files(2);
        let cases = [
            (1, "1 изменение"),
            (3, "3 изменения"),
            (5, "5 изменений"),
            (11, "11 изменений"),
            (21, "21 изменение"),
            (22, "22 изменения"),
        ];
        for (count, expected) in cases {
            window.set_status_changed_files(count);
            let label = format!("{expected} · 2 в индексе");
            assert!(has_label(&window, &label), "missing {label:?}");
        }
    }

    fn press_key(window: &MainWindow, key: slint::platform::Key) {
        use slint::platform::WindowEvent;
        let text: slint::SharedString = key.into();
        window
            .window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        window
            .window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    }

    /// The settings dialog's language dropdown.
    fn language_dropdown(window: &MainWindow) -> i_slint_backend_testing::ElementHandle {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, "Language")
            .find(|element| {
                element.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Combobox)
            })
            .expect("language dropdown")
    }

    #[test]
    fn language_dropdown_shows_and_changes_the_language() {
        let window = shown_window(FRAMELESS);
        window.invoke_settings_requested();
        let dropdown = language_dropdown(&window);
        assert_eq!(dropdown.accessible_value().as_deref(), Some("English (US)"));

        let size = dropdown.size();
        let position = dropdown.absolute_position();
        click_at(
            &window,
            slint::LogicalPosition::new(
                position.x + size.width / 2.0,
                position.y + size.height / 2.0,
            ),
        );
        press_key(&window, slint::platform::Key::DownArrow);
        assert_eq!(window.get_language_choice(), SlintLanguageChoice::Spanish);
        assert!(has_label(&window, "Ajustes"));
        assert!(!window.global::<Locale>().get_rtl());

        for _ in 0..4 {
            press_key(&window, slint::platform::Key::DownArrow);
        }
        assert_eq!(window.get_language_choice(), SlintLanguageChoice::Hebrew);
        assert!(window.global::<Locale>().get_rtl());
    }

    #[test]
    fn language_dropdown_starts_at_the_saved_language() {
        let (window, _) =
            window_with_settings(UserSettings::default().with_language(Language::Russian));
        window.show().unwrap();
        window.invoke_settings_requested();
        let dropdown =
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, "Язык")
                .find(|element| {
                    element.accessible_role()
                        == Some(i_slint_backend_testing::AccessibleRole::Combobox)
                })
                .expect("language dropdown");
        assert_eq!(dropdown.accessible_value().as_deref(), Some("Русский"));
    }

    // ── Changes: Commit button ───────────────────────────────────────────

    /// A window showing the Changes screen with the commit options given,
    /// recording the commit kinds the Commit button asks for.
    fn commit_button_window(
        can_commit: bool,
        can_push: bool,
    ) -> (MainWindow, Rc<RefCell<Vec<crate::ui::CommitKind>>>) {
        use crate::ui::{ActiveView, ChangesData, CommitBlock};
        let window = shown_window(FRAMELESS);
        let bridge = window.global::<ChangesBridge>();
        bridge.set_active_view(ActiveView::Changes);
        bridge.set_data(ChangesData {
            commit_block: if can_commit {
                CommitBlock::None
            } else {
                CommitBlock::EmptyMessage
            },
            can_amend: true,
            can_push,
            ..ChangesData::default()
        });
        let picked = Rc::new(RefCell::new(Vec::new()));
        let record = Rc::clone(&picked);
        bridge.on_commit(move |kind| record.borrow_mut().push(kind));
        advance(&window, 1_000);
        (window, picked)
    }

    /// Presses the button labelled `label` with the pointer.
    fn click_button(window: &MainWindow, label: &str) {
        let button =
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
                .find(|element| {
                    element.accessible_role()
                        == Some(i_slint_backend_testing::AccessibleRole::Button)
                })
                .unwrap_or_else(|| panic!("no button labelled {label:?}"));
        let position = button.absolute_position();
        let size = button.size();
        click_at(
            window,
            slint::LogicalPosition::new(
                position.x + size.width / 2.0,
                position.y + size.height / 2.0,
            ),
        );
    }

    #[test]
    fn commit_button_commits_and_its_menu_offers_the_other_kinds() {
        use crate::ui::CommitKind as SlintCommitKind;
        let (window, picked) = commit_button_window(true, true);
        click_button(&window, "Commit");
        assert!(find(&window, "Commit (Amend)").is_none(), "menu closed");

        click_button(&window, "More commit options");
        advance(&window, 300);
        for label in ["Commit (Amend)", "Commit & Push", "Commit & Sync"] {
            assert!(find(&window, label).is_some(), "{label} offered");
        }
        activate(&window, "Commit & Push");
        assert!(
            find(&window, "Commit & Push").is_none(),
            "picking closes it"
        );

        click_button(&window, "More commit options");
        press_key(&window, slint::platform::Key::DownArrow);
        press_key(&window, slint::platform::Key::DownArrow);
        press_key(&window, slint::platform::Key::Return);
        assert_eq!(
            *picked.borrow(),
            [
                SlintCommitKind::Commit,
                SlintCommitKind::Push,
                SlintCommitKind::Amend
            ]
        );
    }

    #[test]
    fn commit_menu_without_a_message_only_amends() {
        use crate::ui::CommitKind as SlintCommitKind;
        let (window, picked) = commit_button_window(false, true);
        click_button(&window, "Commit");
        assert!(picked.borrow().is_empty(), "the main part is disabled");
        click_button(&window, "More commit options");
        activate(&window, "Commit & Sync");
        press_key(&window, slint::platform::Key::DownArrow);
        press_key(&window, slint::platform::Key::Return);
        assert_eq!(*picked.borrow(), [SlintCommitKind::Amend]);
    }

    #[test]
    fn commit_menu_without_a_branch_skips_push_and_sync() {
        use crate::ui::CommitKind as SlintCommitKind;
        let (window, picked) = commit_button_window(true, false);
        click_button(&window, "More commit options");
        press_key(&window, slint::platform::Key::UpArrow);
        press_key(&window, slint::platform::Key::Return);
        assert_eq!(*picked.borrow(), [SlintCommitKind::Amend]);
    }

    // ── AI agent ────────────────────────────────────────────────────────

    /// The drag bubble's text and top-left corner.
    fn drag_bubble(window: &MainWindow) -> (String, f32, f32) {
        let find = |id| {
            i_slint_backend_testing::ElementHandle::find_by_element_id(window, id)
                .next()
                .unwrap_or_else(|| panic!("no {id}"))
        };
        let label = find("DragBubble::label")
            .accessible_label()
            .unwrap_or_default();
        let position = find("DragBubble::bubble").absolute_position();
        (label.to_string(), position.x, position.y)
    }

    #[test]
    fn drag_bubble_shows_the_short_id_or_the_commit_count_beside_the_pointer() {
        let window = shown_window(FRAMELESS);
        let bridge = window.global::<AgentBridge>();
        bridge.set_drag_sha("abc1234".into());
        bridge.set_drag_count(1);
        bridge.set_drag_x(300.0);
        bridge.set_drag_y(200.0);
        bridge.set_dragging(true);
        advance(&window, 300);
        assert_eq!(drag_bubble(&window), ("abc1234".to_owned(), 314.0, 214.0));

        // Several commits: their count instead, following the pointer.
        bridge.set_drag_count(3);
        bridge.set_drag_x(500.0);
        assert_eq!(drag_bubble(&window), ("3 Commits".to_owned(), 514.0, 214.0));

        // Mirrored: the bubble sits before the pointer.
        window.global::<Locale>().set_rtl(true);
        let (_, x, _) = drag_bubble(&window);
        let width = i_slint_backend_testing::ElementHandle::find_by_element_id(
            &window,
            "DragBubble::bubble",
        )
        .next()
        .expect("bubble")
        .size()
        .width;
        assert!((x + width - 486.0).abs() < 0.5, "{x} + {width}");
    }

    /// Agent detector reporting a fixed set of installed agents.
    struct FixedAgents(std::collections::BTreeSet<AiAgent>);

    impl cherry_git_application::AgentDetector for FixedAgents {
        fn installed_agents(&self) -> std::collections::BTreeSet<AiAgent> {
            self.0.clone()
        }
    }

    /// A settings window whose agent detection reports `installed`, already
    /// run once (as at startup).
    fn agent_window(
        settings: UserSettings,
        installed: &[AiAgent],
    ) -> (MainWindow, Rc<SettingsWriter>, Arc<RecordingStore>) {
        let (window, writer, store) = settings_window(settings.clone());
        let ui_settings = wire_settings(&window, settings, Rc::clone(&writer));
        let agents = AgentDetection::new(
            DetectInstalledAgents::new(Arc::new(FixedAgents(installed.iter().copied().collect()))),
            Rc::new(RepositoryWorker::inline()),
            immediate_spawner(),
            agents_listener(&window, &ui_settings, None, None),
        );
        wire_ai_agent(&window, &ui_settings, &agents);
        agents.refresh();
        (window, writer, store)
    }

    fn agent_dropdown(window: &MainWindow) -> i_slint_backend_testing::ElementHandle {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, "AI agent")
            .find(|element| {
                element.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::Combobox)
            })
            .expect("AI agent dropdown")
    }

    fn click_element(window: &MainWindow, element: &i_slint_backend_testing::ElementHandle) {
        let position = element.absolute_position();
        let size = element.size();
        click_at(
            window,
            slint::LogicalPosition::new(
                position.x + size.width / 2.0,
                position.y + size.height / 2.0,
            ),
        );
    }

    /// Clicks (press and release) the row labelled `label` in the open AI
    /// agent list. The testing backend reports positions inside a popup
    /// relative to the popup, which opens 4px above the dropdown's top.
    fn click_agent_row(window: &MainWindow, label: &str) {
        let origin = agent_dropdown(window).absolute_position();
        let row = find(window, label).unwrap_or_else(|| panic!("no row labelled {label:?}"));
        let position = row.absolute_position();
        let size = row.size();
        click_at(
            window,
            slint::LogicalPosition::new(
                origin.x + position.x + size.width / 2.0,
                origin.y - 4.0 + position.y + size.height / 2.0,
            ),
        );
    }

    /// Opens the settings on the AI category.
    fn open_agent_settings(window: &MainWindow) {
        open_dialog(window);
        open_category(window, "AI");
    }

    /// Opens the AI agent dropdown's list.
    fn open_agent_list(window: &MainWindow) {
        open_agent_settings(window);
        click_element(window, &agent_dropdown(window));
        advance(window, 200);
    }

    #[test]
    fn agent_dropdown_starts_at_none_with_installed_agents_enabled() {
        let (window, _, _) = agent_window(UserSettings::default(), &[AiAgent::Claude]);
        assert!(!window.get_agents_loading());
        assert!(!window.get_agent_missing());
        let installed: Vec<bool> = slint::Model::iter(&window.get_agents_installed()).collect();
        let mut expected = [false; AiAgent::ALL.len()];
        expected[0] = true;
        assert_eq!(installed, expected);

        open_agent_list(&window);
        assert_eq!(
            agent_dropdown(&window).accessible_value().as_deref(),
            Some("None")
        );
        let claude = find(&window, "Claude").expect("Claude listed");
        assert_eq!(claude.accessible_enabled(), Some(true));
        let codex = find(&window, "Codex, Not installed").expect("Codex listed as not installed");
        assert_eq!(codex.accessible_enabled(), Some(false));
    }

    #[test]
    fn picking_an_installed_agent_shows_and_saves_it() {
        let (window, writer, store) =
            agent_window(UserSettings::default(), &[AiAgent::Claude, AiAgent::Qwen]);
        open_agent_list(&window);
        // A real mouse click (press + release) on the row.
        click_agent_row(&window, "Qwen");
        assert_eq!(window.get_agent_choice(), crate::ui::AgentChoice::Qwen);
        assert_eq!(
            agent_dropdown(&window).accessible_value().as_deref(),
            Some("Qwen")
        );
        assert_eq!(
            last_saved(&writer, &store).map(|settings| settings.ai_agent),
            Some(Some(AiAgent::Qwen))
        );
    }

    #[test]
    fn agents_that_are_not_installed_cannot_be_picked() {
        let (window, writer, store) = agent_window(UserSettings::default(), &[AiAgent::Claude]);
        open_agent_list(&window);
        click_agent_row(&window, "Gemini, Not installed");
        assert!(
            find(&window, "Gemini, Not installed").is_some(),
            "clicking a disabled row keeps the list open"
        );
        activate(&window, "Gemini, Not installed");
        assert_eq!(window.get_agent_choice(), crate::ui::AgentChoice::None);
        // Even if the UI asked for it, the choice is refused.
        window.invoke_agent_choice_selected(crate::ui::AgentChoice::Gemini);
        assert_eq!(window.get_agent_choice(), crate::ui::AgentChoice::None);
        assert_eq!(last_saved(&writer, &store), None);
    }

    /// The open AI agent list (the popup's menu surface).
    fn agent_list(window: &MainWindow) -> i_slint_backend_testing::ElementHandle {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, "AI agent")
            .find(|element| {
                element.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::List)
            })
            .expect("open agent list")
    }

    /// Whether the row labelled `label` lies entirely inside the open list
    /// (rows scrolled out of view may not be reported at all).
    fn row_in_view(window: &MainWindow, label: &str) -> bool {
        let list = agent_list(window);
        let Some(row) = find(window, label) else {
            return false;
        };
        let top = list.absolute_position().y;
        let bottom = top + list.size().height;
        let row_top = row.absolute_position().y;
        row_top >= top - 0.5 && row_top + row.size().height <= bottom + 0.5
    }

    #[test]
    fn agent_list_shows_eight_rows_and_scrolls_the_rest() {
        let (window, _, _) = agent_window(UserSettings::default(), &[AiAgent::Claude]);
        open_agent_list(&window);
        // Eight 40px rows plus 4px padding above and below.
        assert!((agent_list(&window).size().height - (8.0 * 40.0 + 8.0)).abs() <= 0.5);
        // Rows on the menu surface get its background and receive clicks.
        assert!(row_in_view(&window, "None"));
        assert!(row_in_view(&window, "Amp, Not installed"));
        assert!(!row_in_view(&window, "Cline, Not installed"));
    }

    #[test]
    fn keyboard_reaches_and_scrolls_to_agents_below_the_fold() {
        let (window, writer, store) = agent_window(UserSettings::default(), &[AiAgent::Cline]);
        open_agent_settings(&window);
        click_element(&window, &agent_dropdown(&window));
        // None → Cline, the last agent; every agent in between is skipped.
        press_key(&window, slint::platform::Key::DownArrow);
        assert!(
            row_in_view(&window, "Cline"),
            "highlighted row scrolled into view"
        );
        press_key(&window, slint::platform::Key::Return);
        assert_eq!(window.get_agent_choice(), crate::ui::AgentChoice::Cline);
        assert_eq!(
            last_saved(&writer, &store).map(|settings| settings.ai_agent),
            Some(Some(AiAgent::Cline))
        );
    }

    #[test]
    fn keyboard_skips_agents_that_are_not_installed() {
        let (window, writer, store) =
            agent_window(UserSettings::default(), &[AiAgent::Gemini, AiAgent::Qwen]);
        open_agent_settings(&window);
        let dropdown = agent_dropdown(&window);
        click_element(&window, &dropdown);
        // None → Gemini (Claude and Codex are skipped) → Qwen.
        press_key(&window, slint::platform::Key::DownArrow);
        press_key(&window, slint::platform::Key::DownArrow);
        press_key(&window, slint::platform::Key::Return);
        assert_eq!(window.get_agent_choice(), crate::ui::AgentChoice::Qwen);
        click_element(&window, &agent_dropdown(&window));
        press_key(&window, slint::platform::Key::UpArrow);
        press_key(&window, slint::platform::Key::Return);
        assert_eq!(window.get_agent_choice(), crate::ui::AgentChoice::Gemini);
        assert_eq!(
            last_saved(&writer, &store).map(|settings| settings.ai_agent),
            Some(Some(AiAgent::Gemini))
        );
    }

    #[test]
    fn no_agent_can_be_picked_while_detection_is_pending() {
        let (window, writer, store) = settings_window(UserSettings::default());
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::clone(&writer));
        let agents = AgentDetection::new(
            DetectInstalledAgents::new(Arc::new(FixedAgents([AiAgent::Claude].into()))),
            Rc::new(RepositoryWorker::inline()),
            Rc::new(|_| {}),
            agents_listener(&window, &ui_settings, None, None),
        );
        wire_ai_agent(&window, &ui_settings, &agents);
        assert!(window.get_agents_loading());
        window.invoke_agent_choice_selected(crate::ui::AgentChoice::Claude);
        assert_eq!(window.get_agent_choice(), crate::ui::AgentChoice::None);
        // Turning agent work off is always possible.
        window.invoke_agent_choice_selected(crate::ui::AgentChoice::None);
        assert_eq!(
            last_saved(&writer, &store).map(|settings| settings.ai_agent),
            Some(None)
        );
    }

    #[test]
    fn saved_agent_that_is_no_longer_installed_is_kept_and_flagged() {
        let (window, _, _) = agent_window(
            UserSettings::default().with_ai_agent(Some(AiAgent::Copilot)),
            &[AiAgent::Codex],
        );
        assert_eq!(window.get_agent_choice(), crate::ui::AgentChoice::Copilot);
        assert!(window.get_agent_missing());
        open_agent_settings(&window);
        assert!(has_label(
            &window,
            "The selected agent is not installed. Install it or choose another agent."
        ));
    }

    /// Agent detector counting its runs; reports Codex from the second on.
    #[derive(Default)]
    struct CountingAgents(std::sync::atomic::AtomicUsize);

    impl cherry_git_application::AgentDetector for CountingAgents {
        fn installed_agents(&self) -> std::collections::BTreeSet<AiAgent> {
            let run = self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if run == 0 {
                std::collections::BTreeSet::new()
            } else {
                [AiAgent::Codex].into()
            }
        }
    }

    #[test]
    fn opening_the_settings_detects_agents_again() {
        let (window, writer, _) = settings_window(UserSettings::default());
        let ui_settings = wire_settings(&window, UserSettings::default(), writer);
        let detector = Arc::new(CountingAgents::default());
        let agents = AgentDetection::new(
            DetectInstalledAgents::new(Arc::clone(&detector) as _),
            Rc::new(RepositoryWorker::inline()),
            immediate_spawner(),
            agents_listener(&window, &ui_settings, None, None),
        );
        wire_ai_agent(&window, &ui_settings, &agents);
        agents.refresh();
        assert!(!slint::Model::iter(&window.get_agents_installed()).any(|installed| installed));
        window.invoke_settings_requested();
        assert_eq!(detector.0.load(std::sync::atomic::Ordering::SeqCst), 2);
        let installed: Vec<bool> = slint::Model::iter(&window.get_agents_installed()).collect();
        let mut expected = [false; AiAgent::ALL.len()];
        expected[1] = true;
        assert_eq!(installed, expected);
    }

    // ── Branch menu, switch-branch dialog, and toasts ───────────────────

    /// A shown window with the fixture repository open and branch switching
    /// wired to `checkout`.
    fn branch_window(
        checkout: crate::repository_controller::tests::FixtureCheckout,
    ) -> (
        MainWindow,
        Arc<crate::repository_controller::tests::FixtureCheckout>,
    ) {
        let (window, checkout, _) = branch_window_with_operations(checkout);
        (window, checkout)
    }

    /// [`branch_window`] with the toolbar operations also wired, to the
    /// returned fake.
    fn branch_window_with_operations(
        checkout: crate::repository_controller::tests::FixtureCheckout,
    ) -> (
        MainWindow,
        Arc<crate::repository_controller::tests::FixtureCheckout>,
        Arc<crate::operation_controller::tests::FixtureOperations>,
    ) {
        operations_window(checkout, FixtureGit::default())
    }

    /// [`branch_window_with_operations`] reading the repository from `git`.
    fn operations_window(
        checkout: crate::repository_controller::tests::FixtureCheckout,
        git: FixtureGit,
    ) -> (
        MainWindow,
        Arc<crate::repository_controller::tests::FixtureCheckout>,
        Arc<crate::operation_controller::tests::FixtureOperations>,
    ) {
        use crate::repository_controller::tests::services_with;
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, _) = recording_writer();
        let ui_settings = wire_settings(&window, UserSettings::default(), Rc::new(writer));
        let toolbar = wire_toolbar(&window, |_| {});
        let checkout = Arc::new(checkout);
        let services = services_with(Arc::new(git), Arc::clone(&checkout));
        let controller = RepositoryController::new(ControllerParts {
            window: window.as_weak(),
            services: services.clone(),
            worker: Rc::new(RepositoryWorker::inline()),
            folder_picker: Rc::new(FakePicker::default()),
            spawn: immediate_spawner(),
            clock: Rc::new(|| SystemTime::UNIX_EPOCH),
            state: RepositoryState::default(),
            toolbar: Rc::clone(&toolbar),
            title_bar: Rc::clone(&ui_settings.title_bar),
            avatars: no_avatars(),
        });
        wire_repository(&window, &controller);
        let toasts = ToastController::new(&window);
        wire_toasts(&window, &toasts);
        let branch_switch = BranchSwitchController::new(BranchSwitchParts {
            window: window.as_weak(),
            prepare: services.prepare_branch_switch,
            switch: services.switch_branch,
            repository: Rc::clone(&controller),
            toasts: Rc::clone(&toasts),
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
            toolbar: Rc::clone(&toolbar),
        });
        let fake = crate::operation_controller::tests::FixtureOperations::new();
        let confirmations = Confirmations::new(window.as_weak());
        let conflicts = ConflictController::new(ConflictParts {
            window: window.as_weak(),
            services: crate::operation_controller::tests::conflict_services(&fake),
            repository: Rc::clone(&controller),
            toasts: Rc::clone(&toasts),
            confirmations: Rc::clone(&confirmations),
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
        });
        let operations = OperationController::new(OperationParts {
            window: window.as_weak(),
            services: crate::operation_controller::tests::operation_services(&fake),
            repository: Rc::clone(&controller),
            conflicts,
            confirmations: Rc::clone(&confirmations),
            toasts: Rc::clone(&toasts),
            worker: Rc::new(RepositoryWorker::inline()),
            spawn: immediate_spawner(),
            toolbar: Rc::clone(&toolbar),
            save_picker: Rc::new(crate::operation_controller::tests::FakeSavePicker::default()),
        });
        wire_branch_switch(&window, &branch_switch, &operations);
        wire_operations(&window, &operations, &confirmations);
        wire_commit_actions(&window, &operations, &controller);
        controller.open(fixture_snapshot().root);
        apply_window_frame(&window, FRAMELESS);
        window.show().unwrap();
        window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        (window, checkout, fake)
    }

    #[test]
    fn remotes_section_without_remotes_links_to_the_add_remote_dialog() {
        let mut snapshot = fixture_snapshot();
        snapshot.remotes.clear();
        snapshot.remote_branches.clear();
        let git = FixtureGit {
            snapshot: std::sync::Mutex::new(Some(snapshot)),
            ..FixtureGit::default()
        };
        let (window, _, _) = operations_window(Default::default(), git);
        settle(&window);
        // Shown expanded, with the message and the link.
        assert!(find(&window, "Remotes (0)").is_some());
        assert!(find(&window, "No remotes are set up for this repository.").is_some());
        click_at(&window, center_of(&window, "Add remote…"));
        assert!(window.get_add_remote_open());
        assert_eq!(window.get_add_remote_name(), "origin");
        window.invoke_operation_dialog_cancelled();
        assert!(!window.get_add_remote_open());

        // Collapsing slides the message away, then removes it.
        click_at(&window, center_of(&window, "Remotes (0)"));
        advance(&window, 50);
        assert!(
            find(&window, "Add remote…").is_some(),
            "still sliding closed"
        );
        settle(&window);
        assert!(find(&window, "Add remote…").is_none());
    }

    fn open_branch_menu(window: &MainWindow) {
        click_at(window, center_of(window, "Branch: main"));
    }

    /// The branch menu row labelled `label` (the sidebar has rows with the
    /// same labels, but they are not checkable).
    fn menu_item(
        window: &MainWindow,
        label: &str,
    ) -> Option<i_slint_backend_testing::ElementHandle> {
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(window, label)
            .find(|element| element.accessible_checkable() == Some(true))
    }

    /// Picks the branch menu row labelled `label`.
    fn pick_branch(window: &MainWindow, label: &str) {
        menu_item(window, label)
            .unwrap_or_else(|| panic!("no branch menu row {label:?}"))
            .invoke_accessible_default_action();
    }

    #[test]
    fn checkout_in_a_commit_row_menu_checks_out_that_commit() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let (window, checkout) = branch_window(Default::default());
        let position = center_of(&window, ROW_3_LABEL);
        let slint_window = window.window();
        slint_window.dispatch_event(WindowEvent::PointerMoved { position });
        slint_window.dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Right,
        });
        slint_window.dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Right,
        });
        assert!(find(&window, "Checkout").is_some(), "context menu shown");
        // Negative indexes from the UI are ignored.
        window.invoke_commit_checkout_requested(-1);
        assert!(checkout.calls().is_empty());
        window.invoke_commit_checkout_requested(3);
        let id = &fixture_snapshot().commits[2].id;
        assert_eq!(checkout.calls(), [format!("detach {id}")]);
    }

    #[test]
    fn a_commit_row_menu_offers_every_commit_action_and_routes_them() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let (window, _) = branch_window(Default::default());
        let position = center_of(&window, ROW_3_LABEL);
        let slint_window = window.window();
        slint_window.dispatch_event(WindowEvent::PointerMoved { position });
        slint_window.dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Right,
        });
        slint_window.dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Right,
        });
        for label in [
            "Branch…",
            "Tag…",
            "Bookmark…",
            "Merge…",
            "Rebase…",
            "Cherry Pick",
            "Continue cherry pick",
            "Abort cherry pick",
            "Reset main to this commit",
            "Reverse commit…",
            "Create Patch…",
            "Archive…",
            "Copy",
            "Copy full SHA-1",
        ] {
            assert!(find(&window, label).is_some(), "{label} offered");
        }
        let history = window.global::<HistoryBridge>();
        assert_eq!(history.get_current_branch(), "main");
        assert!(!history.get_cherry_pick_in_progress());
        // Negative indexes from the UI are ignored; others reach the
        // operation controller (Merge… opens the merge dialog).
        history.invoke_commit_action(crate::ui::CommitAction::Merge, -1);
        assert!(!window.get_integrate_open());
        history.invoke_commit_action(crate::ui::CommitAction::Merge, 3);
        assert!(window.get_integrate_open());
        window.invoke_operation_dialog_cancelled();
        history.invoke_commit_action(crate::ui::CommitAction::Tag, 3);
        let dialog = window.global::<crate::ui::CommitDialogBridge>();
        assert!(dialog.get_open());
        dialog.invoke_name_edited("bad name".into());
        assert_eq!(
            dialog.get_problem(),
            crate::ui::CommitNameProblem::InvalidCharacter
        );
        dialog.invoke_cancelled();
        assert!(!dialog.get_open());
        history.invoke_remove_bookmark(-1);
        history.invoke_remove_bookmark(0);
        dialog.invoke_confirmed();
    }

    #[test]
    fn checkout_in_a_sidebar_branch_menu_switches_to_that_branch() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let (window, checkout) = branch_window(Default::default());
        let position = center_of(&window, "fix/rebase-conflict");
        let slint_window = window.window();
        slint_window.dispatch_event(WindowEvent::PointerMoved { position });
        slint_window.dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Right,
        });
        slint_window.dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Right,
        });
        assert!(find(&window, "Checkout").is_some(), "context menu shown");
        // Negative indexes from the UI are ignored.
        window.invoke_branch_checkout_requested(-1);
        assert!(checkout.calls().is_empty());
        window.invoke_branch_checkout_requested(1);
        assert_eq!(checkout.calls(), ["switch fix/rebase-conflict"]);
    }

    #[test]
    fn merge_in_a_sidebar_branch_menu_merges_it_into_the_checked_out_branch() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let (window, _, operations) = branch_window_with_operations(Default::default());
        let position = center_of(&window, "fix/rebase-conflict");
        let slint_window = window.window();
        slint_window.dispatch_event(WindowEvent::PointerMoved { position });
        slint_window.dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Right,
        });
        slint_window.dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Right,
        });
        assert!(
            find(&window, "Merge fix/rebase-conflict into main").is_some(),
            "the menu names both branches"
        );
        // Negative indexes from the UI are ignored.
        window.invoke_branch_merge_requested(-1);
        assert!(operations.calls().is_empty());
        window.invoke_branch_merge_requested(1);
        assert_eq!(
            operations.calls(),
            ["merge fix/rebase-conflict FastForwardIfPossible false"]
        );
    }

    #[test]
    fn delete_in_a_sidebar_branch_menu_asks_then_deletes_the_branch() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let (window, _, operations) = branch_window_with_operations(Default::default());
        let position = center_of(&window, "fix/rebase-conflict");
        let slint_window = window.window();
        slint_window.dispatch_event(WindowEvent::PointerMoved { position });
        slint_window.dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Right,
        });
        slint_window.dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Right,
        });
        assert!(
            find(&window, "Delete fix/rebase-conflict…").is_some(),
            "the menu names the branch"
        );
        window.invoke_branch_delete_requested(-1);
        assert!(!window.get_confirm_open(), "negative indexes are ignored");
        window.invoke_branch_delete_requested(1);
        assert!(window.get_confirm_open());
        assert!(operations.calls().is_empty(), "asks first");
        window.invoke_confirm_accepted(false);
        assert_eq!(
            operations.calls(),
            ["delete-branch fix/rebase-conflict false"]
        );
    }

    #[test]
    fn only_the_checked_out_branch_menu_offers_revealing_the_folder() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let label = if cfg!(target_os = "macos") {
            "Reveal in Finder"
        } else {
            "Reveal in Explorer"
        };
        let (window, _, _) = branch_window_with_operations(Default::default());
        // The checked-out branch's label also says how far it is ahead or
        // behind, so rows are matched on the label's start.
        let right_click = |name: &str| {
            let row = i_slint_backend_testing::ElementHandle::find_by_element_type_name(
                &window,
                "SidebarItemRow",
            )
            .find(|row| {
                row.accessible_label()
                    .is_some_and(|label| label == name || label.starts_with(&format!("{name},")))
            })
            .unwrap_or_else(|| panic!("no sidebar row {name:?}"));
            let position = row.absolute_position();
            let size = row.size();
            let position = slint::LogicalPosition::new(
                position.x + size.width / 2.0,
                position.y + size.height / 2.0,
            );
            let slint_window = window.window();
            slint_window.dispatch_event(WindowEvent::PointerMoved { position });
            slint_window.dispatch_event(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Right,
            });
            slint_window.dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Right,
            });
        };
        right_click("fix/rebase-conflict");
        assert!(find(&window, "Delete fix/rebase-conflict…").is_some());
        assert!(
            find(&window, label).is_none(),
            "other branches do not offer it"
        );
        window
            .window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed {
                text: slint::platform::Key::Escape.into(),
            });
        window
            .window()
            .dispatch_event(slint::platform::WindowEvent::KeyReleased {
                text: slint::platform::Key::Escape.into(),
            });
        right_click(crate::presenters::fixtures::FIXTURE_BRANCH);
        assert!(
            find(&window, label).is_some(),
            "the checked-out branch offers it"
        );
    }

    #[test]
    fn checkout_in_a_remote_branch_menu_creates_a_tracking_branch() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let (window, checkout) = branch_window(Default::default());
        // Remotes starts collapsed while the repository has remotes.
        window.invoke_sidebar_section_toggled(crate::ui::SidebarSectionKind::Remotes);
        advance(&window, 1000);
        let position = center_of(&window, "origin/develop");
        let slint_window = window.window();
        slint_window.dispatch_event(WindowEvent::PointerMoved { position });
        slint_window.dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Right,
        });
        slint_window.dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Right,
        });
        // Negative indexes from the UI are ignored.
        window.invoke_remote_branch_checkout_requested(-1);
        assert!(checkout.calls().is_empty());
        // Choosing the item reaches the remote branch, not a local one.
        assert!(find(&window, "Checkout").is_some(), "context menu shown");
        press_key(&window, slint::platform::Key::DownArrow);
        press_key(&window, slint::platform::Key::Return);
        assert_eq!(checkout.calls(), ["track origin/develop develop"]);
    }

    #[test]
    fn delete_in_a_remote_branch_menu_asks_then_deletes_it_on_the_remote() {
        use slint::platform::{PointerEventButton, WindowEvent};
        let (window, _, operations) = branch_window_with_operations(Default::default());
        // Remotes starts collapsed while the repository has remotes.
        window.invoke_sidebar_section_toggled(crate::ui::SidebarSectionKind::Remotes);
        advance(&window, 1000);
        let position = center_of(&window, "origin/develop");
        let slint_window = window.window();
        slint_window.dispatch_event(WindowEvent::PointerMoved { position });
        slint_window.dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Right,
        });
        slint_window.dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Right,
        });
        assert!(
            find(&window, "Delete origin/develop…").is_some(),
            "the menu names the remote branch"
        );
        window.invoke_remote_branch_delete_requested(-1);
        assert!(!window.get_confirm_open(), "negative indexes are ignored");
        window.invoke_remote_branch_delete_requested(0);
        assert!(window.get_confirm_open());
        window.invoke_confirm_accepted(false);
        assert_eq!(operations.calls(), ["delete-remote origin develop"]);
    }

    fn press(window: &MainWindow, key: slint::platform::Key) {
        type_text(window, &char::from(key).to_string());
    }

    #[test]
    fn push_to_opens_from_the_toolbar_arrow_and_picks_with_the_keyboard() {
        use slint::platform::Key;
        let (window, _) = branch_window(Default::default());
        click_at(&window, center_of(&window, "Push to…"));
        advance(&window, 400);
        let dialog = window.global::<crate::ui::PushToBridge>();
        assert!(dialog.get_open());
        assert!(find(&window, "Push main to…").is_some());
        // Down past the first branch, back up, then Return picks it
        // without pushing.
        press(&window, Key::DownArrow);
        press(&window, Key::DownArrow);
        press(&window, Key::UpArrow);
        press(&window, Key::Return);
        assert_eq!(dialog.get_name(), "develop");
        assert!(dialog.get_open());
        assert!(find(&window, "Updates origin/develop").is_some());
        assert_eq!(
            menu_item(&window, "develop")
                .expect("list row")
                .size()
                .height,
            30.0
        );
        // Typing goes on after the picked name.
        type_text(&window, "2");
        assert_eq!(dialog.get_name(), "develop2");
        press(&window, Key::Escape);
        assert!(!dialog.get_open());
    }

    #[test]
    fn creating_a_remote_branch_asks_and_escape_goes_back_to_typing() {
        use slint::platform::Key;
        let (window, _) = branch_window(Default::default());
        pick_title_menu_entry(&window, "Repository", "Push to…");
        advance(&window, 400);
        let dialog = window.global::<crate::ui::PushToBridge>();
        assert!(dialog.get_open());
        // Replaces the proposed name, which is selected.
        type_text(&window, "new");
        assert_eq!(dialog.get_target(), "origin/new");
        assert!(find(&window, "Creates the new branch origin/new").is_some());
        press(&window, Key::Return);
        advance(&window, 400);
        assert!(dialog.get_create_open());
        assert!(
            find(
                &window,
                "origin/new doesn't exist. Do you want to create it and push main to it?"
            )
            .is_some()
        );
        press(&window, Key::Escape);
        advance(&window, 400);
        assert!(!dialog.get_create_open());
        assert!(dialog.get_open(), "back in the dialog");
        type_text(&window, "3");
        assert_eq!(dialog.get_name(), "new3", "the field has the focus again");
        press(&window, Key::Return);
        advance(&window, 400);
        press(&window, Key::Return);
        advance(&window, 400);
        assert!(!dialog.get_open());
        assert!(!dialog.get_create_open());
        assert!(find(&window, "Pushed main → origin/new3").is_some());
    }

    #[test]
    fn the_tracking_choice_folds_away_for_a_tracked_destination() {
        let (window, _) = branch_window(Default::default());
        window.invoke_toolbar_action_requested(SlintToolbarAction::PushTo);
        advance(&window, 400);
        let dialog = window.global::<crate::ui::PushToBridge>();
        let height = || {
            i_slint_backend_testing::ElementHandle::find_by_element_id(
                &window,
                "PushToDialog::track",
            )
            .next()
            .map(|_| {
                find(&window, "Push main to…")
                    .expect("dialog card")
                    .size()
                    .height
            })
        };
        dialog.set_can_track(true);
        advance(&window, 400);
        let shown = height().expect("checkbox");
        dialog.set_can_track(false);
        advance(&window, 90);
        let folding = find(&window, "Push main to…").unwrap().size().height;
        advance(&window, 400);
        let folded = find(&window, "Push main to…").unwrap().size().height;
        assert!(
            folded < folding && folding < shown,
            "{folded} < {folding} < {shown}"
        );
    }

    #[test]
    fn the_push_arrow_follows_push_and_is_disabled_with_it() {
        let window = shown_window(FRAMELESS);
        let push = button_label(&window, "Push (");
        assert!(center_x(&window, &push) < center_x(&window, "Push to…"));
        assert!(center_x(&window, "Push to…") < center_x(&window, "Merge"));
        let requested = Rc::new(Cell::new(0));
        let count = Rc::clone(&requested);
        window.on_toolbar_action_requested(move |action| {
            assert_eq!(action, SlintToolbarAction::PushTo);
            count.set(count.get() + 1);
        });
        click_at(&window, center_of(&window, "Push to…"));
        assert_eq!(requested.get(), 1);
        window.set_repository_open(false);
        click_at(&window, center_of(&window, "Push to…"));
        assert_eq!(requested.get(), 1);

        window.set_repository_open(true);
        window.invoke_language_choice_selected(SlintLanguageChoice::Hebrew);
        assert!(center_x(&window, "דחיפה אל…") < center_x(&window, "אחזור"));
    }

    #[test]
    fn branch_chip_opens_the_menu_with_local_and_remote_branches() {
        let (window, _) = branch_window(Default::default());
        open_branch_menu(&window);
        assert!(find(&window, "Branch menu").is_some());
        assert!(find(&window, "Find a branch").is_some(), "search field");
        let main = menu_item(&window, "main, ↑1").expect("current branch with ahead count");
        assert_eq!(main.accessible_checked(), Some(true));
        let feature = menu_item(&window, "feature/agent-panel, ↑3 ↓1").expect("local branch");
        assert_eq!(feature.accessible_checked(), Some(false));
        assert!(
            menu_item(&window, "origin/develop").is_some(),
            "remote branch"
        );
    }

    #[test]
    fn typing_in_the_branch_menu_filters_and_return_picks() {
        let (window, checkout) = branch_window(Default::default());
        open_branch_menu(&window);
        for key in "devel".chars() {
            type_text(&window, &key.to_string());
        }
        assert!(menu_item(&window, "origin/develop").is_some());
        assert!(
            menu_item(&window, "feature/agent-panel, ↑3 ↓1").is_none(),
            "filtered out"
        );
        type_text(&window, "\n");
        assert_eq!(checkout.calls(), ["track origin/develop develop"]);
        assert!(find(&window, "Branch menu").is_none(), "menu closed");
    }

    #[test]
    fn arrow_keys_move_between_branches_skipping_titles() {
        let (window, checkout) = branch_window(Default::default());
        open_branch_menu(&window);
        // Down twice: feature/agent-panel, then fix/rebase-conflict.
        type_text(
            &window,
            &char::from(slint::platform::Key::DownArrow).to_string(),
        );
        type_text(
            &window,
            &char::from(slint::platform::Key::DownArrow).to_string(),
        );
        type_text(
            &window,
            &char::from(slint::platform::Key::UpArrow).to_string(),
        );
        type_text(
            &window,
            &char::from(slint::platform::Key::Return).to_string(),
        );
        assert_eq!(checkout.calls(), ["switch feature/agent-panel"]);
    }

    #[test]
    fn escape_closes_the_branch_menu() {
        let (window, checkout) = branch_window(Default::default());
        open_branch_menu(&window);
        type_text(
            &window,
            &char::from(slint::platform::Key::Escape).to_string(),
        );
        assert!(find(&window, "Branch menu").is_none());
        assert!(checkout.calls().is_empty());
    }

    #[test]
    fn switching_shows_a_success_toast_that_fades_away() {
        let (window, _) = branch_window(Default::default());
        open_branch_menu(&window);
        pick_branch(&window, "feature/agent-panel, ↑3 ↓1");
        assert!(find(&window, "Switched to feature/agent-panel").is_some());
        // Still shown just before the auto-dismiss time.
        advance(&window, 4_900);
        assert_eq!(window.get_toasts().row_count(), 1);
        assert!(!window.get_toasts().row_data(0).unwrap().leaving);
        // Then it leaves, and is removed once the exit animation ends.
        advance(&window, 200);
        assert!(window.get_toasts().row_data(0).unwrap().leaving);
        advance(&window, 200);
        assert_eq!(window.get_toasts().row_count(), 0);
        assert!(find(&window, "Switched to feature/agent-panel").is_none());
    }

    #[test]
    fn failed_switch_toast_waits_for_an_action() {
        let checkout = crate::repository_controller::tests::FixtureCheckout::default();
        *checkout.fail.lock().unwrap() = Some("switch");
        let (window, checkout) = branch_window(checkout);
        open_branch_menu(&window);
        pick_branch(&window, "fix/rebase-conflict");
        assert!(find(&window, "Couldn't switch branch").is_some());
        assert!(
            find(&window, "Close notification").is_none(),
            "no close button"
        );
        advance(&window, 20_000);
        assert_eq!(window.get_toasts().row_count(), 1, "never auto-dismissed");
        *checkout.fail.lock().unwrap() = None;
        activate(&window, "Retry");
        assert_eq!(
            checkout.calls(),
            ["switch fix/rebase-conflict", "switch fix/rebase-conflict"]
        );
        assert!(find(&window, "Switched to fix/rebase-conflict").is_some());
    }

    #[test]
    fn error_toast_without_actions_closes_with_its_button() {
        let checkout = crate::repository_controller::tests::FixtureCheckout::default();
        *checkout.fail.lock().unwrap() = Some("status");
        let (window, _) = branch_window(checkout);
        open_branch_menu(&window);
        pick_branch(&window, "origin/develop");
        assert!(find(&window, "Couldn't check your changes").is_some());
        advance(&window, 20_000);
        assert_eq!(window.get_toasts().row_count(), 1, "stays until closed");
        // Regression: the button is a small square at the end edge, not
        // stretched over the text.
        let close = find(&window, "Close notification").expect("close button");
        let card =
            i_slint_backend_testing::ElementHandle::find_by_element_type_name(&window, "Toast")
                .next()
                .expect("toast");
        assert_eq!(close.size().width, 28.0);
        assert_eq!(close.size().height, 26.0);
        let card_end = card.absolute_position().x + card.size().width;
        assert_eq!(
            close.absolute_position().x + close.size().width,
            card_end - 6.0
        );
        activate(&window, "Close notification");
        // The exit timer starts on the next timer update.
        advance(&window, 16);
        advance(&window, 300);
        assert_eq!(window.get_toasts().row_count(), 0);
    }

    #[test]
    fn uncommitted_changes_open_the_dialog_with_its_choices() {
        let checkout = crate::repository_controller::tests::FixtureCheckout {
            changed: vec!["src/app.rs".into()],
            differing: vec!["src/app.rs".into()],
            ..Default::default()
        };
        let (window, checkout) = branch_window(checkout);
        open_branch_menu(&window);
        pick_branch(&window, "release/2.4");
        assert!(window.get_switch_prompt_open());
        assert!(find(&window, "Uncommitted changes").is_some());
        let explanation = "1 changed file would be overwritten by release/2.4. Stash your \
                           changes to switch, or cancel and commit them first.";
        assert!(
            i_slint_backend_testing::ElementHandle::find_by_accessible_label(&window, explanation)
                .next()
                .is_some(),
            "count and branch filled in"
        );
        assert!(
            find(&window, "Switch").is_none(),
            "blocked: no plain switch"
        );
        assert!(find(&window, "Cancel").is_some());
        activate(&window, "Stash & switch");
        assert!(!window.get_switch_prompt_open());
        assert_eq!(
            checkout.calls(),
            ["diff refs/heads/release/2.4", "stash", "switch release/2.4"]
        );
        assert!(find(&window, "Stashed your changes and switched to release/2.4").is_some());
    }

    #[test]
    fn carried_over_changes_can_switch_and_escape_cancels() {
        let checkout = crate::repository_controller::tests::FixtureCheckout {
            changed: vec!["notes.md".into()],
            ..Default::default()
        };
        let (window, checkout) = branch_window(checkout);
        open_branch_menu(&window);
        pick_branch(&window, "release/2.4");
        assert!(find(&window, "Switch").is_some());
        type_text(
            &window,
            &char::from(slint::platform::Key::Escape).to_string(),
        );
        assert!(!window.get_switch_prompt_open());
        open_branch_menu(&window);
        pick_branch(&window, "release/2.4");
        activate(&window, "Switch");
        assert_eq!(
            checkout.calls(),
            [
                "diff refs/heads/release/2.4",
                "diff refs/heads/release/2.4",
                "switch release/2.4"
            ]
        );
    }

    #[test]
    fn toasts_sit_in_the_bottom_end_corner_and_mirror_in_hebrew() {
        let (window, _) = branch_window(Default::default());
        open_branch_menu(&window);
        pick_branch(&window, "feature/agent-panel, ↑3 ↓1");
        advance(&window, 400);
        let label = "Switched to feature/agent-panel";
        let (left, top, width, height) = bounds(&window, label);
        assert!((left + width - (1240.0 - 10.0)).abs() < 0.5, "end edge");
        assert!(
            top + height <= 760.0 - 28.0 - 10.0 + 0.5,
            "above status bar"
        );
        window.invoke_language_choice_selected(SlintLanguageChoice::Hebrew);
        let toast =
            i_slint_backend_testing::ElementHandle::find_by_element_type_name(&window, "Toast")
                .next()
                .expect("toast");
        assert!(
            (toast.absolute_position().x - 10.0).abs() < 0.5,
            "start edge in RTL"
        );
    }

    /// Font catalog fake: fixed installed families; Monaco then Menlo are
    /// the defaults.
    struct FixedFonts(Vec<&'static str>);

    impl cherry_git_application::FontCatalog for FixedFonts {
        fn installed_families(
            &self,
        ) -> Result<Vec<String>, cherry_git_application::FontCatalogError> {
            Ok(self.0.iter().map(|family| (*family).to_owned()).collect())
        }

        fn default_candidates(&self) -> Vec<String> {
            vec!["Monaco".to_owned(), "Menlo".to_owned()]
        }
    }

    /// A settings window with the interface font wired to `families`.
    fn font_window(
        settings: UserSettings,
        families: Vec<&'static str>,
        spawn: LocalSpawner,
    ) -> (MainWindow, Rc<SettingsWriter>, Arc<RecordingStore>) {
        let (window, writer, store) = settings_window(settings.clone());
        let ui_settings = wire_settings(&window, settings, Rc::clone(&writer));
        let fonts = FontController::new(
            ListFonts::new(Arc::new(FixedFonts(families))),
            Rc::new(RepositoryWorker::inline()),
            spawn,
        );
        wire_font(&window, &ui_settings, &fonts);
        (window, writer, store)
    }

    fn picked_font(name: &str) -> cherry_git_domain::FontPreference {
        cherry_git_domain::FontPreference::Family(
            cherry_git_domain::FontFamilyName::parse(name).unwrap(),
        )
    }

    fn font_labels(window: &MainWindow) -> Vec<String> {
        use slint::Model;
        window
            .get_font_items()
            .iter()
            .map(|item| item.label.to_string())
            .collect()
    }

    fn mono_font(window: &MainWindow) -> String {
        window.global::<Theme>().get_font_family_mono().to_string()
    }

    fn window_font(window: &MainWindow) -> String {
        window.global::<Theme>().get_font_family_ui().to_string()
    }

    #[test]
    fn saved_font_shows_selected_once_the_installed_fonts_are_read() {
        let settings = UserSettings::default().with_font(picked_font("Fira Code"));
        let (window, _writer, _store) =
            font_window(settings, vec!["Menlo", "Fira Code"], immediate_spawner());
        assert_eq!(window_font(&window), "Fira Code");
        assert_eq!(
            font_labels(&window),
            vec!["System font", "Fira Code", "Menlo"]
        );
        assert_eq!(window.get_font_index(), 1);
        assert!(!window.get_fonts_loading());
        assert!(!window.get_fonts_failed());
    }

    #[test]
    fn picking_a_font_applies_and_saves_it() {
        let (window, writer, store) = font_window(
            UserSettings::default(),
            vec!["Fira Code", "Menlo"],
            immediate_spawner(),
        );
        assert_eq!(window_font(&window), "", "the system font by default");
        assert_eq!(mono_font(&window), "Menlo", "code falls back to Menlo");

        window.invoke_font_selected(0);
        assert_eq!(window_font(&window), "");
        assert_eq!(window.get_font_index(), 0);

        window.invoke_font_selected(1);
        assert_eq!(window_font(&window), "Fira Code");
        assert_eq!(
            mono_font(&window),
            "Menlo",
            "code keeps the monospace default"
        );
        assert_eq!(window.get_font_index(), 1);

        // Outside the list: nothing changes.
        window.invoke_font_selected(7);
        assert_eq!(window_font(&window), "Fira Code");
        assert_eq!(window.get_font_index(), 1);
        assert_eq!(
            last_saved(&writer, &store).unwrap().font,
            picked_font("Fira Code")
        );
    }

    #[test]
    fn missing_saved_font_shows_the_system_font_but_stays_saved() {
        let pending = Rc::new(RefCell::new(Vec::new()));
        let queue = Rc::clone(&pending);
        let spawn: LocalSpawner = Rc::new(move |future| queue.borrow_mut().push(future));
        let settings = UserSettings::default().with_font(picked_font("Gone Mono"));
        let (window, writer, store) = font_window(settings, vec!["Monaco"], spawn);

        // Before the scan: the pick is used as is and the list waits.
        assert_eq!(window_font(&window), "Gone Mono");
        assert!(window.get_fonts_loading());
        assert_eq!(font_labels(&window), vec!["System font"]);

        let scan = pending.borrow_mut().pop().unwrap();
        immediate_spawner()(scan);
        assert_eq!(window_font(&window), "", "falls back to the system font");
        assert_eq!(window.get_font_index(), 0);
        assert!(!window.get_fonts_loading());
        assert_eq!(last_saved(&writer, &store), None, "nothing was changed");
    }

    #[test]
    fn font_list_default_item_follows_the_language() {
        let (window, _writer, _store) =
            font_window(UserSettings::default(), vec!["Monaco"], immediate_spawner());
        window.invoke_language_choice_selected(SlintLanguageChoice::Hebrew);
        assert_eq!(font_labels(&window)[0], "גופן המערכת");
        window.invoke_language_choice_selected(SlintLanguageChoice::EnglishUs);
        assert_eq!(font_labels(&window)[0], "System font");
    }
}
