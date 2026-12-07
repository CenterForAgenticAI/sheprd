//! Linux X11/XWayland WebKitGTK snapshot capture.
//!
//! Uses `webkit2gtk::WebViewExt::snapshot` (`SnapshotRegion::Visible`,
//! `SnapshotOptions::NONE`), whose async callback is pumped by
//! `browser::linux::pump_gtk`. The Cairo surface is copied into a bounded
//! `Format::ARgb32` `ImageSurface` on the GTK main thread; unpremultiplying,
//! scaling down to [`super::MAX_SIDE`], and PNG encoding run off the UI thread.

use super::{Capture, PlatformCapture};
use crate::browser::annotate::Rect;
use gtk::{cairo, gio, glib};
use webkit2gtk::WebViewExt as _;
use wry::WebViewExtUnix as _;

/// Maximum pixel dimension copied on the GTK main thread before background
/// downscaling to [`super::MAX_SIDE`].
pub(super) const MAX_CAPTURE_SIDE: u32 = 8192;

/// Maximum raw ARGB32 byte size allocated on the GTK main thread (64 MiB).
pub(super) const MAX_CAPTURE_BYTES: u64 = 64 * 1024 * 1024;

/// A non-empty rectangle in physical surface pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

/// Premultiplied native-endian Cairo `Format::ARgb32` pixel buffer extracted on
/// the GTK main thread, ready for background decoding and PNG encoding.
#[derive(Debug)]
pub(super) struct Argb32Buffer {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub stride: usize,
    pub crop: Option<PixelRect>,
}

/// A navigation must have committed before its first screenshot.
pub(crate) fn ready(view: &wry::WebView) -> bool {
    if !gtk::is_initialized_main_thread() {
        return false;
    }
    let webview = view.webview();
    !webview.is_loading()
        && view
            .url()
            .is_ok_and(|url| !url.is_empty() && url != "about:blank")
}

/// Asks WebKitGTK for a snapshot of the visible viewport, optionally cropped
/// to `rect` (in logical GTK/view points: CSS pixels scaled by zoom), and
/// calls `done` on the GTK main thread once ready.
///
/// Cancelling `cancellable` (when the tab closes) aborts the WebKitGTK request
/// and prevents the callback from reading pixels from a closing view.
pub(crate) fn capture(
    view: &wry::WebView,
    rect: Option<Rect>,
    cancellable: &gio::Cancellable,
    done: impl FnOnce(Option<Capture>) + 'static,
) {
    use gio::prelude::CancellableExt as _;

    if !gtk::is_initialized_main_thread() || cancellable.is_cancelled() {
        done(None);
        return;
    }
    // `webkit2gtk::WebViewExt::snapshot` asserts ownership of the thread-default
    // GLib `MainContext`. Acquire it here or bail out cleanly without panicking.
    let main_context = glib::MainContext::ref_thread_default();
    let _acquired = if main_context.is_owner() {
        None
    } else {
        match main_context.acquire() {
            Ok(guard) => Some(guard),
            Err(_) => {
                tracing::debug!("Skipping Linux browser snapshot: GLib MainContext unavailable");
                done(None);
                return;
            }
        }
    };
    let webview = view.webview();
    let cancelled = cancellable.clone();
    let mut done = Some(done);
    webview.snapshot(
        webkit2gtk::SnapshotRegion::Visible,
        webkit2gtk::SnapshotOptions::NONE,
        Some(cancellable),
        move |result| {
            let Some(done) = done.take() else {
                return;
            };
            if cancelled.is_cancelled() {
                done(None);
                return;
            }
            let captured = match result {
                Ok(surface) => {
                    extract_surface(&surface, rect).map(|buffer| Capture(PlatformCapture(buffer)))
                }
                Err(error) => {
                    tracing::debug!(%error, "WebKitGTK snapshot failed");
                    None
                }
            };
            done(captured);
        },
    );
}

fn sanitize_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// Measures `surface`'s logical origin and physical pixel dimensions.
fn surface_extents(surface: &cairo::Surface, sx: f64, sy: f64) -> Option<(f64, f64, u32, u32)> {
    let ctx = cairo::Context::new(surface).ok()?;
    let (x1, y1, x2, y2) = ctx.clip_extents().ok()?;
    if ![x1, y1, x2, y2].into_iter().all(f64::is_finite) {
        return None;
    }
    let phys_w = ((x2 - x1) * sx).round();
    let phys_h = ((y2 - y1) * sy).round();
    if !phys_w.is_finite() || !phys_h.is_finite() || phys_w < 1.0 || phys_h < 1.0 {
        return None;
    }
    let width = phys_w.min(f64::from(u32::MAX)) as u32;
    let height = phys_h.min(f64::from(u32::MAX)) as u32;
    if width == 0 || height == 0 {
        return None;
    }
    Some((x1, y1, width, height))
}

