use webview2_com::CapturePreviewCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
use windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
use windows::Win32::UI::Shell::SHCreateMemStream;
use wry::WebViewExtWindows;

use crate::{Done, Picture};

pub(crate) fn capture(webview: &wry::WebView, done: Done) {
    // SAFETY: no initial content; returns an owned stream or nothing.
    #[allow(unsafe_code)]
    let stream = unsafe { SHCreateMemStream(None) };
    let Some(stream) = stream else {
        done(None);
        return;
    };
    let written = stream.clone();
    let finished = CapturePreviewCompletedHandler::create(Box::new(move |result| {
        done(result.ok().and_then(|()| read(&written)).map(Picture::Png));
        Ok(())
    }));
    // SAFETY: called on the thread that owns the web view (a
    // `wry::WebView` cannot leave it); the stream and handler are
    // reference counted and held by WebView2 until it is done. When the
    // call itself fails, the handler is dropped without running and the
    // caller's time limit applies.
    #[allow(unsafe_code)]
    let _ = unsafe {
        webview.webview().CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &finished,
        )
    };
}

/// Everything in `stream`.
fn read(stream: &IStream) -> Option<Vec<u8>> {
    let mut stat = STATSTG::default();
    // SAFETY: `stat` is valid for writes; no name is allocated.
    #[allow(unsafe_code)]
    unsafe {
        stream.Stat(&mut stat, STATFLAG_NONAME).ok()?;
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
    }
    let size = u32::try_from(stat.cbSize).ok()?;
    let mut bytes = vec![0_u8; size as usize];
    let mut count = 0;
    // SAFETY: the buffer is `size` bytes long and `count` is valid for
    // writes.
    #[allow(unsafe_code)]
    let result = unsafe { stream.Read(bytes.as_mut_ptr().cast(), size, Some(&mut count)) };
    result.ok().ok()?;
    bytes.truncate(count as usize);
    Some(bytes)
}
