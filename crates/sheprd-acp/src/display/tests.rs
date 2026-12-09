#![allow(clippy::expect_used)]

use super::*;
use sheprd_chat_protocol::screen::{
    AndroidTransport, DisplayKind, HEADER_LEN, decode_header, encode_config, read_handshake,
};
use std::io::{BufReader, Cursor};

#[test]
fn parses_adb_devices_l_and_filters_unsafe_serials() {
    let raw = "\
List of devices attached
R3CT10ABCDE            device usb:1-2 product:panther model:Pixel_9_Pro device:panther transport_id:1
emulator-5554          device product:sdk_gphone64_arm64 model:sdk_gphone64_arm64 device:emu64a transport_id:2
192.168.1.55:5555      unauthorized transport_id:3
-bad-option            device model:Evil
bad;shell              device model:Evil2
";
    let list = adb::parse_devices_l(raw);
    assert_eq!(list.len(), 3);

    assert_eq!(list[0].id, "android:R3CT10ABCDE");
    assert_eq!(list[0].kind, DisplayKind::AndroidDevice);
    assert_eq!(list[0].label, "Pixel 9 Pro");
    assert_eq!(list[0].transport, Some(AndroidTransport::Usb));
    assert!(list[0].online);

    assert_eq!(list[1].id, "android:emulator-5554");
    assert_eq!(list[1].transport, Some(AndroidTransport::Emulator));
    assert!(list[1].online);

    assert_eq!(list[2].id, "android:192.168.1.55:5555");
    assert_eq!(list[2].state, "unauthorized");
    assert_eq!(list[2].transport, Some(AndroidTransport::Tcp));
    assert!(!list[2].online);
}

#[test]
fn parses_android_raw_screencap_v1_and_v2_and_encodes_jpeg() {
    let (w, h) = (4u32, 6u32);
    let mut pixels = Vec::with_capacity((w * h * 4) as usize);
    for i in 0..(w * h) {
        pixels.extend_from_slice(&[(i * 10) as u8, 128, 200, 255]);
    }
    // v1 12-byte header (RGBA_8888 = 1)
    let mut v1 = Vec::new();
    v1.extend_from_slice(&w.to_le_bytes());
    v1.extend_from_slice(&h.to_le_bytes());
    v1.extend_from_slice(&1u32.to_le_bytes());
    v1.extend_from_slice(&pixels);
    let parsed_v1 = adb::parse_raw_screencap(&v1).expect("parse v1 screencap");
    assert_eq!((parsed_v1.width, parsed_v1.height), (4, 6));
    assert_eq!(parsed_v1.rgba.len(), pixels.len());

    // v2 16-byte header with colorspace field (BGRA_8888 = 5 -> swapped to RGBA)
    let mut v2 = Vec::new();
    v2.extend_from_slice(&w.to_le_bytes());
    v2.extend_from_slice(&h.to_le_bytes());
    v2.extend_from_slice(&5u32.to_le_bytes());
    v2.extend_from_slice(&1u32.to_le_bytes()); // colorspace
    v2.extend_from_slice(&pixels);
    let parsed_v2 = adb::parse_raw_screencap(&v2).expect("parse v2 screencap");
    assert_eq!(parsed_v2.rgba[0], pixels[2]);
    assert_eq!(parsed_v2.rgba[2], pixels[0]);

    let jpeg =
        encode_rgba_jpeg(w, h, parsed_v1.rgba, StreamSpec::new(480, 60, 10)).expect("encode jpeg");
    assert_eq!(&jpeg[0..2], &[0xFF, 0xD8]);
}

#[test]
fn parses_ppm_p6_and_skips_comments() {
    let mut ppm = b"P6\n# grim capture\n2 2\n255\n".to_vec();
    ppm.extend_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]);
    let (w, h, rgb) = host::parse_ppm_p6(&ppm).expect("parse ppm");
    assert_eq!((w, h), (2, 2));
    assert_eq!(rgb.len(), 12);
}

#[test]
fn demuxes_back_to_back_mjpeg_frames_without_losing_bytes() {
    let f1 = vec![0xFF, 0xD8, 0x01, 0x02, 0xFF, 0xD9];
    let f2 = vec![0xFF, 0xD8, 0x03, 0x04, 0x05, 0xFF, 0xD9];
    let mut combined = Vec::new();
    combined.extend_from_slice(&f1);
    combined.extend_from_slice(&f2);

    let mut reader = BufReader::new(Cursor::new(combined));
    assert_eq!(scrcpy::read_next_jpeg(&mut reader).expect("f1"), Some(f1));
    assert_eq!(scrcpy::read_next_jpeg(&mut reader).expect("f2"), Some(f2));
    assert_eq!(scrcpy::read_next_jpeg(&mut reader).expect("eof"), None);
}

#[test]
fn emitter_skips_identical_hashes_and_control_reader_applies_shcf() {
    let jpeg = encode_rgb_jpeg(4, 4, vec![120; 4 * 4 * 3], StreamSpec::new(480, 60, 10))
        .expect("encode jpeg");
    let mut out = Vec::new();
    {
        let mut emitter = FrameEmitter::new(&mut out);
        emitter
            .send_handshake(4, 4, "test")
            .expect("write handshake");
        assert!(emitter.emit_jpeg(4, 4, 111, &jpeg, false).expect("first"));
        // Same hash without force emits 0 bytes.
        assert!(!emitter.emit_jpeg(4, 4, 111, &jpeg, false).expect("dup"));
        // Changed hash emits again.
        assert!(emitter.emit_jpeg(4, 4, 222, &jpeg, false).expect("second"));
    }

    let mut cursor = Cursor::new(out);
    let hs = read_handshake(&mut cursor).expect("read handshake");
    assert!(hs.ok && hs.stream);
    assert_eq!(hs.backend.as_deref(), Some("test"));

    let mut hdr_buf = [0u8; HEADER_LEN];
    cursor.read_exact(&mut hdr_buf).expect("hdr 1");
    let h1 = decode_header(&hdr_buf).expect("decode 1");
    assert_eq!(h1.hash, 111);
    let mut payload = vec![0u8; h1.jpeg_len];
    cursor.read_exact(&mut payload).expect("body 1");

    cursor.read_exact(&mut hdr_buf).expect("hdr 2");
    let h2 = decode_header(&hdr_buf).expect("decode 2");
    assert_eq!(h2.hash, 222);

    // Control reader applies SHCF then stops on EOF.
    let ctl = StreamControl::new(StreamSpec::new(960, 62, 20));
    let packet = encode_config(StreamSpec::new(480, 45, 2));
    spawn_control_reader(Cursor::new(packet), ctl.clone());
    ctl.wait(0, Duration::from_secs(2));
    assert_eq!(ctl.spec(), StreamSpec::new(480, 45, 2));
}
