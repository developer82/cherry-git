use gtk::cairo::{Format, ImageSurface, Surface};
use gtk::gio::Cancellable;
use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};
use wry::WebViewExtUnix;

use crate::{Done, Picture};

pub(crate) fn capture(webview: &wry::WebView, done: Done) {
    webview.webview().snapshot(
        SnapshotRegion::Visible,
        SnapshotOptions::NONE,
        None::<&Cancellable>,
        move |surface| done(surface.ok().and_then(pixels)),
    );
}

fn pixels(surface: Surface) -> Option<Picture> {
    let mut image = ImageSurface::try_from(surface).ok()?;
    if !matches!(image.format(), Format::ARgb32 | Format::Rgb24) {
        return None;
    }
    let width = usize::try_from(image.width()).ok()?;
    let height = usize::try_from(image.height()).ok()?;
    let stride = usize::try_from(image.stride()).ok()?;
    let data = image.data().ok()?;
    let mut pixels = Vec::with_capacity(width * height * 4);
    for row in data.chunks(stride).take(height) {
        for pixel in row[..width * 4].chunks_exact(4) {
            // The page has an opaque background, so alpha is ignored.
            let [a, r, g, b] = u32::from_ne_bytes(pixel.try_into().ok()?).to_be_bytes();
            let _ = a;
            pixels.extend([r, g, b, u8::MAX]);
        }
    }
    Some(Picture::Rgba {
        width: u32::try_from(width).ok()?,
        height: u32::try_from(height).ok()?,
        pixels,
    })
}