/// Converts a logical viewport `rect` (CSS pixels scaled by zoom) into a
/// clamped non-empty physical pixel rectangle inside `surface_width x surface_height`.
pub(super) fn crop_pixel_rect(
    surface_width: u32,
    surface_height: u32,
    scale_x: f64,
    scale_y: f64,
    rect: Rect,
) -> Option<PixelRect> {
    if surface_width == 0 || surface_height == 0 {
        return None;
    }
    if ![rect.x, rect.y, rect.width, rect.height, scale_x, scale_y]
        .into_iter()
        .all(f64::is_finite)
    {
        return None;
    }
    if rect.width <= 0.0 || rect.height <= 0.0 || scale_x <= 0.0 || scale_y <= 0.0 {
        return None;
    }
    let max_x = f64::from(surface_width);
    let max_y = f64::from(surface_height);
    let left = (rect.x * scale_x).floor().clamp(0.0, max_x);
    let top = (rect.y * scale_y).floor().clamp(0.0, max_y);
    let right = ((rect.x + rect.width) * scale_x).ceil().clamp(left, max_x);
    let bottom = ((rect.y + rect.height) * scale_y).ceil().clamp(top, max_y);
    let x = left as u32;
    let y = top as u32;
    let width = (right - left) as u32;
    let height = (bottom - top) as u32;
    if width == 0 || height == 0 {
        return None;
    }
    Some(PixelRect {
        x,
        y,
        width,
        height,
    })
}

/// Bounds the main-thread Cairo copy dimensions to [`MAX_CAPTURE_SIDE`] per
/// side and [`MAX_CAPTURE_BYTES`] total bytes, preserving aspect ratio.
pub(super) fn bounded_copy_size(width: u32, height: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let mut scale = 1.0_f64;
    let max_side = width.max(height);
    if max_side > MAX_CAPTURE_SIDE {
        scale = scale.min(f64::from(MAX_CAPTURE_SIDE) / f64::from(max_side));
    }
    let bytes = u64::from(width) * u64::from(height) * 4;
    if bytes > MAX_CAPTURE_BYTES {
        let byte_scale = (MAX_CAPTURE_BYTES as f64 / bytes as f64).sqrt();
        scale = scale.min(byte_scale);
    }
    if scale >= 1.0 {
        return Some((width, height));
    }
    let out_w = ((f64::from(width) * scale).floor() as u32).clamp(1, MAX_CAPTURE_SIDE);
    let out_h = ((f64::from(height) * scale).floor() as u32).clamp(1, MAX_CAPTURE_SIDE);
    Some((out_w, out_h))
}

/// Copies `surface` (or its `rect` sub-region in logical coordinates) into a
/// bounded `Format::ARgb32` `ImageSurface` and returns its raw pixel bytes.
pub(super) fn extract_surface(
    surface: &cairo::Surface,
    rect: Option<Rect>,
) -> Option<Argb32Buffer> {
    surface.status().ok()?;
    surface.flush();
    let (raw_sx, raw_sy) = surface.device_scale();
    let sx = sanitize_scale(raw_sx);
    let sy = sanitize_scale(raw_sy);

    let (origin_x, origin_y, surf_w, surf_h) = surface_extents(surface, sx, sy)?;
    let crop = match rect {
        Some(rect) => crop_pixel_rect(surf_w, surf_h, sx, sy, rect)?,
        None => PixelRect {
            x: 0,
            y: 0,
            width: surf_w,
            height: surf_h,
        },
    };
    let (out_w, out_h) = bounded_copy_size(crop.width, crop.height)?;
    let width_i32 = i32::try_from(out_w).ok()?;
    let height_i32 = i32::try_from(out_h).ok()?;

    let dst = cairo::ImageSurface::create(cairo::Format::ARgb32, width_i32, height_i32).ok()?;
    dst.set_device_scale(sx, sy);
    {
        let ctx = cairo::Context::new(&dst).ok()?;
        ctx.set_operator(cairo::Operator::Source);
        if out_w != crop.width || out_h != crop.height {
            ctx.scale(
                f64::from(out_w) / f64::from(crop.width),
                f64::from(out_h) / f64::from(crop.height),
            );
        }
        ctx.set_source_surface(
            surface,
            -origin_x - f64::from(crop.x) / sx,
            -origin_y - f64::from(crop.y) / sy,
        )
        .ok()?;
        ctx.paint().ok()?;
    }
    dst.flush();
    let stride = usize::try_from(dst.stride()).ok()?;
    let owned = dst.take_data().ok()?;
    let data = owned.as_ref().to_vec();
    Some(Argb32Buffer {
        data,
        width: out_w,
        height: out_h,
        stride,
        crop: None,
    })
}

