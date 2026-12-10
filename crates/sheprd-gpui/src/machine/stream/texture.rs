//! Streamed frames decoded to textures off the UI thread.
//!
//! An `img` of encoded bytes decodes each new frame asynchronously and draws
//! nothing until it is ready, so a live stream blinks on every frame. Decoding
//! on the stream's reader thread lets the viewer swap textures in one paint.
//! Textures a viewer stopped showing are freed on the next chat paint.

use gpui::{App, Global, RenderImage, Window};
use std::sync::Arc;

/// Decodes one validated stream JPEG into the BGRA texture GPUI paints.
pub(crate) fn decode(jpeg: &[u8]) -> Option<Arc<RenderImage>> {
    let mut pixels = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
        .ok()?
        .into_rgba8();
    for pixel in pixels.as_chunks_mut::<4>().0.iter_mut() {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

#[derive(Default)]
struct Retired(Vec<Arc<RenderImage>>);

impl Global for Retired {}

/// Queues `texture`, which a viewer replaced while rendering, to be freed
/// from the atlas when the chats next paint.
pub(crate) fn retire(texture: Arc<RenderImage>, cx: &mut App) {
    let retired = &mut cx.default_global::<Retired>().0;
    if retired.iter().any(|old| Arc::ptr_eq(old, &texture)) {
        return;
    }
    retired.push(texture);
}

/// Frees the textures viewers replaced since the last paint. One queue serves
/// every window: `App::drop_image` frees a texture from all windows' atlases,
/// not only the one passed as current, so whichever chat window paints first
/// releases another window's frames too.
pub(crate) fn drop_retired(window: &mut Window, cx: &mut App) {
    let Some(retired) = cx.try_global::<Retired>() else {
        return;
    };
    if retired.0.is_empty() {
        return;
    }
    for texture in std::mem::take(&mut cx.default_global::<Retired>().0) {
        cx.drop_image(texture, Some(window));
    }
}

#[cfg(test)]
mod tests {
    use super::decode;
    use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};

    #[test]
    fn a_frame_decodes_to_a_bgra_texture_of_its_size() -> anyhow::Result<()> {
        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, 95).encode_image(&RgbImage::from_pixel(
            64,
            128,
            Rgb([255, 0, 0]),
        ))?;
        let texture = decode(&jpeg).ok_or_else(|| anyhow::anyhow!("no texture"))?;
        let size = texture.size(0);
        assert_eq!((size.width.0, size.height.0), (64, 128));
        // Red lands in the last channel, where GPUI's BGRA keeps it.
        let pixel = &texture
            .as_bytes(0)
            .ok_or_else(|| anyhow::anyhow!("no bytes"))?[..4];
        assert!(pixel[2] > 200 && pixel[0] < 50, "{pixel:?}");
        Ok(())
    }

    #[test]
    fn bytes_that_are_not_a_jpeg_give_no_texture() {
        assert!(decode(b"\xff\xd8 not really").is_none());
    }
}
