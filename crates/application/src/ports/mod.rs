//! Ports: capabilities the application requires from the outside world.

pub mod agent_detector;
pub mod app_cache;
pub mod avatar_cache;
pub mod avatar_provider;
pub mod branch_checkout;
pub mod cancellation;
pub mod chat_store;
pub mod clipboard;
pub mod command_runner;
pub mod conflict_resolution;
pub mod credential_prompt;
pub mod disk_usage;
pub mod folder_picker;
pub mod font_catalog;
pub mod git_activity;
pub mod git_repository;
pub mod local_clock;
pub mod recent_repositories_store;
pub mod remote_sync;
pub mod repository_operations;
pub mod settings_store;
pub mod terminal;
pub mod terminal_assistant;
pub mod user_identity;
pub mod wall_clock;
