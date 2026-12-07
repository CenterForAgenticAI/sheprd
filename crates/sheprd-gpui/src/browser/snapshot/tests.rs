#![allow(clippy::unwrap_used)]
use super::*;

#[test]
fn captures_become_bounded_pngs() {
    let small = png(&Capture::test_valid(40, 20)).unwrap();
    let decoded = image::load_from_memory(&small).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (40, 20));
    let large = image::load_from_memory(&png(&Capture::test_valid(4000, 1000)).unwrap()).unwrap();
    assert_eq!((large.width(), large.height()), (MAX_SIDE, MAX_SIDE / 4));
    assert!(png(&Capture::test_invalid()).is_none());
}

#[cfg(target_os = "linux")]
mod linux_tests {
    use super::linux::{
        Argb32Buffer, MAX_CAPTURE_BYTES, MAX_CAPTURE_SIDE, PixelRect, bounded_copy_size,
        crop_pixel_rect, decode, extract_surface, premul_argb32, unpremultiply_argb32,
    };
    use super::*;
    use crate::browser::annotate::Rect;
    use gtk::cairo;

    #[test]
    fn argb32_premultiplied_converts_to_straight_rgba() {
        // Transparent pixel becomes all zeroes.
        assert_eq!(unpremultiply_argb32(0x00_12_34_56), [0, 0, 0, 0]);
        // Opaque pixel preserves exact channels.
        assert_eq!(unpremultiply_argb32(0xFF_10_20_30), [0x10, 0x20, 0x30, 255]);
        // 50% alpha premultiplied red (0x80_80_00_00) unpremultiplies to (255, 0, 0, 128).
        assert_eq!(unpremultiply_argb32(0x80_80_00_00), [255, 0, 0, 128]);
        // 50% alpha mid-gray (128, 128, 128, 128) round-trips cleanly.
        let encoded = premul_argb32([128, 128, 128, 128]);
        assert_eq!(unpremultiply_argb32(encoded), [128, 128, 128, 128]);
        // Out-of-range premultiplied channel (c > a) clamps safely to 255.
        assert_eq!(unpremultiply_argb32(0x40_FF_80_20), [255, 255, 128, 64]);
    }

    #[test]
    fn decode_respects_row_stride_padding_and_crop_clamping() {
        // 3x2 image with 16-byte stride (4 bytes padding per row).
        let stride = 16;
        let mut data = vec![0xAA; stride * 2];
        let pixels = [
            [10, 20, 30, 255],
            [40, 50, 60, 255],
            [70, 80, 90, 255],
            [100, 110, 120, 255],
            [130, 140, 150, 255],
            [160, 170, 180, 255],
        ];
        for row in 0..2 {
            for col in 0..3 {
                let offset = row * stride + col * 4;
                let ne = premul_argb32(pixels[row * 3 + col]).to_ne_bytes();
                data[offset..offset + 4].copy_from_slice(&ne);
            }
        }
        // Crop starting at (1, 0) asking for 10x10 clamps to 2x2.
        let buffer = Argb32Buffer {
            data,
            width: 3,
            height: 2,
            stride,
            crop: Some(PixelRect {
                x: 1,
                y: 0,
                width: 10,
                height: 10,
            }),
        };
        let image = decode(&buffer).unwrap().to_rgba8();
        assert_eq!((image.width(), image.height()), (2, 2));
        assert_eq!(image.get_pixel(0, 0).0, [40, 50, 60, 255]);
        assert_eq!(image.get_pixel(1, 0).0, [70, 80, 90, 255]);
        assert_eq!(image.get_pixel(0, 1).0, [130, 140, 150, 255]);
        assert_eq!(image.get_pixel(1, 1).0, [160, 170, 180, 255]);

        // Off-bounds crop and truncated/zero buffers return None.
        assert!(
            decode(&Argb32Buffer {
                data: vec![0; 16],
                width: 2,
                height: 2,
                stride: 8,
                crop: Some(PixelRect {
                    x: 5,
                    y: 0,
                    width: 2,
                    height: 2,
                }),
            })
            .is_none()
        );
        assert!(
            decode(&Argb32Buffer {
                data: vec![0; 4],
                width: 2,
                height: 2,
                stride: 8,
                crop: None,
            })
            .is_none()
        );
        assert!(
            decode(&Argb32Buffer {
                data: vec![0; 16],
                width: 4,
                height: 1,
                stride: 8,
                crop: None,
            })
            .is_none()
        );
    }

