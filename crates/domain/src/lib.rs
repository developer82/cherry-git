//! Domain layer: entities, value objects, and invariants.
//!
//! This crate must stay independent of Slint, the filesystem, OS APIs,
//! and any async runtime.

pub mod entities;
pub mod errors;
pub mod services;
pub mod value_objects;

pub use entities::change_details::{
    ChangeDetails, ChangeKind, ChangeTarget, DiffLine, DiffLineKind, FileChange,
};
pub use entities::conflict::{
    ConflictDocument, ConflictHunk, ConflictKind, ConflictParseError, ConflictSegment,
    ConflictedFile, HunkChoice,
};
pub use entities::recent_repositories::{
    MAX_RECENT_REPOSITORIES, RecentRepositories, repository_display_name,
};
pub use entities::repository::{
    AheadBehind, Commit, Head, LocalBranch, RemoteBranch, RepositorySnapshot, Stash, Submodule,
    Tag, UpstreamState, WorkingTreeStatus, Worktree,
};
pub use entities::user_settings::UserSettings;
pub use errors::DomainError;
pub use services::avatar::{
    AvatarSource, CachedAvatarKind, FOUND_AVATAR_TTL, GitHubNoreply, MISSING_AVATAR_TTL,
    RemoteHost, avatar_sources, favicon_domain, github_noreply, is_cached_avatar_fresh,
    normalize_email,
};
pub use services::commit_graph::{GraphCommit, GraphEdge, GraphRow, layout_commit_graph};
pub use services::terminal_input::{KeyModifiers, TerminalKey, encode_key, encode_paste};
pub use value_objects::ai_agent::AiAgent;
pub use value_objects::avatar_photo::AvatarPhoto;
pub use value_objects::branch_name::{BranchName, BranchNameError};
pub use value_objects::branch_target::{BranchTarget, SwitchKind, SwitchMode};
pub use value_objects::day_period::{DayPeriod, first_name, first_usable_name};
pub use value_objects::language::{Language, TextDirection};
pub use value_objects::operations::{
    ConflictSide, InProgressOperation, MergeMode, PullStrategy, choose_push_remote,
};
pub use value_objects::startup_view::StartupView;
pub use value_objects::terminal_screen::{
    CellStyle, CursorPosition, StyledRun, TerminalColor, TerminalRow, TerminalScreen,
};
pub use value_objects::terminal_size::TerminalSize;
pub use value_objects::theme_preference::ThemePreference;
