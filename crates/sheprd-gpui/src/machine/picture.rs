//! The picture a live preview shows, which changes many times a second.
//!
//! GPUI decodes an `Image` in the background after it is first drawn and
//! paints nothing until then, so drawing each new frame that way flashes the
//! preview empty between frames. Frames are decoded here before they are
//! shown instead: the last one stays up, however late the next one is.

use super::MAX_DISPLAY_SIDE;
use crate::terminal_painter::{fit_bgra, texture};
use gpui::{App, RenderImage};
use image::{ImageFormat, ImageReader, ImageResult, Limits};
use sheprd_control_protocol::protocol::lend::MAX_FRAME_WIDTH;
use std::{io::Cursor, sync::Arc};

/// The most memory a frame may take at four bytes a pixel. Frames are scaled by
/// width alone, so the largest is the widest one asked for of the tallest
/// screen there is. The limits on its sides keep any frame within this, also
/// one that is smaller before its pixels are expanded, such as a gray one.
const MAX_DECODED_BYTES: u64 = MAX_FRAME_WIDTH as u64 * MAX_DISPLAY_SIDE as u64 * 4;

/// Decodes a frame so it paints as soon as it is shown. Slow: run it on a
/// worker, never on the UI thread. Frames come from other computers, so one
/// that says it is larger than a frame can be is refused before its pixels
/// are allocated.
pub(crate) fn decode(bytes: &[u8], format: ImageFormat) -> ImageResult<Arc<RenderImage>> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_FRAME_WIDTH);
    limits.max_image_height = Some(MAX_DISPLAY_SIDE.into());
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let pixels = reader.decode()?;
    Ok(Arc::new(texture(fit_bgra(pixels.into_rgba8()))))
}

/// The frame on show, and the one before it.
///
/// GPUI keeps a texture until it is told to drop it. The one before stays
/// until the next change, as another window may still have it on screen.
#[derive(Default)]
pub(crate) struct LivePicture {
    shown: Option<Arc<RenderImage>>,
    previous: Option<Arc<RenderImage>>,
}

impl LivePicture {
    pub(crate) fn current(&self) -> Option<Arc<RenderImage>> {
        self.shown.clone()
    }

    /// Shows `next`, returning the texture nothing draws any more for
    /// [`release`].
    #[must_use = "pass it to `release`, or its texture is never freed"]
    pub(crate) fn show(&mut self, next: Arc<RenderImage>) -> Option<Arc<RenderImage>> {
        if self
            .shown
            .as_ref()
            .is_some_and(|shown| Arc::ptr_eq(shown, &next))
        {
            return None;
        }
        let retired = self.clear();
        self.shown = Some(next);
        retired
    }

    /// Shows nothing, as when the preview turns to another screen. Returns
    /// what [`Self::show`] does.
    #[must_use = "pass it to `release`, or its texture is never freed"]
    pub(crate) fn clear(&mut self) -> Option<Arc<RenderImage>> {
        std::mem::replace(&mut self.previous, self.shown.take())
    }

    /// Every texture it holds, for [`release`] once the preview is gone.
    pub(crate) fn into_textures(self) -> impl Iterator<Item = Arc<RenderImage>> {
        self.shown.into_iter().chain(self.previous)
    }
}

/// Frees `textures` in every window. Deferred, as a window being drawn is out
/// of the app's reach until it is done.
pub(crate) fn release(textures: impl IntoIterator<Item = Arc<RenderImage>>, cx: &mut App) {
    for texture in textures {
        cx.defer(move |cx| cx.drop_image(texture, None));
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests;