    #[test]
    fn crop_pixel_rect_scales_and_clamps_correctly() {
        // 1x logical rect inside bounds.
        assert_eq!(
            crop_pixel_rect(
                800,
                600,
                1.0,
                1.0,
                Rect {
                    x: 10.0,
                    y: 20.0,
                    width: 100.0,
                    height: 50.0,
                }
            ),
            Some(PixelRect {
                x: 10,
                y: 20,
                width: 100,
                height: 50,
            })
        );
        // 2x HiDPI scale maps logical points to physical pixels.
        assert_eq!(
            crop_pixel_rect(
                1600,
                1200,
                2.0,
                2.0,
                Rect {
                    x: 10.0,
                    y: 20.0,
                    width: 100.0,
                    height: 50.0,
                }
            ),
            Some(PixelRect {
                x: 20,
                y: 40,
                width: 200,
                height: 100,
            })
        );
        // Partially outside negative and positive edges clamps cleanly.
        assert_eq!(
            crop_pixel_rect(
                100,
                80,
                1.0,
                1.0,
                Rect {
                    x: -10.0,
                    y: 60.0,
                    width: 30.0,
                    height: 50.0,
                }
            ),
            Some(PixelRect {
                x: 0,
                y: 60,
                width: 20,
                height: 20,
            })
        );
        // Completely offscreen, empty, or non-finite rects return None.
        for bad in [
            Rect {
                x: 120.0,
                y: 10.0,
                width: 20.0,
                height: 20.0,
            },
            Rect {
                x: -50.0,
                y: 10.0,
                width: 20.0,
                height: 20.0,
            },
            Rect {
                x: 10.0,
                y: 10.0,
                width: 0.0,
                height: 20.0,
            },
            Rect {
                x: f64::NAN,
                y: 10.0,
                width: 20.0,
                height: 20.0,
            },
        ] {
            assert_eq!(crop_pixel_rect(100, 80, 1.0, 1.0, bad), None, "{bad:?}");
        }
    }

    #[test]
    fn bounded_copy_size_caps_extreme_surfaces() {
        assert_eq!(bounded_copy_size(0, 100), None);
        assert_eq!(bounded_copy_size(3840, 2160), Some((3840, 2160)));
        let (w, h) = bounded_copy_size(20_000, 1000).unwrap();
        assert!(w <= MAX_CAPTURE_SIDE && h <= MAX_CAPTURE_SIDE);
        assert!(u64::from(w) * u64::from(h) * 4 <= MAX_CAPTURE_BYTES);
        let (w, h) = bounded_copy_size(10_000, 10_000).unwrap();
        assert!(w <= MAX_CAPTURE_SIDE && h <= MAX_CAPTURE_SIDE);
        assert!(u64::from(w) * u64::from(h) * 4 <= MAX_CAPTURE_BYTES);
    }

    #[test]
    fn cairo_surface_extraction_handles_hidpi_rgb24_and_cropping() {
        // Build a 2x HiDPI RGB24 surface (logical 20x10 -> physical 40x20),
        // with left half red and right half blue.
        let src = cairo::ImageSurface::create(cairo::Format::Rgb24, 40, 20).unwrap();
        src.set_device_scale(2.0, 2.0);
        {
            let ctx = cairo::Context::new(&src).unwrap();
            ctx.set_source_rgb(1.0, 0.0, 0.0);
            ctx.rectangle(0.0, 0.0, 10.0, 10.0);
            ctx.fill().unwrap();
            ctx.set_source_rgb(0.0, 0.0, 1.0);
            ctx.rectangle(10.0, 0.0, 10.0, 10.0);
            ctx.fill().unwrap();
        }
        let surface: &cairo::Surface = &src;

        // Full extraction preserves 2x physical resolution and sets opaque alpha.
        let full_buf = extract_surface(surface, None).unwrap();
        let full_png = png(&Capture(PlatformCapture(full_buf))).unwrap();
        let full_img = image::load_from_memory(&full_png).unwrap().to_rgba8();
        assert_eq!((full_img.width(), full_img.height()), (40, 20));
        assert_eq!(full_img.get_pixel(5, 5).0, [255, 0, 0, 255]);
        assert_eq!(full_img.get_pixel(35, 5).0, [0, 0, 255, 255]);

        // Cropping the right half in logical coordinates (x=10..20, y=2..8)
        // yields 20x12 physical pixels of solid blue.
        let cropped_buf = extract_surface(
            surface,
            Some(Rect {
                x: 10.0,
                y: 2.0,
                width: 10.0,
                height: 6.0,
            }),
        )
        .unwrap();
        let cropped_png = png(&Capture(PlatformCapture(cropped_buf))).unwrap();
        let cropped_img = image::load_from_memory(&cropped_png).unwrap().to_rgba8();
        assert_eq!((cropped_img.width(), cropped_img.height()), (20, 12));
        assert_eq!(cropped_img.get_pixel(0, 0).0, [0, 0, 255, 255]);
        assert_eq!(cropped_img.get_pixel(19, 11).0, [0, 0, 255, 255]);
    }

