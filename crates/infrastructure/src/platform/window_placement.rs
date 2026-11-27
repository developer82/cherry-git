//! Main window placement for the winit backend: reports the connected
//! displays before the window is created, and the window's geometry while
//! the app runs.
//!
//! winit only lists displays while its event loop runs, and Slint creates
//! the native window when the loop starts (`resumed`). The handler here
//! sees `resumed` first, so a listener registered with
//! [`DisplayRequests::when_known`] can size and position the Slint window
//! before it first appears, without a visible jump.
//!
//! All of this runs on the UI thread.

use std::cell::RefCell;
use std::rc::Rc;

use cherry_git_domain::{Display, ScreenPoint, ScreenRect, WindowObservation};
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::winit::event_loop::ActiveEventLoop;
use slint::winit_030::winit::monitor::MonitorHandle;
use slint::winit_030::winit::window::{Window, WindowId};
use slint::winit_030::{CustomApplicationHandler, EventResult};

/// Receives the connected displays, the primary display first.
pub type DisplaysListener = Box<dyn FnOnce(&[Display])>;

/// Callbacks about the main window, called on the UI thread.
pub struct WindowEvents {
    /// The window moved or was resized, maximized, minimized, or restored.
    pub changed: Box<dyn Fn(&WindowObservation)>,
    /// The app is exiting (the event loop is ending).
    pub exiting: Box<dyn Fn()>,
}

impl WindowEvents {
    /// Callbacks that do nothing.
    #[must_use]
    pub fn ignored() -> Self {
        Self {
            changed: Box::new(|_| {}),
            exiting: Box::new(|| {}),
        }
    }
}

/// Hands out the connected displays once the event loop has started.
#[derive(Clone, Default)]
pub struct DisplayRequests {
    state: Rc<RefCell<Displays>>,
}

#[derive(Default)]
enum Displays {
    /// Not known yet; the listener (if any) waits for them.
    #[default]
    Unknown,
    Waiting(DisplaysListener),
    Known(Vec<Display>),
}

impl DisplayRequests {
    /// Calls `listener` with the connected displays: when the event loop
    /// starts, before any window is created, or right away if that already
    /// happened. A later call replaces a listener that has not run yet.
    pub fn when_known(&self, listener: DisplaysListener) {
        let mut state = self.state.borrow_mut();
        if let Displays::Known(displays) = &*state {
            let displays = displays.clone();
            drop(state);
            listener(&displays);
        } else {
            *state = Displays::Waiting(listener);
        }
    }

    /// Records the displays and calls the waiting listener, the first time
    /// only (the event loop may resume again later on some platforms).
    fn answer(&self, displays: Vec<Display>) {
        let previous = std::mem::replace(
            &mut *self.state.borrow_mut(),
            Displays::Known(displays.clone()),
        );
        match previous {
            Displays::Waiting(listener) => listener(&displays),
            Displays::Known(first) => *self.state.borrow_mut() = Displays::Known(first),
            Displays::Unknown => {}
        }
    }
}

/// The winit application hook: answers display requests and reports the
/// window's geometry.
pub(super) struct WindowPlacementHandler {
    displays: DisplayRequests,
    events: WindowEvents,
}

impl WindowPlacementHandler {
    pub(super) fn new(displays: DisplayRequests, events: WindowEvents) -> Self {
        Self { displays, events }
    }
}

impl CustomApplicationHandler for WindowPlacementHandler {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) -> EventResult {
        self.displays.answer(connected_displays(event_loop));
        EventResult::Propagate
    }

    fn window_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        winit_window: Option<&Window>,
        _slint_window: Option<&slint::Window>,
        event: &WindowEvent,
    ) -> EventResult {
        if let (WindowEvent::Moved(_) | WindowEvent::Resized(_), Some(window)) =
            (event, winit_window)
        {
            (self.events.changed)(&observe(window));
        }
        EventResult::Propagate
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) -> EventResult {
        (self.events.exiting)();
        EventResult::Propagate
    }
}

