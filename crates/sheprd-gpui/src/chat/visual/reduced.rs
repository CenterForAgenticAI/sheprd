//! Pictures decoded no larger than they are drawn: a description's
//! screenshots are often a whole display's, shown a few hundred points wide.

use super::{
    Cursor, Drawn, Error, ImageFormat, ImageReader, Limits, MAX_DECODE_BYTES, MAX_IMAGE_SIDE,
    Result, decode_bytes, gpui_format,
};
use std::sync::Arc;

/// The longest side of a texture, in pixels: a sheet's width at two pixels
/// to the point.
const MAX_SIDE: u32 = 1_600;

/// Decodes a picture's bytes at most [`MAX_SIDE`] on a side, keeping its
/// own size for layout. Blocks, so it runs on the background executor.
pub(crate) fn decode(bytes: Vec<u8>) -> Result<Drawn> {
    let format = image::guess_format(&bytes)
        .ok()
        .filter(|format| gpui_format(*format).is_some())
        .ok_or(Error::NotAnImage)?;
    if format == ImageFormat::Gif {
        return decode_bytes(bytes, format, false);
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
    reader.limits(limits);
    let mut pixels = reader.decode().map_err(Error::Decode)?;
    let (width, height) = (pixels.width(), pixels.height());
    if width > MAX_SIDE || height > MAX_SIDE {
        // Averages every source pixel, so small text stays legible.
        pixels = pixels.thumbnail(MAX_SIDE, MAX_SIDE);
    }
    let pixels = crate::terminal_painter::fit_bgra(pixels.into_rgba8());
    Ok(Drawn {
        texture: Arc::new(crate::terminal_painter::texture(pixels)),
        width: width as f32,
        height: height as f32,
        baseline: None,
        encoded: None,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_large_picture_keeps_its_size_with_a_smaller_texture() {
        let mut bytes = Vec::new();
        image::DynamicImage::new_rgb8(3_200, 400)
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .unwrap();
        let drawn = decode(bytes).unwrap();
        assert_eq!((drawn.width, drawn.height), (3_200., 400.));
        let size = drawn.texture.size(0);
        assert_eq!((size.width.0, size.height.0), (1_600, 200));
        assert!(decode(b"<svg/>".to_vec()).is_err());
    }
}
