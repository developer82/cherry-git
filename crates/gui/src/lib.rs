//! Presentation layer: Slint UI, presenters, and view models.
//!
//! Depends on `application` and `domain` only — never on concrete
//! infrastructure. Business logic stays in the application layer.

mod app;
mod bindings;
pub mod presenters;
mod settings_writer;
pub mod view_models;

pub use app::{ActivationListener, ActivationSource, GuiError, run};
pub use view_models::WindowFrame;

// Generated Slint code. Kept private; exposed only through `bindings`.
mod ui {
    slint::include_modules!();
}
