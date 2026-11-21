//! UI-friendly models, free of Slint and domain types.

pub mod home;
pub mod status_bar;
pub mod title_bar;
pub mod toolbar;
pub mod window_frame;

pub use home::HomeViewModel;
pub use status_bar::StatusBarViewModel;
pub use title_bar::{LayoutMode, ThemeMode, TitleBarViewModel, WindowAction};
pub use toolbar::{ToolbarAction, ToolbarViewModel};
pub use window_frame::WindowFrame;
