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