/// Unpacks a Cairo native-endian premultiplied `Format::ARgb32` pixel
/// (`0xAARRGGBB`) into straight-alpha `[R, G, B, A]`.
pub(super) fn unpremultiply_argb32(pixel: u32) -> [u8; 4] {
    let a = ((pixel >> 24) & 0xff) as u8;
    if a == 0 {
        return [0, 0, 0, 0];
    }
    let r = ((pixel >> 16) & 0xff) as u8;
    let g = ((pixel >> 8) & 0xff) as u8;
    let b = (pixel & 0xff) as u8;
    if a == 255 {
        return [r, g, b, 255];
    }
    let alpha = u32::from(a);
    let half = alpha / 2;
    let unpremul = |c: u8| ((u32::from(c) * 255 + half) / alpha).min(255) as u8;
    [unpremul(r), unpremul(g), unpremul(b), a]
}

/// Converts a Cairo premultiplied native-endian `Format::ARgb32` buffer into
/// a straight-alpha `RgbaImage`, applying `buffer.crop` if set.
pub(super) fn decode(buffer: &Argb32Buffer) -> Option<image::DynamicImage> {
    if buffer.width == 0 || buffer.height == 0 {
        return None;
    }
    let row_bytes = usize::try_from(buffer.width).ok()?.checked_mul(4)?;
    if buffer.stride < row_bytes {
        return None;
    }
    let min_len = buffer
        .stride
        .checked_mul(usize::try_from(buffer.height).ok()?)?;
    if buffer.data.len() < min_len {
        return None;
    }
    let crop = match buffer.crop {
        Some(rect) => {
            let x = rect.x.min(buffer.width);
            let y = rect.y.min(buffer.height);
            let right = rect.x.saturating_add(rect.width).min(buffer.width);
            let bottom = rect.y.saturating_add(rect.height).min(buffer.height);
            let width = right.saturating_sub(x);
            let height = bottom.saturating_sub(y);
            if width == 0 || height == 0 {
                return None;
            }
            PixelRect {
                x,
                y,
                width,
                height,
            }
        }
        None => PixelRect {
            x: 0,
            y: 0,
            width: buffer.width,
            height: buffer.height,
        },
    };
    let out_pixels = usize::try_from(crop.width)
        .ok()?
        .checked_mul(usize::try_from(crop.height).ok()?)?;
    let out_len = out_pixels.checked_mul(4)?;
    let mut rgba = Vec::with_capacity(out_len);
    let x_offset = usize::try_from(crop.x).ok()?.checked_mul(4)?;
    let crop_row_bytes = usize::try_from(crop.width).ok()?.checked_mul(4)?;
    for row in crop.y..(crop.y + crop.height) {
        let row_start = usize::try_from(row).ok()?.checked_mul(buffer.stride)?;
        let slice_start = row_start.checked_add(x_offset)?;
        let slice_end = slice_start.checked_add(crop_row_bytes)?;
        let row_slice = buffer.data.get(slice_start..slice_end)?;
        for &chunk in row_slice.as_chunks::<4>().0 {
            let pixel = u32::from_ne_bytes(chunk);
            rgba.extend_from_slice(&unpremultiply_argb32(pixel));
        }
    }
    let image = image::RgbaImage::from_raw(crop.width, crop.height, rgba)?;
    Some(image::DynamicImage::ImageRgba8(image))
}

#[cfg(test)]
pub(super) fn premul_argb32(rgba: [u8; 4]) -> u32 {
    let [r, g, b, a] = rgba;
    let mul = |c: u8| (u32::from(c) * u32::from(a) + 127) / 255;
    (u32::from(a) << 24) | (mul(r) << 16) | (mul(g) << 8) | mul(b)
}

#[cfg(test)]
pub(super) fn test_argb32(width: u32, height: u32, rgba: [u8; 4]) -> Argb32Buffer {
    let stride = (width as usize) * 4;
    let pixel = premul_argb32(rgba).to_ne_bytes();
    let mut data = Vec::with_capacity(stride * (height as usize));
    for _ in 0..(width as usize * height as usize) {
        data.extend_from_slice(&pixel);
    }
    Argb32Buffer {
        data,
        width,
        height,
        stride,
        crop: None,
    }
}
