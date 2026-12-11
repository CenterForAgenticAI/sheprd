use super::*;
use image::{RgbImage, codecs::jpeg::JpegEncoder};
use sheprd_chat_protocol::screen::{StreamHandshake, encode_header, write_handshake};

fn packet(hash: u64, jpeg: &[u8]) -> Vec<u8> {
    let mut out = encode_header(FrameHeader {
        screen_w: 108,
        screen_h: 240,
        hash,
        flags: 0,
        jpeg_len: jpeg.len(),
    })
    .to_vec();
    out.extend_from_slice(jpeg);
    out
}

/// A frame reaches the viewer already decoded, and one that does not decode
/// leaves the last good one up.
#[test]
fn a_broken_frame_keeps_the_last_picture() {
    let mut good = Vec::new();
    JpegEncoder::new_with_quality(&mut good, 60)
        .encode_image(&RgbImage::new(54, 120))
        .expect("encode a frame");
    // Cut after its size, so the size checks pass and the decoder fails.
    let sof = good
        .windows(2)
        .position(|pair| pair == [0xff, 0xc0])
        .expect("SOF0 marker");
    let broken = &good[..sof + 19];
    assert!(validate_jpeg_dimensions(broken, (108, 240)).is_some());

    let mut bytes = Vec::new();
    write_handshake(
        &mut bytes,
        &StreamHandshake {
            ok: true,
            stream: true,
            width: 108,
            height: 240,
            backend: Some("adb-raw".into()),
            code: None,
            message: None,
        },
    )
    .expect("handshake");
    bytes.extend(packet(1, &good));
    bytes.extend(packet(2, broken));

    let spec = StreamSpec::new(960, 62, 20);
    let shared = Arc::new(SharedStream::new(
        spec,
        Instant::now() + Duration::from_secs(30),
    ));
    let (wake, _woken) = mpsc::sync_channel(1);
    consume_stream(std::io::Cursor::new(bytes), spec, &shared, &wake);

    let (snapshot, _) = shared.snapshot();
    assert_eq!(snapshot.status, StreamStatus::Stopped);
    let frame = snapshot.frame.expect("the good frame");
    assert_eq!(frame.hash, format!("{:016x}", 1));
    assert_eq!(
        frame.texture.size(0).map(|side| side.0),
        gpui::size(54, 120)
    );
}
