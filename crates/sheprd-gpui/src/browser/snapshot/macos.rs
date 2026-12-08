//! macOS `WKWebView` snapshot capture.
//!
//! This is the one place the app calls WebKit directly on macOS, and it needs
//! `unsafe`: `WKWebView.takeSnapshotWithConfiguration:completionHandler:`
//! and `WKSnapshotConfiguration` have no safe binding in `objc2-web-kit`, and
//! wry offers no screenshot of its own. The alternatives were a screen capture
//! through macOS, which needs Screen Recording permission and captures
//! whatever covers the window, or re-rendering the page in script, which
//! misses images, canvases, and cross-origin content. Everything after the
//! capture, turning the image into PNG, is safe code.
#![allow(unsafe_code)]

use super::{Capture, PlatformCapture};
use crate::browser::annotate::Rect;
use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::NSImage;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::NSError;
use objc2_web_kit::WKSnapshotConfiguration;
use std::cell::Cell;
use wry::WebViewExtMacOS as _;

/// A navigation must have committed before its first screenshot.
pub(crate) fn ready(view: &wry::WebView) -> bool {
    // SAFETY: read-only property of the live web view on the main thread.
    !unsafe { view.webview().isLoading() }
        && view
            .url()
            .is_ok_and(|url| !url.is_empty() && url != "about:blank")
}

/// Asks WebKit for `rect`, in the web view's points (the viewport's CSS pixels
/// scaled by the page's zoom), and calls `done` with the captured TIFF bytes,
/// or `None` when WebKit has none. WebKit answers on the main thread after the
/// page's next screen update, so the annotation overlay hidden before this
/// call is not in the picture.
pub(crate) fn capture(
    view: &wry::WebView,
    rect: Rect,
    after_screen_updates: bool,
    done: impl FnOnce(Option<Capture>) + 'static,
) {
    let Some(mtm) = MainThreadMarker::new() else {
        done(None);
        return;
    };
    let webview = view.webview();
    // SAFETY: `new` requires the main thread, which `mtm` proves.
    let configuration = unsafe { WKSnapshotConfiguration::new(mtm) };
    let area = CGRect::new(
        CGPoint::new(rect.x, rect.y),
        CGSize::new(rect.width, rect.height),
    );
    // SAFETY: plain property setters on a configuration this function owns,
    // on the main thread. The rectangle is in the web view's own flipped
    // coordinates, which are the viewport's CSS pixels at the default zoom.
    unsafe {
        configuration.setRect(area);
        configuration.setAfterScreenUpdates(after_screen_updates);
    }
    // WebKit calls the handler once; the cell turns `done` into the `Fn` a
    // block must be.
    let done = Cell::new(Some(done));
    let handler = RcBlock::new(move |image: *mut NSImage, _: *mut NSError| {
        // SAFETY: WebKit passes either null or a valid `NSImage` it keeps
        // alive for the duration of this call; the reference does not escape.
        let image = unsafe { image.as_ref() };
        let captured = image
            .and_then(NSImage::TIFFRepresentation)
            .map(|data| Capture(PlatformCapture(data.to_vec())));
        if let Some(done) = done.take() {
            done(captured);
        }
    });
    // SAFETY: called on the main thread with a configuration that stays
    // alive for the call, and a heap block WebKit retains until it has run.
    unsafe {
        webview.takeSnapshotWithConfiguration_completionHandler(Some(&configuration), &handler);
    }
}

pub(super) fn decode(tiff: &[u8]) -> Option<image::DynamicImage> {
    image::load_from_memory_with_format(tiff, image::ImageFormat::Tiff).ok()
}

#[cfg(test)]
pub(super) fn test_tiff(width: u32, height: u32) -> Vec<u8> {
    #![allow(clippy::unwrap_used)]
    let image = image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Tiff)
        .unwrap();
    bytes.into_inner()
}
