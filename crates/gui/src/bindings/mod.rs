//! Rust ⇄ Slint boundary: converts view models into Slint properties and
//! Slint values back into view-model types.

mod home;
mod title_bar;
mod toolbar;
mod window_frame;

pub(crate) use home::apply_home;
pub(crate) use title_bar::{apply_title_bar, layout_from_slint, perform_window_action};
pub(crate) use toolbar::{apply_toolbar, toolbar_action_from_slint};
pub(crate) use window_frame::apply_window_frame;
