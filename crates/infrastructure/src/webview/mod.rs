//! [`CodeSurface`] drawn by Monaco in the OS web view.
//!
//! The web view is a native child of the main window. It loads one page
//! from memory and exchanges JSON messages with it ([`messages`]). File
//! text travels only inside those messages, never as markup or script; the
//! images and videos of a preview are fetched by the page ([`media`]).

mod media;
mod messages;
mod page;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use cherry_git_application::{
    CaptureListener, Clipboard, CodeSurface, CodeSurfaceCommand, CodeSurfaceEvent,
    CodeSurfaceListener, SurfaceBounds, SurfaceImage,
};
use cherry_git_webview_capture::Picture;
use media::MediaStore;
use messages::PageMessage;
use serde_json::Value;
use slint::winit_030::WinitWindowAccessor;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{Rect, WebView, WebViewBuilder};

/// What the page's messages act on, shared with the web view's handlers.
struct Shared {
    clipboard: Arc<dyn Clipboard>,
    listener: RefCell<Option<CodeSurfaceListener>>,
    /// Filled in once the web view exists.
    view: RefCell<Option<WebView>>,
    ready: Cell<bool>,
    /// Commands sent before the page was ready.
    waiting: RefCell<Vec<Value>>,
}

impl Shared {
    fn received(&self, json: &str) {
        match messages::parse(json) {
            Some(PageMessage::Event(event)) => {
                if event == CodeSurfaceEvent::Ready {
                    self.ready.set(true);
                    for command in self.waiting.take() {
                        self.run(&command);
                    }
                }
                let listener = self.listener.borrow().clone();
                if let Some(listener) = listener {
                    listener(event);
                }
            }
            Some(PageMessage::Copy(text)) => {
                if let Err(error) = self.clipboard.write_text(&text) {
                    tracing::warn!(
                        error = &error as &dyn std::error::Error,
                        "could not copy from the code editor"
                    );
                }
            }
            Some(PageMessage::PasteRequest) => match self.clipboard.read_text() {
                Ok(Some(text)) => self.send(messages::paste(&text)),
                Ok(None) => {}
                Err(error) => tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "could not paste into the code editor"
                ),
            },
            // The content is not logged: it may hold file text.
            None => tracing::warn!("the code editor sent an unknown message"),
        }
    }

    fn send(&self, command: Value) {
        if self.ready.get() {
            self.run(&command);
        } else {
            self.waiting.borrow_mut().push(command);
        }
    }

    fn run(&self, command: &Value) {
        if let Some(view) = self.view.borrow().as_ref() {
            report(view.evaluate_script(&format!("receive({command})")));
        }
    }
}

/// The embedded editor; see the module documentation.
pub struct WebviewSurface {
    shared: Rc<Shared>,
    media: MediaStore,
    /// Runs GTK's events, which the window's own event loop does not.
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    _gtk: slint::Timer,
}

impl WebviewSurface {
    /// Creates the surface, hidden, inside `window`. `None` when this
    /// system has no usable web view: WebView2 is not installed, the
    /// display server is Wayland, or creation fails.
    #[must_use]
    pub fn create(window: &slint::Window, clipboard: Arc<dyn Clipboard>) -> Option<Rc<Self>> {
        if let Err(reason) = supported(window) {
            tracing::info!(reason, "using the built-in code views");
            return None;
        }
        let shared = Rc::new(Shared {
            clipboard,
            listener: RefCell::default(),
            view: RefCell::default(),
            ready: Cell::new(false),
            waiting: RefCell::default(),
        });
        let receiver = Rc::downgrade(&shared);
        let media = MediaStore::default();
        let served = media.clone();
        let built = window.with_winit_window(|window| {
            WebViewBuilder::new()
                .with_custom_protocol(page::SCHEME.to_owned(), move |_, request| {
                    page::respond(request.uri().path(), &served)
                })
                .with_ipc_handler(move |request| {
                    let receiver = receiver.clone();
                    let body = request.into_body();
                    // Handled on a later turn of the event loop: the page
                    // may answer while a command is still being sent.
                    slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                        if let Some(shared) = receiver.upgrade() {
                            shared.received(&body);
                        }
                    });
                })
                .with_navigation_handler(|address| page::may_open(&address))
                .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
                .with_download_started_handler(|_, _| false)
                .with_devtools(cfg!(debug_assertions))
                .with_incognito(true)
                .with_focused(false)
                .with_visible(false)
                .with_bounds(rect(SurfaceBounds::default()))
                .with_url(page::url())
                .build_as_child(window)
        })?;
        match built {
            Ok(view) => *shared.view.borrow_mut() = Some(view),
            Err(error) => {
                tracing::warn!(
                    error = &error as &dyn std::error::Error,
                    "could not create the web view; using the built-in code views"
                );
                return None;
            }
        }
        Some(Rc::new(Self {
            shared,
            media,
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            _gtk: run_gtk_events(),
        }))
    }

    fn with_view(&self, run: impl FnOnce(&WebView) -> wry::Result<()>) {
        if let Some(view) = self.shared.view.borrow().as_ref() {
            report(run(view));
        }
    }
}

