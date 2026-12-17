//! Domain layer: entities, value objects, and invariants.
//!
//! This crate must stay independent of Slint, the filesystem, OS APIs,
//! and any async runtime.

pub mod entities;
pub mod errors;
pub mod services;
pub mod value_objects;

pub use entities::about::{
    AppMetadata, BuildInfo, LicenseText, LinkKind, ProjectLinks, ReleaseNotes, SystemInfo,
    ThirdPartyComponent, component_matches, sort_release_notes,
};
pub use entities::bookmarks::{
    Bookmark, BookmarkNameProblem, Bookmarks, MAX_BOOKMARK_NAME_CHARS, bookmark_name,
};
pub use entities::branch_profiles::{
    BRANCH_PROFILE_SECTION, BranchProfile, BranchProfileError, BranchProfileProblem,
    BranchProfiles, MAX_PROFILE_NAME_CHARS, MAX_PROFILE_SUBJECT_CHARS, ProfileColor, ProfileIcon,
};
pub use entities::change_details::{
    ChangeDetails, ChangeKind, ChangeTarget, DiffLine, DiffLineKind, FileChange,
};
pub use entities::conflict::{
    ConflictDocument, ConflictHunk, ConflictKind, ConflictParseError, ConflictSegment,
    ConflictedFile, HunkChoice,
};
pub use entities::description_links::{
    DESCRIPTION_LINK_SECTION, DescriptionLink, DescriptionLinkError, DescriptionLinkProblem,
    DescriptionLinks, LINK_VALUE_PLACEHOLDER, LinkSpan, MAX_LINK_NAME_CHARS,
    MAX_LINK_PATTERN_CHARS, MAX_LINK_URL_CHARS, MAX_LINKS_PER_TEXT,
};
pub use entities::file_history::{
    BlameLine, FileComparison, FileHistoryEntry, FileRevision, FileSide, is_safe_revision,
};
pub use entities::file_tree::{FileTreeChange, FileTreeEntry, annotate_files};
pub use entities::insights::{
    BlameRecord, BlobRecord, BranchRecord, CommitRecord, FileStat, Identity, InsightData,
    LatestTag, ObjectStats, SignatureState, TagRecord, TrackedFile,
};
pub use entities::recent_repositories::{
    MAX_RECENT_REPOSITORIES, RecentRepositories, repository_display_name,
};
pub use entities::release::{PendingUpdate, Release, ReleaseAsset, UpdateCandidate};
pub use entities::repository::{
    AheadBehind, Commit, Head, LineCounts, LocalBranch, RemoteBranch, RepositorySnapshot, Stash,
    Submodule, Tag, UpstreamState, WorkingTreeStatus, Worktree,
};
pub use entities::tag_folders::{
    FolderNameProblem, FolderPath, MAX_FOLDER_DEPTH, MAX_FOLDER_NAME_CHARS, TagFolder,
    TagFolderError, TagFolderTree, validate_folder_name,
};
pub use entities::user_settings::UserSettings;
pub use entities::working_tree::{
    COMMIT_HISTORY_LIMIT, COMMIT_SUMMARY_SOFT_LIMIT, ChangeSide, CommitMessage, CommitMessageError,
    EntryState, HunkAction, HunkId, WorkingDiff, WorkingTreeChanges, WorkingTreeEntry,
    summary_length,
};
pub use errors::DomainError;
pub use services::agent_chat::answer::{
    ChatAnswer, MAX_SUGGESTION_CHARS, MAX_SUGGESTIONS, parse_chat_answer,
};
pub use services::agent_chat::context::{
    ChangeMaterial, ContextItem, ContextRenderer, FileDiff, MAX_DIFF_LINES_PER_ITEM,
    MAX_DIFF_LINES_TOTAL,
};
pub use services::agent_chat::interactive::needs_terminal;
pub use services::agent_chat::markdown::{
    Block, NoRefs, RefLookup, Span, SpanStyle, parse_inline, parse_markdown,
};
pub use services::agent_chat::prompt::{ChatPromptContext, ChatRequest, build_chat_prompt};
pub use services::agent_chat::read_only::is_read_only;
pub use services::agent_chat::suggestions::{
    ChatSignals, MAX_QUICK_PROMPTS, QuickPrompt, quick_prompts,
};
pub use services::agent_chat::transcript::{
    ChatTranscript, ChatTurn, CommandResult, MAX_RESULT_OUTPUT_CHARS, MAX_TITLE_CHARS, MAX_TURNS,
    PROMPT_TRANSCRIPT_BUDGET, tail_chars,
};
pub use services::avatar::{
    AvatarSource, CachedAvatarKind, FOUND_AVATAR_TTL, GitHubNoreply, MISSING_AVATAR_TTL,
    RemoteHost, avatar_sources, favicon_domain, github_noreply, is_cached_avatar_fresh,
    normalize_email,
};
pub use services::commit_graph::{
    GraphCommit, GraphEdge, GraphRow, branch_owners, layout_commit_graph, reachable_from,
};
pub use services::commit_link::{
    WebRef, commit_web_url, file_web_url, file_web_url_at, split_remote_branch,
};
pub use services::commit_message_draft::{
    DraftContext, DraftFile, DraftSource, MAX_DRAFT_DIFF_CHARS, MAX_DRAFT_DIFF_FILES,
    MAX_STYLE_SUBJECTS, build_draft_prompt, parse_draft,
};
pub use services::contrast::{TextTone, contrast_ratio, readable_text_tone, relative_luminance};
pub use services::default_font::choose_default_font;
pub use services::file_entries::{
    EntryNameProblem, check_entry_name, copy_destination, copy_name, entry_name, is_same_or_inside,
    join_entry, parent_folder, same_name_ignoring_case,
};
pub use services::file_history::{
    BLAME_AGE_LEVELS, blame_age_level, format_date, previous_revision,
};
pub use services::file_timeline::{
    MAX_TIMELINE_LANES, MIN_DOT_FRACTION, Timeline, TimelineLane, TimelinePoint, TimelineRange,
    TimelineTick, layout_timeline,
};
pub use services::insights::calendar::{CivilDate, LocalTime, civil_from_days};
pub use services::insights::{DashboardReport, ReportWindow, build_report};
pub use services::line_changes::{LineChanges, LineMark, line_changes};
pub use services::readme::{
    MAX_README_BYTES, README_FILE_NAMES, ReadmeBlock, ReadmeDocument, ReadmeInline, ReadmeSpan,
    ReadmeSpanStyle, is_web_link, parse_readme,
};
pub use services::system_report::format_system_report;
pub use services::terminal_assist::answer::{AssistAnswer, MAX_STEPS, SuggestedStep, parse_answer};
pub use services::terminal_assist::input::{assist_request, typed_input};
pub use services::terminal_assist::prompt::{
    AssistContext, AssistExchange, build_prompt, describe_repository,
};
pub use services::terminal_assist::redact::{REDACTED, redact_secrets};
pub use services::terminal_assist::risk::{CommandRisk, DestructiveReason, classify_risk};
pub use services::terminal_input::{
    KeyModifiers, MouseAction, MouseButton, MouseInput, TerminalKey, WheelDirection, encode_key,
    encode_mouse, encode_paste,
};
pub use services::text_diff::{
    DIFF_CONTEXT_LINES, MAX_TEXT_DIFF_LINES, added_text_diff, text_diff,
};
pub use services::update_selection::{
    CHECKSUMS_ASSET_NAME, UpdateArch, UpdateOs, UpdateTarget, asset_name, decode_sha256,
    encode_sha256, parse_sha256sums, select_update,
};
pub use services::window_placement::{
    DEFAULT_DISPLAY_FRACTION, MIN_VISIBLE_TITLE_AREA, initial_window_geometry,
};
pub use value_objects::agent_run::{
    AGENT_QUIET_AFTER, AgentHookEvent, AgentRunState, AgentSignal, AgentTracker,
};
pub use value_objects::ai_agent::{AgentHookSupport, AiAgent};
pub use value_objects::app_version::{AppVersion, AppVersionError};
pub use value_objects::auto_fetch_interval::AutoFetchInterval;
pub use value_objects::avatar_photo::AvatarPhoto;
pub use value_objects::branch_layout::BranchLayout;
pub use value_objects::branch_name::{BranchName, BranchNameError};
pub use value_objects::branch_target::{BranchTarget, SwitchKind, SwitchMode};
pub use value_objects::clone_directory::{CloneDirectoryName, CloneDirectoryNameError};
pub use value_objects::code_language::language_for_path;
pub use value_objects::day_period::{DayPeriod, first_name, first_usable_name};
pub use value_objects::diff_view::{DiffContext, DiffLayout, DiffViewPreference};
pub use value_objects::editor_config::{
    Charset, DEFAULT_EDITOR_CONFIG, DEFAULT_TAB_WIDTH, EDITOR_CONFIG_FILE_NAME, EditorConfigFile,
    EditorProperty, EditorRules, EditorValueError, EndOfLine, IndentStyle, LocatedEditorConfig,
    resolve_rules,
};
pub use value_objects::file_history_view::{FileHistoryPreference, FileHistoryView};
pub use value_objects::font_preference::{
    FontFamilyName, FontFamilyNameError, FontPreference, MAX_FONT_FAMILY_CHARS,
};
pub use value_objects::glob::Glob;
pub use value_objects::insight_range::{BucketSize, InsightRange};
pub use value_objects::language::{Language, TextDirection};
pub use value_objects::media::{MAX_PREVIEW_BYTES, MediaFile, MediaKind, MediaType, is_media_path};
pub use value_objects::operations::{
    ArchiveFormat, ConflictSide, InProgressOperation, MergeMode, PullStrategy, ResetMode,
    choose_push_remote,
};
pub use value_objects::panel_sizes::{MAX_PANEL_SIZE, PANEL_SHARE_SCALE, PanelSizes};
pub use value_objects::remote::{RemoteName, RemoteUrl, RemoteUrlError};
pub use value_objects::repository_icon::{
    CropRect, IconFraming, IconView, MAX_ICON_ZOOM, REPOSITORY_ICON_FILE_NAME, REPOSITORY_ICON_SIZE,
};
pub use value_objects::shared_git_setting::{
    CHERRY_GIT_SECTION_PREFIX, DEFAULT_SHARED_GITCONFIG, KeyClass, SHARED_GITCONFIG_FILE_NAME,
    SHARED_GITCONFIG_INCLUDE_PATH, SettingGroup, SettingKind, SharedGitSetting, SharedValueError,
    classify_key,
};
pub use value_objects::shell_kind::ShellKind;
pub use value_objects::startup_view::StartupView;
pub use value_objects::syntax::{HighlightedLine, SyntaxSpan, SyntaxStyle};
pub use value_objects::tag_name::TagName;
pub use value_objects::terminal_assist::{
    AssistTrigger, AssistTriggerError, RepoAccess, TerminalAssistSettings,
};
pub use value_objects::terminal_screen::{
    CellStyle, CursorPosition, MouseEncoding, MouseReporting, MouseTracking, PromptPhase,
    PromptState, StyledRun, TerminalColor, TerminalRow, TerminalScreen,
};
pub use value_objects::terminal_selection::{GridPoint, TerminalSelection, word_at};
pub use value_objects::terminal_size::TerminalSize;
pub use value_objects::text_document::{
    LineEnding, MAX_EDITABLE_BYTES, TextDocument, TextDocumentError,
};
pub use value_objects::text_edit::{TextEdit, apply_text_edits, utf16_length};
pub use value_objects::theme_preference::ThemePreference;
pub use value_objects::window_geometry::{
    Display, ScreenPoint, ScreenRect, WindowGeometry, WindowObservation,
};