/// The connected displays, the primary display first. (Wayland reports no
/// primary display; the compositor's order is kept.)
fn connected_displays(event_loop: &ActiveEventLoop) -> Vec<Display> {
    let primary = event_loop.primary_monitor();
    let mut monitors: Vec<MonitorHandle> = event_loop.available_monitors().collect();
    if let Some(index) =
        primary.and_then(|primary| monitors.iter().position(|monitor| *monitor == primary))
    {
        let primary = monitors.remove(index);
        monitors.insert(0, primary);
    }
    monitors.iter().map(display).collect()
}

/// A winit monitor as a [`Display`].
fn display(monitor: &MonitorHandle) -> Display {
    let position = monitor.position();
    let size = monitor.size();
    Display {
        bounds: ScreenRect {
            origin: ScreenPoint {
                x: position.x,
                y: position.y,
            },
            width: size.width,
            height: size.height,
        },
        scale_factor: monitor.scale_factor(),
    }
}

/// The window's current geometry. `is_maximized` is safe to call here: the
/// macOS window keeps its title bar and is resizable, which winit needs to
/// answer without side effects.
fn observe(window: &Window) -> WindowObservation {
    let size = window.inner_size().to_logical::<f64>(window.scale_factor());
    WindowObservation {
        position: window.outer_position().ok().map(|position| ScreenPoint {
            x: position.x,
            y: position.y,
        }),
        width: logical_length(size.width),
        height: logical_length(size.height),
        maximized: window.is_maximized(),
        minimized: window.is_minimized().unwrap_or(false),
        fullscreen: window.fullscreen().is_some(),
    }
}

/// A logical length rounded to whole pixels (negative or invalid as zero).
fn logical_length(length: f64) -> u32 {
    if length.is_finite() && length > 0.0 {
        // Saturating float-to-int cast; window sizes are far below the limit.
        length.round() as u32
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    fn displays(width: u32) -> Vec<Display> {
        vec![Display {
            bounds: ScreenRect {
                origin: ScreenPoint { x: 0, y: 0 },
                width,
                height: 1080,
            },
            scale_factor: 1.0,
        }]
    }

    fn recording(seen: &Rc<RefCell<Vec<Vec<Display>>>>) -> DisplaysListener {
        let seen = Rc::clone(seen);
        Box::new(move |displays| seen.borrow_mut().push(displays.to_vec()))
    }

    #[test]
    fn waiting_listener_runs_when_the_displays_are_known() {
        let requests = DisplayRequests::default();
        let seen = Rc::new(RefCell::new(Vec::new()));
        requests.when_known(recording(&seen));
        assert!(seen.borrow().is_empty());
        requests.answer(displays(1920));
        assert_eq!(*seen.borrow(), vec![displays(1920)]);
    }

    #[test]
    fn late_listener_runs_right_away_with_the_first_displays() {
        let requests = DisplayRequests::default();
        requests.answer(displays(1920));
        requests.answer(displays(1024));
        let seen = Rc::new(RefCell::new(Vec::new()));
        requests.clone().when_known(recording(&seen));
        assert_eq!(*seen.borrow(), vec![displays(1920)]);
    }

    #[test]
    fn listener_runs_once() {
        let requests = DisplayRequests::default();
        let calls = Rc::new(Cell::new(0));
        let counter = Rc::clone(&calls);
        requests.when_known(Box::new(move |_| counter.set(counter.get() + 1)));
        requests.answer(displays(1920));
        requests.answer(displays(1920));
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn logical_lengths_are_rounded_and_never_negative() {
        assert_eq!(logical_length(1239.6), 1240);
        assert_eq!(logical_length(-3.0), 0);
        assert_eq!(logical_length(f64::NAN), 0);
    }

    #[test]
    fn ignored_events_do_nothing() {
        let events = WindowEvents::ignored();
        (events.changed)(&WindowObservation {
            position: None,
            width: 1,
            height: 1,
            maximized: false,
            minimized: false,
            fullscreen: false,
        });
        (events.exiting)();
    }
}