impl CodeSurface for WebviewSurface {
    fn listen(&self, listener: CodeSurfaceListener) {
        *self.shared.listener.borrow_mut() = Some(listener);
    }

    fn send(&self, command: CodeSurfaceCommand) {
        self.shared.send(messages::command(&command, &self.media));
    }

    fn set_bounds(&self, bounds: SurfaceBounds) {
        self.with_view(|view| view.set_bounds(rect(bounds)));
    }

    fn set_visible(&self, visible: bool) {
        if !visible {
            self.shared.send(messages::pause());
        }
        self.with_view(|view| view.set_visible(visible));
    }

    fn set_focused(&self, focused: bool) {
        if focused {
            self.with_view(WebView::focus);
            self.shared.send(messages::focus());
        } else {
            self.with_view(WebView::focus_parent);
        }
    }

    fn capture(&self, done: CaptureListener) {
        match self.shared.view.borrow().as_ref() {
            Some(view) => cherry_git_webview_capture::capture(
                view,
                Box::new(move |picture| done(picture.and_then(decode))),
            ),
            None => done(None),
        }
    }
}

fn report(result: wry::Result<()>) {
    if let Err(error) = result {
        tracing::warn!(
            error = &error as &dyn std::error::Error,
            "the code editor's web view failed"
        );
    }
}

fn rect(bounds: SurfaceBounds) -> Rect {
    Rect {
        position: LogicalPosition::new(bounds.x, bounds.y).into(),
        size: LogicalSize::new(bounds.width.max(1.0), bounds.height.max(1.0)).into(),
    }
}

/// The pixels of `picture`.
fn decode(picture: Picture) -> Option<SurfaceImage> {
    match picture {
        Picture::Png(bytes) => {
            let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
                .ok()?
                .into_rgba8();
            Some(SurfaceImage {
                width: image.width(),
                height: image.height(),
                rgba: image.into_raw(),
            })
        }
        Picture::Rgba {
            width,
            height,
            pixels,
        } => Some(SurfaceImage {
            width,
            height,
            rgba: pixels,
        }),
    }
}

/// Whether a web view can be put in `window`, or why not.
#[cfg(any(target_os = "macos", target_os = "windows"))]
fn supported(_window: &slint::Window) -> Result<(), &'static str> {
    wry::webview_version()
        .map(|_| ())
        .map_err(|_| "no web view is installed")
}

/// Whether a web view can be put in `window`, or why not.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn supported(window: &slint::Window) -> Result<(), &'static str> {
    use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let x11 = window
        .with_winit_window(|window| {
            window.window_handle().is_ok_and(|handle| {
                matches!(
                    handle.as_raw(),
                    RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)
                )
            })
        })
        .unwrap_or(false);
    if !x11 {
        return Err("web views need X11, and the window uses Wayland");
    }
    gtk::gdk::set_allowed_backends("x11");
    gtk::init().map_err(|_| "GTK could not start")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn run_gtk_events() -> slint::Timer {
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(8),
        || {
            while gtk::events_pending() {
                gtk::main_iteration_do(false);
            }
        },
    );
    timer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_become_pixels() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(2, 1, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let image = decode(Picture::Png(png.into_inner())).unwrap();
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.rgba, [1, 2, 3, 255, 1, 2, 3, 255]);
        assert!(decode(Picture::Png(b"no".to_vec())).is_none());
        let raw = decode(Picture::Rgba {
            width: 1,
            height: 1,
            pixels: vec![9; 4],
        })
        .unwrap();
        assert_eq!(raw.rgba, [9; 4]);
    }

    #[test]
    fn empty_bounds_still_have_a_size() {
        // Some web views refuse a size of zero.
        let size = rect(SurfaceBounds::default()).size.to_logical::<f32>(1.0);
        assert_eq!((size.width, size.height), (1.0, 1.0));
    }
}
