//! Window lifecycle and background-work coordination.
//!
//! Thread ownership: `MainWindow` and all Slint models live on the thread
//! that calls [`run`] (the UI thread), as does the title bar state.
//! Application queries run on a worker thread; results return via
//! `slint::invoke_from_event_loop`. User settings are saved on the
//! `settings-writer` thread (see [`SettingsWriter`]); the current settings
//! value is owned by the UI-thread title bar callbacks.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::thread;

use cherry_git_application::{GetGreeting, SaveSettings};
use cherry_git_domain::UserSettings;
use slint::ComponentHandle;
use thiserror::Error;

use crate::bindings::{
    apply_home, apply_status_bar, apply_title_bar, apply_toolbar, apply_window_frame,
    layout_from_slint, perform_window_action, toolbar_action_from_slint,
};
use crate::presenters::{
    handle_mock_action, initial_theme, mock_status_bar, mock_title_bar, mock_toolbar,
    present_greeting, select_layout, theme_preference, toggle_agent, toggle_terminal, toggle_theme,
};
use crate::settings_writer::SettingsWriter;
use crate::ui::{MainWindow, Theme};
use crate::view_models::{HomeViewModel, WindowAction, WindowFrame};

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

/// Receives window activation changes: `true` when the window becomes the
/// active (focused) window, `false` when it stops being active.
pub type ActivationListener = Box<dyn Fn(bool)>;

/// Connects a platform source of window activation events to a window.
/// Called once, on the UI thread, right after the window is created.
pub type ActivationSource = Box<dyn FnOnce(&slint::Window, ActivationListener)>;

/// Creates the main window, loads data in the background, and runs the
/// event loop until the window is closed.
///
/// `settings` are the user's saved settings, applied before the window is
/// shown; changes are saved in the background with `save_settings`.
///
/// # Errors
///
/// Returns [`GuiError`] if the window cannot be created or the event loop fails.
pub fn run(
    get_greeting: GetGreeting,
    settings: UserSettings,
    save_settings: SaveSettings,
    frame: WindowFrame,
    activation: ActivationSource,
) -> Result<(), GuiError> {
    let settings_writer = Rc::new(SettingsWriter::spawn(save_settings).map_err(GuiError::Worker)?);
    let window = MainWindow::new()?;
    apply_window_frame(&window, frame);
    apply_home(&window, &HomeViewModel::Loading);
    wire_title_bar(&window, settings, Rc::clone(&settings_writer));
    wire_toolbar(&window);
    apply_status_bar(&window, &mock_status_bar());
    wire_activation(&window, activation);

    let weak_window = window.as_weak();
    let worker = thread::Builder::new()
        .name("greeting-loader".to_owned())
        .spawn(move || {
            let view_model = present_greeting(get_greeting.execute());
            let dispatched = slint::invoke_from_event_loop(move || {
                if let Some(window) = weak_window.upgrade() {
                    apply_home(&window, &view_model);
                }
            });
            if let Err(error) = dispatched {
                // The event loop has already quit (e.g. window closed early).
                tracing::warn!(%error, "could not deliver greeting to UI");
            }
        })
        .map_err(GuiError::Worker)?;

    let result = window.run();

    // Write any settings still queued before the process exits.
    settings_writer.finish();
    if worker.join().is_err() {
        tracing::error!("greeting loader thread panicked");
    }
    result.map_err(GuiError::from)
}

/// Seeds the title bar (mock data, saved theme or OS color scheme) and
/// connects its callbacks. Theme changes are saved through `settings_writer`.
///
/// The state lives in an `Rc<RefCell<_>>` owned by the UI-thread callbacks;
/// closures hold only weak window handles, so no reference cycle is created.
fn wire_title_bar(
    window: &MainWindow,
    settings: UserSettings,
    settings_writer: Rc<SettingsWriter>,
) {
    let os_dark = window.global::<Theme>().get_dark();
    let theme = initial_theme(settings.theme, os_dark);
    if settings.theme.is_explicit() {
        // Pin the saved scheme so it no longer follows OS scheme changes.
        window.invoke_set_color_scheme(theme.is_dark());
    }
    let state = Rc::new(RefCell::new(mock_title_bar(theme)));
    apply_title_bar(window, &state.borrow());

    let weak = window.as_weak();
    let theme_state = Rc::clone(&state);
    let settings = Cell::new(settings);
    window.on_toggle_theme_requested(move || {
        if let Some(window) = weak.upgrade() {
            let mut view_model = theme_state.borrow_mut();
            toggle_theme(&mut view_model);
            apply_title_bar(&window, &view_model);
            settings.set(
                settings
                    .get()
                    .with_theme(theme_preference(view_model.theme)),
            );
            settings_writer.save(settings.get());
        }
    });

    let weak = window.as_weak();
    window.on_layout_selected(move |layout| {
        if let Some(window) = weak.upgrade() {
            let mut view_model = state.borrow_mut();
            select_layout(&mut view_model, layout_from_slint(layout));
            apply_title_bar(&window, &view_model);
        }
    });

    window.on_close_requested(window_action_handler(window, WindowAction::Close));
    window.on_minimize_requested(window_action_handler(window, WindowAction::Minimize));
    window
        .on_toggle_maximize_requested(window_action_handler(window, WindowAction::ToggleMaximize));
}

