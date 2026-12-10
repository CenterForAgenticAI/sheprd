use super::*;
use gpui::{Context, IntoElement, Render, Styled as _, TestAppContext, Window, img, px};
use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};

fn jpeg(shade: u8) -> Vec<u8> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, 90)
        .encode_image(&RgbImage::from_pixel(16, 32, Rgb([shade, 0, 0])))
        .expect("encode a frame");
    out
}

fn frame(shade: u8) -> Arc<RenderImage> {
    decode(&jpeg(shade), ImageFormat::Jpeg).expect("decode a frame")
}

#[derive(Default)]
struct Preview(LivePicture);

impl Render for Preview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        img(self.0.current().expect("a frame")).size(px(50.))
    }
}

#[test]
fn decodes_to_the_byte_order_gpui_uploads() {
    let frame = frame(200);
    assert_eq!(frame.size(0).map(|side| side.0), gpui::size(16, 32));
    let pixel = &frame.as_bytes(0).expect("pixels")[..4];
    assert!(pixel[0] < 20 && pixel[2] > 180, "red is third: {pixel:?}");
    assert!(decode(b"\xff\xd8 not a picture", ImageFormat::Jpeg).is_err());
}

/// A few bytes can claim any size, so the claim is checked before decoding.
#[test]
fn a_frame_claiming_a_huge_size_is_refused() {
    // A gray one takes a quarter of the memory until its pixels are expanded.
    let mut gray = Vec::new();
    JpegEncoder::new_with_quality(&mut gray, 90)
        .encode_image(&image::GrayImage::new(16, 32))
        .expect("encode a frame");
    for mut claimed in [jpeg(200), gray] {
        let sof = claimed
            .windows(2)
            .position(|pair| pair == [0xff, 0xc0])
            .expect("SOF0 marker");
        for (width, height) in [
            (60_000u16, 60_000u16),
            (8_192, 8_192),
            (3_841, 1),
            (1, 8_193),
        ] {
            claimed[sof + 5..sof + 7].copy_from_slice(&height.to_be_bytes());
            claimed[sof + 7..sof + 9].copy_from_slice(&width.to_be_bytes());
            assert!(matches!(
                decode(&claimed, ImageFormat::Jpeg),
                Err(image::ImageError::Limits(_))
            ));
        }
    }
}

/// Frames are scaled by width alone, so a tall screen's stay tall.
#[test]
fn a_frame_of_the_tallest_screen_fits() {
    let mut tall = Vec::new();
    JpegEncoder::new_with_quality(&mut tall, 50)
        .encode_image(&RgbImage::new(64, u32::from(MAX_DISPLAY_SIDE)))
        .expect("encode a frame");
    let shown = decode(&tall, ImageFormat::Jpeg).expect("decode a frame");
    assert_eq!(shown.size(0).map(|side| side.0), gpui::size(32, 4_096));
}

/// Each frame is painted by the first draw that has it, with no empty draw
/// in between, and the textures of frames gone by are freed.
#[gpui::test]
fn every_draw_paints_its_frame_and_old_textures_go(cx: &mut TestAppContext) {
    let frames: Vec<_> = (0..4).map(|step| frame(step * 60)).collect();
    let mut first = Preview::default();
    assert!(first.0.show(frames[0].clone()).is_none());
    let (view, cx) = cx.add_window_view(|_, _| first);
    cx.update(|window, _| assert!(window.has_image_atlas_entry(&frames[0])));

    for (index, next) in frames.iter().enumerate().skip(1) {
        view.update(cx, |view, cx| {
            let retired = view.0.show(next.clone());
            release(retired, cx);
            cx.notify();
        });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.has_image_atlas_entry(next), "frame {index} painted");
            let old = index.checked_sub(2).map(|old| &frames[old]);
            assert!(old.is_none_or(|old| !window.has_image_atlas_entry(old)));
        });
    }
}

#[test]
fn showing_the_same_frame_again_retires_nothing() {
    let mut picture = LivePicture::default();
    let (a, b) = (frame(10), frame(20));
    assert!(picture.show(a.clone()).is_none());
    assert!(picture.show(a.clone()).is_none());
    assert!(picture.show(b.clone()).is_none());
    assert!(picture.show(b.clone()).is_none());
    let retired = picture.clear().expect("the frame before");
    assert!(Arc::ptr_eq(&retired, &a));
    assert!(picture.current().is_none());
    assert_eq!(picture.into_textures().count(), 1);
}
