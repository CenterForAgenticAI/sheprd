#![allow(clippy::unwrap_used)]

use super::*;
use std::time::Instant;
use writer::Writer;

fn jpeg(w: u32) -> Vec<u8> {
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
        .encode_image(&image::RgbImage::new(w, 3))
        .unwrap();
    jpeg
}

#[cfg(unix)]
#[test]
fn recording_refuses_shared_and_symlinked_directories_before_creating_any_files() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(FILE_NAME);
    fs::create_dir(&root).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o750)).unwrap();
    assert!(Writer::new(&root, 256 << 20).is_err());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);

    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    let link = dir.path().join("redirected");
    symlink(&root, &link).unwrap();
    assert!(Writer::new(&link, 256 << 20).is_err());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn recordings_open_behind_a_linked_parent_but_never_through_a_linked_root() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real");
    fs::create_dir(&real).unwrap();
    let parent = dir.path().join("parent");
    symlink(&real, &parent).unwrap();
    let root = parent.join(FILE_NAME);
    drop(Writer::new(&root, 256 << 20).unwrap());
    assert!(real.join(FILE_NAME).join("index.sqlite3").is_file());
    assert!(list(&root).unwrap().is_empty());

    let linked = dir.path().join("linked");
    symlink(real.join(FILE_NAME), &linked).unwrap();
    assert!(open(&linked, OpenFlags::SQLITE_OPEN_READ_ONLY).is_err());
    assert!(list(&linked).is_err());

    // A linked index would redirect both reads and writes to another library.
    let index = root.join("index.sqlite3");
    let other = real.join("other.sqlite3");
    fs::rename(&index, &other).unwrap();
    symlink(&other, &index).unwrap();
    assert!(list(&root).is_err());
    assert!(Writer::new(&root, 256 << 20).is_err());
}

#[test]
fn local_mp4_replay_survives_restart_and_preserves_variable_frame_times() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(FILE_NAME);
    assert!(list(&root).unwrap().is_empty());
    assert!(!root.exists());
    let mut writer = Writer::new(&root, 256 << 20).unwrap();
    let t = Instant::now();
    let mut movie = None;
    let frame1 = jpeg(4);
    assert!(writer.save(&mut movie, "dev", "Agent", t, b"bad").is_err());
    for ms in [0, 100, 1500] {
        writer
            .save(
                &mut movie,
                "dev",
                "Agent",
                t + Duration::from_millis(ms),
                &frame1,
            )
            .unwrap();
    }
    assert!(list(&root).unwrap().is_empty());
    writer
        .finish(&mut movie, t + Duration::from_secs(3))
        .unwrap();
    let sessions = list(&root).unwrap();
    let s = &sessions[0];
    let video = movie_path(&root, &s.id).unwrap();
    let data = fs::read(&video).unwrap();
    assert_eq!(&data[4..8], b"ftyp");
    assert_eq!(&data[28..32], b"mdat");
    assert_eq!(&data[44 + 3 * frame1.len()..48 + 3 * frame1.len()], b"moov");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            video.metadata().unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(root.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    }
    assert_eq!(s.frames, 3);
    assert_eq!(s.end_ms - s.start_ms, 3000);
    let positions = positions(&root, &s.id).unwrap();
    assert_eq!(
        positions.iter().map(|p| p.at_ms).collect::<Vec<_>>(),
        [0, 100, 1500]
    );
    assert_eq!(frame(&root, &s.id, positions[2]).unwrap(), frame1);
    assert!(delete(&root, "../outside").is_err());
    writer
        .save(&mut movie, "dev", "Other", t, &jpeg(5))
        .unwrap();
    writer
        .finish(&mut movie, t + Duration::from_secs(5))
        .unwrap();
    assert_eq!(list(&root).unwrap().len(), 2);
    writer.set_limit(data.len() as u64).unwrap();
    assert!(!video.exists());
    let remaining = list(&root).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].agent, "Other");
    delete(&root, &remaining[0].id).unwrap();
    assert!(list(&root).unwrap().is_empty());
}

#[test]
fn recording_rotates_on_resize_and_recovers_after_interruption() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(FILE_NAME);
    let writer = Writer::new(&root, 256 << 20).unwrap();
    let mut movie = None;
    let now = Instant::now();
    writer
        .save(&mut movie, "dev", "Agent", now, &jpeg(4))
        .unwrap();
    writer
        .save(
            &mut movie,
            "dev",
            "Agent",
            now + Duration::from_secs(1),
            &jpeg(5),
        )
        .unwrap();
    assert!(Writer::new(&root, 256 << 20).is_err());
    drop(movie);
    drop(writer);
    let _writer = Writer::new(&root, 256 << 20).unwrap();
    assert_eq!(list(&root).unwrap().len(), 1);
    assert!(
        !root
            .read_dir()
            .unwrap()
            .flatten()
            .any(|f| f.path().extension().is_some_and(|ext| ext == "part"))
    );
    assert_eq!(
        root.read_dir()
            .unwrap()
            .flatten()
            .filter(|f| f.path().extension().is_some_and(|ext| ext == "mp4"))
            .count(),
        1
    );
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
    let jpeg = crate::mcp::recording_frame(&mut None,|request| Ok(match request {
        Request::Frame { .. } => json!({"ok":false,"error":"unsupported","message":"no jpeg"}),
        Request::Screenshot => json!({"ok":true,"png":base64::engine::general_purpose::STANDARD.encode(png.get_ref()),"width":16,"height":12}),
        _ => unreachable!(),
    })).unwrap();
    assert_eq!(validate_jpeg_dimensions(&jpeg, (16, 12)), Some((16, 12)));
}
