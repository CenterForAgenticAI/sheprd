#![allow(clippy::unwrap_used)]

use super::*;
use chrono::FixedOffset;
use std::fs;

#[test]
fn sanitizes_machine_names_for_filenames() {
    assert_eq!(sanitize_name("vm-film"), "vm-film");
    assert_eq!(sanitize_name("checkout_7f2a.1"), "checkout_7f2a.1");
    assert_eq!(sanitize_name("my/bad:name?"), "my-bad-name");
    assert_eq!(sanitize_name("..."), "vm");
    assert_eq!(sanitize_name(""), "vm");
}

#[test]
fn formats_capture_stem_with_local_timestamp() {
    let offset = FixedOffset::west_opt(8 * 3600).unwrap();
    let at = offset.with_ymd_and_hms(2026, 12, 28, 14, 30, 5).unwrap();
    assert_eq!(
        capture_stem("vm-film", &at),
        "vm-film 2026-12-28 at 14.30.05"
    );
}

#[test]
fn resolves_configured_location_with_tilde_and_falls_back_to_desktop() {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let desktop = home.join("Desktop");
    let custom = home.join("Pictures/Shots");
    let fallback = root.path().join("tmp");
    fs::create_dir_all(&desktop).unwrap();
    fs::create_dir_all(&custom).unwrap();
    fs::create_dir_all(&fallback).unwrap();

    assert_eq!(
        resolve_directory(Some("~/Pictures/Shots"), Some(&home), &fallback),
        custom
    );
    assert_eq!(
        resolve_directory(Some("~/Missing"), Some(&home), &fallback),
        desktop
    );
    assert_eq!(resolve_directory(None, Some(&home), &fallback), desktop);
    assert_eq!(resolve_directory(None, None, &fallback), fallback);
}

#[test]
fn writes_unique_filenames_without_overwriting_same_second_captures() {
    let dir = tempfile::tempdir().unwrap();
    let (first_path, first_name) =
        write_unique_png(dir.path(), "vm-film 2026-12-28 at 14.30.05", b"png-1").unwrap();
    let (second_path, second_name) =
        write_unique_png(dir.path(), "vm-film 2026-12-28 at 14.30.05", b"png-2").unwrap();

    assert_eq!(first_name, "vm-film 2026-12-28 at 14.30.05.png");
    assert_eq!(second_name, "vm-film 2026-12-28 at 14.30.05 (2).png");
    assert_eq!(fs::read(&first_path).unwrap(), b"png-1");
    assert_eq!(fs::read(&second_path).unwrap(), b"png-2");
}

#[test]
fn failed_write_removes_partial_capture_file_and_preserves_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("partial.png");
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    let err = write_new_file(&path, file, |_| {
        Err(io::Error::new(io::ErrorKind::StorageFull, "disk full"))
    })
    .unwrap_err();
    assert!(!path.exists(), "partial capture file should be removed");
    assert!(matches!(
        err,
        CaptureError::Write { ref source, .. } if source.kind() == io::ErrorKind::StorageFull
    ));
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn encodes_rgb_buffer_to_valid_lossless_png() {
    let rgb = vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255];
    let png = encode_rgb_png(2, 2, &rgb).unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    let decoded = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
        .unwrap()
        .to_rgb8();
    assert_eq!(decoded.dimensions(), (2, 2));
    assert_eq!(decoded.as_raw(), &rgb);
    assert!(matches!(
        encode_rgb_png(2, 2, &[0, 0, 0]),
        Err(CaptureError::Dimensions)
    ));
}