/// Seeds the toolbar with mock data and connects its callbacks. Repository
/// actions are mocks (logged only); the panel toggles update toolbar state.
///
/// The state lives in an `Rc<RefCell<_>>` owned by the UI-thread callbacks.
fn wire_toolbar(window: &MainWindow) {
    let state = Rc::new(RefCell::new(mock_toolbar()));
    apply_toolbar(window, &state.borrow());

    window.on_toolbar_action_requested(|action| {
        handle_mock_action(toolbar_action_from_slint(action));
    });

    let weak = window.as_weak();
    let terminal_state = Rc::clone(&state);
    window.on_toggle_terminal_requested(move || {
        if let Some(window) = weak.upgrade() {
            let mut view_model = terminal_state.borrow_mut();
            toggle_terminal(&mut view_model);
            apply_toolbar(&window, &view_model);
        }
    });

    let weak = window.as_weak();
    window.on_toggle_agent_requested(move || {
        if let Some(window) = weak.upgrade() {
            let mut view_model = state.borrow_mut();
            toggle_agent(&mut view_model);
            apply_toolbar(&window, &view_model);
        }
    });
}

/// Mirrors OS window activation into the UI (inactive windows show grayed
/// window controls).
fn wire_activation(window: &MainWindow, activation: ActivationSource) {
    let weak = window.as_weak();
    activation(
        window.window(),
        Box::new(move |active| {
            if let Some(window) = weak.upgrade() {
                window.set_window_active(active);
            }
        }),
    );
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
    use crate::presenters::status_bar::{MOCK_CHANGED_FILES, MOCK_STAGED_FILES};
    use crate::presenters::title_bar::MOCK_REPO_NAME;
    use crate::presenters::toolbar::{MOCK_BRANCH_NAME, MOCK_UNPUSHED_COMMITS};
    use crate::settings_writer::tests::recording_writer;
    use crate::ui::{LayoutMode as SlintLayoutMode, ToolbarAction as SlintToolbarAction};

    /// Creates a window on the headless testing backend (one per test thread)
    /// with title bar wired to `settings`; returns the settings writer too.
    fn window_with_settings(settings: UserSettings) -> (MainWindow, Rc<SettingsWriter>) {
        i_slint_backend_testing::init_no_event_loop();
        let window = MainWindow::new().unwrap();
        let (writer, _) = recording_writer();
        let writer = Rc::new(writer);
        wire_title_bar(&window, settings, Rc::clone(&writer));
        wire_toolbar(&window);
        apply_status_bar(&window, &mock_status_bar());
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
        wire_title_bar(&window, start, Rc::clone(&writer));

        window.invoke_toggle_theme_requested();
        writer.finish();

        assert_eq!(
            store.saved.lock().unwrap().last(),
            Some(&start.with_theme(ThemePreference::Dark))
        );
    }

    #[test]
    fn activation_events_update_window_active_state() {
        let window = test_window();
        assert!(window.get_window_active(), "windows start active");

        let listener = std::rc::Rc::new(RefCell::new(None::<ActivationListener>));
        let slot = Rc::clone(&listener);
        wire_activation(
            &window,
            Box::new(move |_, on_change| *slot.borrow_mut() = Some(on_change)),
        );
        let listener = listener.borrow();
        let notify = listener
            .as_ref()
            .expect("activation source received a listener");

        notify(false);
        assert!(!window.get_window_active());
        notify(true);
        assert!(window.get_window_active());
    }

    #[test]
    fn title_bar_starts_with_mock_repo_and_tabs_layout() {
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

    /// Shows a window at its preferred size, with the given frame mode.
    fn shown_window(frame: WindowFrame) -> MainWindow {
        let window = test_window();
        apply_window_frame(&window, frame);
        window.show().unwrap();
        window
            .window()
            .set_size(slint::LogicalSize::new(1240.0, 760.0));
        window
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

    #[test]
    fn close_control_hides_window() {
        let window = test_window();
        window.show().unwrap();
        window.invoke_close_requested();
        assert!(!window.window().is_visible());
    }

    #[test]
    fn toolbar_starts_with_mock_branch_badge_and_open_panels() {
        let window = test_window();
        assert_eq!(window.get_branch_name(), MOCK_BRANCH_NAME);
        assert_eq!(window.get_push_badge(), MOCK_UNPUSHED_COMMITS.to_string());
        assert!(window.get_terminal_open());
        assert!(window.get_agent_open());
    }

    #[test]
    fn panel_toggles_update_only_their_own_state() {
        let window = test_window();
        window.invoke_toggle_terminal_requested();
        assert!(!window.get_terminal_open());
        assert!(window.get_agent_open());
        window.invoke_toggle_agent_requested();
        assert!(!window.get_agent_open());
        window.invoke_toggle_terminal_requested();
        assert!(window.get_terminal_open());
    }

    #[test]
    fn mock_toolbar_actions_leave_state_unchanged() {
        let window = test_window();
        window.invoke_toolbar_action_requested(SlintToolbarAction::Push);
        window.invoke_toolbar_action_requested(SlintToolbarAction::SwitchBranch);
        assert_eq!(window.get_branch_name(), MOCK_BRANCH_NAME);
        assert_eq!(window.get_push_badge(), MOCK_UNPUSHED_COMMITS.to_string());
        assert!(window.get_terminal_open());
        assert!(window.get_agent_open());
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
    fn status_bar_starts_with_mock_repository_state() {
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
        assert_eq!(element.size().height, 26.0);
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
        // Bar spans 734..760: 1px top border, 2px bottom margin.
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
                (center - 746.5).abs() <= 0.5,
                "{label:?} centered at {center}, expected 746.5"
            );
            assert!(height <= 23.0, "{label:?} is {height}px tall");
        }
    }
}
