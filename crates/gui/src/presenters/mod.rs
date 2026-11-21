//! Presenters convert application results into view models.

pub mod home;
pub mod title_bar;

pub use home::present_greeting;
pub use title_bar::{mock_title_bar, select_layout, toggle_theme};