    #[test]
    fn cairo_surface_extraction_scales_and_crops_oversized_hidpi_surfaces() {
        // 2x HiDPI surface exceeding `MAX_CAPTURE_SIDE` (physical 10_000x40 -> logical 5_000x20):
        // - logical [0..500)    : green (excluded by the cropped capture)
        // - logical [500..2750) : red   (left half of the 4500-wide crop)
        // - logical [2750..5000): blue  (right half of the 4500-wide crop)
        let src = cairo::ImageSurface::create(cairo::Format::Rgb24, 10_000, 40).unwrap();
        src.set_device_scale(2.0, 2.0);
        {
            let ctx = cairo::Context::new(&src).unwrap();
            ctx.set_source_rgb(0.0, 1.0, 0.0);
            ctx.rectangle(0.0, 0.0, 500.0, 20.0);
            ctx.fill().unwrap();
            ctx.set_source_rgb(1.0, 0.0, 0.0);
            ctx.rectangle(500.0, 0.0, 2250.0, 20.0);
            ctx.fill().unwrap();
            ctx.set_source_rgb(0.0, 0.0, 1.0);
            ctx.rectangle(2750.0, 0.0, 2250.0, 20.0);
            ctx.fill().unwrap();
        }
        let surface: &cairo::Surface = &src;

        // Uncropped oversized surface scales down to MAX_CAPTURE_SIDE preserving band positions.
        let full_buf = extract_surface(surface, None).unwrap();
        let expected_full = bounded_copy_size(10_000, 40).unwrap();
        assert_eq!((full_buf.width, full_buf.height), expected_full);
        assert_eq!(full_buf.width, MAX_CAPTURE_SIDE);
        let full_img = decode(&full_buf).unwrap().to_rgba8();
        let mid_y = full_img.height() / 2;
        assert_eq!(full_img.get_pixel(0, mid_y).0, [0, 255, 0, 255]);
        assert_eq!(
            full_img.get_pixel(full_img.width() / 4, mid_y).0,
            [255, 0, 0, 255]
        );
        assert_eq!(
            full_img.get_pixel(full_img.width() - 1, mid_y).0,
            [0, 0, 255, 255]
        );

        // Cropped oversized HiDPI capture (physical 9000x40 at x=1000) triggers the scaled
        // Cairo paint path with a non-zero crop offset; green margin must not appear,
        // left half must be red, and right half must be blue.
        let cropped_buf = extract_surface(
            surface,
            Some(Rect {
                x: 500.0,
                y: 0.0,
                width: 4500.0,
                height: 20.0,
            }),
        )
        .unwrap();
        let expected_crop = bounded_copy_size(9000, 40).unwrap();
        assert_eq!((cropped_buf.width, cropped_buf.height), expected_crop);
        assert_eq!(cropped_buf.width, MAX_CAPTURE_SIDE);
        let cropped_img = decode(&cropped_buf).unwrap().to_rgba8();
        let crop_mid_y = cropped_img.height() / 2;
        let crop_mid_x = cropped_img.width() / 2;
        assert_eq!(cropped_img.get_pixel(0, crop_mid_y).0, [255, 0, 0, 255]);
        assert_eq!(
            cropped_img.get_pixel(crop_mid_x - 16, crop_mid_y).0,
            [255, 0, 0, 255]
        );
        assert_eq!(
            cropped_img.get_pixel(crop_mid_x + 16, crop_mid_y).0,
            [0, 0, 255, 255]
        );
        assert_eq!(
            cropped_img.get_pixel(cropped_img.width() - 1, crop_mid_y).0,
            [0, 0, 255, 255]
        );

        // Final PNG encoding further bounds the oversized cropped capture to MAX_SIDE.
        let encoded = png(&Capture(PlatformCapture(cropped_buf))).unwrap();
        let final_img = image::load_from_memory(&encoded).unwrap().to_rgba8();
        assert_eq!(final_img.width(), MAX_SIDE);
        assert!(final_img.height() > 0 && final_img.height() <= MAX_SIDE);
        let final_mid_y = final_img.height() / 2;
        assert_eq!(final_img.get_pixel(0, final_mid_y).0, [255, 0, 0, 255]);
        assert_eq!(
            final_img.get_pixel(final_img.width() - 1, final_mid_y).0,
            [0, 0, 255, 255]
        );
    }
}
