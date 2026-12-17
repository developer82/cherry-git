//! UI-friendly models, free of Slint and domain types.

pub mod about;
pub mod agent;
pub mod branch_menu;
pub mod branch_profiles;
pub mod changes;
pub mod commit_detail;
pub mod conflicts;
pub mod dashboard;
pub mod description_links;
pub mod file_editor;
pub mod file_explorer;
pub mod file_view;
pub mod history;
pub mod operations;
pub mod readme;
pub mod recent_history;
pub mod repository_icon;
pub mod repository_settings;
pub mod settings;
pub mod sidebar;
pub mod status_bar;
pub mod storage;
pub mod terminal;
pub mod terminal_assist;
pub mod title_bar;
pub mod toast;
pub mod toolbar;
pub mod update;
pub mod window_frame;

pub use about::{
    AboutLinkKind, AboutLinkView, AboutStatus, AboutUpdateState, AboutUpdateView, AboutViewModel,
    LicenseRowView,
};
pub use agent::{
    ActivityKind, ActivityView, ChatAge, ChatAvailability, ChatBlockKind, ChatBlockView,
    ChatEntryKind, ChatEntryView, ChatErrorView, ChatPanelView, ChatSessionRowView,
    ChatSessionsView, ChatStatusView, ChatStepView, ChipKind, ChipView, StepStateView,
    SuggestionKind, SuggestionView,
};
pub use branch_menu::{BranchMenuRow, BranchMenuRowKind, BranchMenuViewModel};
pub use branch_profiles::{ProfileBadge, ProfileDraftView, ProfileRow};
pub use changes::{
    ChangeList, ChangeRow, ChangeStatus, ChangesLoad, ChangesViewModel, CommitBlock, CommitKind,
    DiffPane, DraftBlock,
};
pub use commit_detail::{
    CommitDetailViewModel, DiffEditorNotes, DiffLine, DiffLineKind, FileChange, FileStatus,
    SplitDiffCell, SplitDiffRow,
};
pub use conflicts::{
    ConflictFileKind, ConflictFileRow, ConflictHunkView, ConflictResolverViewModel, HunkChoiceView,
};
pub use dashboard::{
    CHART_VIEWBOX, ChartBucket, ChartPoint, DashboardLoad, DashboardSummary, DashboardViewModel,
    Gauge, HeatCell, InsightRow, Kpi, MonthMark, OwnershipState, Segment, Trend, WorkingCopyFacts,
};
pub use description_links::{DescriptionLinkRow, LinkDraftView, LinkPreview};
pub use file_editor::{
    CodeLine, CodeRun, CodeView, EditorLoad, EditorPrompt, EditorTabView, FileEditorViewModel,
    LineChangeMark,
};
pub use file_explorer::{
    FileExplorerViewModel, FileTreeAction, FileTreeLoad, FileTreeRow, RemoteUrlDialog,
};
pub use file_view::{
    BlameRowView, FileViewLoad, FileViewMode, FileViewProblem, FileViewViewModel, HistoryRowView,
    PickerItemView, PickerKind, PickerSection, PickerView, SideKind, SideLabel, TimelineLaneView,
    TimelinePointView, TimelineTickView,
};
pub use history::{
    BranchLabel, CommitRow, CommitRowKind, GraphCell, GraphNodeStyle, GraphStroke, HistoryFilter,
    HistoryViewModel, LaneEdge, MessagePart, RefBadge, RefKind,
};
pub use operations::{
    AddRemoteViewModel, BranchBase, BranchNameProblem, CommitAction, CommitDialogKind,
    CommitDialogViewModel, CommitNameProblem, ConfirmKind, CreateBranchViewModel,
    CredentialPromptKind, CredentialViewModel, IntegrateDialogViewModel, IntegrateKind,
    OperationBannerViewModel, OperationKind, PushToViewModel, RemoteProblem, StashDialogViewModel,
    ToolbarActionStates,
};
pub use readme::{
    ReadmeBlockKind, ReadmeBlockView, ReadmeLoad, ReadmeTableRowView, ReadmeViewModel,
};
pub use recent_history::{RecentHistoryRow, RecentHistoryView};
pub use repository_icon::IconEditorView;
pub use repository_settings::{
    FolderDialogKind, FolderNameProblemView, RepoBanner, RepoSettingKey, RepoSettingRow,
    RepositorySettingsView, UnreviewedKeyView,
};
pub use settings::{
    AgentAvailability, AgentChoice, FontChoices, LanguageChoice, RepoAccessChoice,
    SettingsCategory, SettingsViewModel, StartupChoice, TerminalAssistChoices, ThemeChoice,
};
pub use sidebar::{
    RecentRepositoryItem, RepositoryErrorKind, RepositoryErrorView, SidebarItem, SidebarItemKind,
    SidebarSection, SidebarSectionKind, SidebarTint, SidebarViewModel, SyncAge, WorkingChanges,
    WorkspaceItem, WorkspaceKind,
};
pub use status_bar::{RepositorySizeViewModel, SizeMetric, StatusBarViewModel};
pub use storage::{CacheKind, CacheUsageItem, DisplaySize, SizeUnit, StorageViewModel};
pub use terminal::{
    AgentChoiceView, AgentLaunchModeView, AgentLauncherView, AgentStopKindView, AgentStopRowView,
    AgentStopView, AgentTabStateView, AgentUnavailableView, CellGlyph, PointerAction,
    SessionTabView, TerminalColorView, TerminalCursorView, TerminalLine, TerminalLineKind,
    TerminalRowView, TerminalRunView, TerminalScreenViewModel, TerminalStatusView, TerminalTabView,
};
pub use terminal_assist::{
    AssistCardKind, AssistCardView, AssistErrorView, AssistHintView, AssistStepView, StepRiskView,
};
pub use title_bar::{LayoutMode, ThemeMode, TitleBarViewModel, WindowAction};
pub use toast::{ToastActionKind, ToastIcon, ToastMessage, ToastViewModel};
pub use toolbar::{ToolbarAction, ToolbarViewModel};
pub use update::{UpdateIndicator, UpdateStatusViewModel};
pub use window_frame::{MenuBarPlacement, WindowFrame};
