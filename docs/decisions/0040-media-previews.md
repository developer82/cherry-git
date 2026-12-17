# ADR 0040: Image and video previews in the embedded web view

- Status: Accepted
- Date: 2026-12-17

## Context

Changed images and videos showed only a message that they are binary. The app
already has the operating system's web view for code (ADR 0039), which draws
images and plays videos.

## Decision

- **The code surface shows previews too**, as one more kind of content
  (`CodeContent::Media`) with one or two versions of a file. Placement,
  overlays, and still pictures work as for code.
- **The app's own message stays underneath.** Screens keep their "not text"
  state and offer the file for a preview when it is named like an image or
  video. Whenever the surface does not draw the pane, the message shows.
- **The content decides the format**, not the name: `MediaType::detect` reads
  the first bytes, and the file is served with that type and `nosniff`.
- **Files are fetched, not sent in messages.** The app keeps the files of the
  preview on screen under numbers at `/media/<number>`; the page fetches them
  and shows them as blobs. The security policy allows only fetches from the
  page itself and blobs as images and media.
- **At most 64 MB per version**, since the app and the page each hold a copy.
  They are freed when the preview closes.

## Alternatives considered

- **Slint's image element:** no video, fewer formats, and a second way to
  show files.
- **Serving a video straight to the player:** needs range requests, and
  WebKitGTK does not play media from custom schemes reliably.
- **Opening the file in the default browser or viewer:** leaves the app and
  cannot compare two versions.

## Consequences

- Which formats show depends on the system. TIFF and HEIC need WebKit on
  macOS; on Linux, videos need the matching GStreamer codecs. The page says
  when a version cannot be shown.
- Without a web view (Wayland, Windows without WebView2) there is no preview.
- SVG files are text and stay text diffs. Git LFS pointers are not resolved.
- As with code, screen readers on macOS do not reach the preview.
