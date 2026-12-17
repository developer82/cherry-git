use std::cell::Cell;

use block2::RcBlock;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage};
use objc2_foundation::{NSDictionary, NSError};
use wry::WebViewExtMacOS;

use crate::{Done, Picture};

pub(crate) fn capture(webview: &wry::WebView, done: Done) {
    // The block type is `Fn`; WebKit calls it once.
    let done = Cell::new(Some(done));
    let finished = RcBlock::new(move |image: *mut NSImage, _error: *mut NSError| {
        if let Some(done) = done.take() {
            // SAFETY: WebKit passes either null or an image that stays
            // valid for the duration of this call; it is not kept.
            #[allow(unsafe_code)]
            let image = unsafe { image.as_ref() };
            done(image.and_then(encode));
        }
    });
    let view = webview.webview();
    // SAFETY: called on the main thread (a `wry::WebView` cannot leave it)
    // with a live view. No configuration means the visible part. WebKit
    // copies the block, which owns everything it captures.
    #[allow(unsafe_code)]
    unsafe {
        view.takeSnapshotWithConfiguration_completionHandler(None, &finished);
    }
}

fn encode(image: &NSImage) -> Option<Picture> {
    let bitmap = NSBitmapImageRep::imageRepWithData(&*image.TIFFRepresentation()?)?;
    // SAFETY: an empty property dictionary has no values of a wrong type.
    #[allow(unsafe_code)]
    let png = unsafe {
        bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(Picture::Png(png.to_vec()))
}
