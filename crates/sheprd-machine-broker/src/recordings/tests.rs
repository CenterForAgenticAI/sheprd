#![allow(clippy::unwrap_used)]

use super::*;
use writer::{Writer, prune};

#[test]
fn local_replay_survives_restart_and_prunes_oldest_frames() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    assert!(list(&path).unwrap().is_empty());
    assert!(!path.exists());
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
        .encode_image(&image::RgbImage::new(4, 3))
        .unwrap();
    let mut writer = Writer::new(&path).unwrap();
    assert!(writer.save("a", "one", "Agent", 0, b"bad").is_err());
    for (id, at) in [("a", 1), ("b", 2), ("a", 3), ("c", 4)] {
        writer.save(id, "one", "Agent", at, &jpeg).unwrap();
    }
    drop(writer);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
    let sessions = list(&path).unwrap();
    assert_eq!(
        sessions.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
        ["c", "a", "b"]
    );
    assert_eq!(sessions[1].frames, 2);
    let index = positions(&path, "a").unwrap();
    assert_eq!((index[0].at_ms, index[1].at_ms), (1, 3));
    assert_eq!(frame(&path, "a", index[0].id).unwrap(), jpeg);
    assert!(frame(&path, "b", index[0].id).is_err());
    let db = open(&path, OpenFlags::SQLITE_OPEN_READ_WRITE).unwrap();
    prune(&db, 2, 4, 4 * jpeg.len() as i64).unwrap();
    assert!(positions(&path, "b").unwrap().is_empty());
    prune(&db, 2, 2, 4 * jpeg.len() as i64).unwrap();
    assert!(frame(&path, "a", index[0].id).is_err());
    prune(&db, 2, 2, jpeg.len() as i64).unwrap();
    assert_eq!(list(&path).unwrap(), sessions[..1]);
    delete(&path, "c").unwrap();
    assert!(list(&path).unwrap().is_empty());
}

#[test]
fn recording_a_png_only_guest_falls_back_to_a_bounded_jpeg() {
    use base64::Engine as _;
    use serde_json::json;
    use sheprd_machine_protocol::Request;

    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(16, 12)
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let jpeg = crate::mcp::recording_frame(|request| Ok(match request {
        Request::Frame { .. } => json!({"ok":false,"error":"unsupported","message":"no jpeg"}),
        Request::Screenshot => json!({"ok":true,"png":base64::engine::general_purpose::STANDARD.encode(png.get_ref()),"width":16,"height":12}),
        _ => unreachable!(),
    })).unwrap();
    assert_eq!(validate_jpeg_dimensions(&jpeg, (16, 12)), Some((16, 12)));
}
