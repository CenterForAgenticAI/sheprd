use super::*;
use crate::chat::visual::thumbnail::linux::{
    Attempt, CommandSpec, ffmpeg_command, ffmpegthumbnailer_command, generate_with, gs_command,
    pdftoppm_command, read_resized, run_command,
};
use std::{
    ffi::OsString,
    io::Cursor,
    path::Path,
    time::{Duration, Instant},
};

fn os_args(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::RgbaImage::new(width, height)
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    bytes
}

#[test]
fn pdftoppm_command_arguments_guard_against_flag_filenames() {
    let input = Path::new("/tmp/attachments/-flag-name.pdf");
    let out_dir = Path::new("/tmp/sheprd-thumb");
    let spec = pdftoppm_command(input, out_dir);
    assert_eq!(spec.program, "pdftoppm");
    assert!(!spec.resize_output);
    assert_eq!(spec.output, out_dir.join("pdftoppm.png"));
    assert_eq!(
        spec.args,
        os_args(&[
            "-png",
            "-singlefile",
            "-f",
            "1",
            "-l",
            "1",
            "-scale-to",
            "256",
            "--",
            "/tmp/attachments/-flag-name.pdf",
            "/tmp/sheprd-thumb/pdftoppm",
        ])
    );
}

#[test]
fn gs_command_arguments_use_safer_single_page_png_output() {
    let input = Path::new("/tmp/attachments/-flag-name.pdf");
    let out_dir = Path::new("/tmp/sheprd-thumb");
    let spec = gs_command(input, out_dir);
    assert_eq!(spec.program, "gs");
    assert!(spec.resize_output);
    assert_eq!(spec.output, out_dir.join("gs.png"));
    assert_eq!(
        spec.args,
        os_args(&[
            "-dSAFER",
            "-dBATCH",
            "-dNOPAUSE",
            "-sDEVICE=png16m",
            "-dFirstPage=1",
            "-dLastPage=1",
            "-r72",
            "-sOutputFile=/tmp/sheprd-thumb/gs.png",
            "-f",
            "/tmp/attachments/-flag-name.pdf",
        ])
    );
}

#[test]
fn ffmpegthumbnailer_and_ffmpeg_command_arguments_match_expected_flags() {
    let input = Path::new("/tmp/attachments/-clip.mp4");
    let out_dir = Path::new("/tmp/sheprd-thumb");

    let thumb = ffmpegthumbnailer_command(input, out_dir);
    assert_eq!(thumb.program, "ffmpegthumbnailer");
    assert!(!thumb.resize_output);
    assert_eq!(thumb.output, out_dir.join("ffmpegthumbnailer.png"));
    assert_eq!(
        thumb.args,
        os_args(&[
            "-i",
            "/tmp/attachments/-clip.mp4",
            "-o",
            "/tmp/sheprd-thumb/ffmpegthumbnailer.png",
            "-s",
            "256",
            "-c",
            "png",
        ])
    );

    let ff_1s = ffmpeg_command(input, out_dir, "00:00:01", "ffmpeg-1s.png");
    assert_eq!(ff_1s.program, "ffmpeg");
    assert!(!ff_1s.resize_output);
    assert_eq!(ff_1s.output, out_dir.join("ffmpeg-1s.png"));
    assert_eq!(
        ff_1s.args,
        os_args(&[
            "-y",
            "-v",
            "error",
            "-ss",
            "00:00:01",
            "-i",
            "/tmp/attachments/-clip.mp4",
            "-frames:v",
            "1",
            "-vf",
            "scale='min(256,iw)':'min(256,ih)':force_original_aspect_ratio=decrease",
            "/tmp/sheprd-thumb/ffmpeg-1s.png",
        ])
    );

    let ff_0s = ffmpeg_command(input, out_dir, "00:00:00", "ffmpeg-0s.png");
    assert_eq!(ff_0s.args[4], OsString::from("00:00:00"));
    assert_eq!(ff_0s.output, out_dir.join("ffmpeg-0s.png"));
}

#[test]
fn relative_paths_are_rejected_before_running_any_tool() {
    let out_dir = Path::new("/tmp/sheprd-thumb");
    for (kind, path) in [
        (thumbnail::Kind::Pdf, Path::new("-evil.pdf")),
        (thumbnail::Kind::Pdf, Path::new("relative.pdf")),
        (thumbnail::Kind::Video, Path::new("-evil.mp4")),
        (
            thumbnail::Kind::Video,
            Path::new("http://example.com/a.mp4"),
        ),
    ] {
        let mut called = false;
        let result = generate_with(kind, path, out_dir, |_| {
            called = true;
            Attempt::MissingTool
        });
        assert!(matches!(result, Err(thumbnail::Error::Unavailable)));
        assert!(!called, "tool must not run for non-absolute path {path:?}");
    }
}

#[test]
fn pdf_uses_pdftoppm_first_and_falls_back_to_gs_only_when_missing() {
    let path = Path::new("/tmp/report.pdf");
    let out_dir = Path::new("/tmp/sheprd-thumb");
    let expected = png_bytes(16, 16);

    let mut seen = Vec::new();
    let bytes = generate_with(thumbnail::Kind::Pdf, path, out_dir, |spec| {
        seen.push(spec.program);
        Attempt::Produced(expected.clone())
    })
    .unwrap();
    assert_eq!(seen, ["pdftoppm"]);
    assert_eq!(bytes, expected);

    seen.clear();
    let bytes = generate_with(thumbnail::Kind::Pdf, path, out_dir, |spec| {
        seen.push(spec.program);
        if spec.program == "pdftoppm" {
            Attempt::MissingTool
        } else {
            Attempt::Produced(expected.clone())
        }
    })
    .unwrap();
    assert_eq!(seen, ["pdftoppm", "gs"]);
    assert_eq!(bytes, expected);

    seen.clear();
    let error = generate_with(thumbnail::Kind::Pdf, path, out_dir, |spec| {
        seen.push(spec.program);
        Attempt::Failed(thumbnail::Error::Unavailable)
    })
    .unwrap_err();
    assert_eq!(seen, ["pdftoppm"]);
    assert!(matches!(error, thumbnail::Error::Unavailable));
}

#[test]
fn pdf_returns_unavailable_when_both_tools_are_missing() {
    let path = Path::new("/tmp/report.pdf");
    let out_dir = Path::new("/tmp/sheprd-thumb");
    let mut seen = Vec::new();
    let error = generate_with(thumbnail::Kind::Pdf, path, out_dir, |spec| {
        seen.push(spec.program);
        Attempt::MissingTool
    })
    .unwrap_err();
    assert_eq!(seen, ["pdftoppm", "gs"]);
    assert!(matches!(error, thumbnail::Error::Unavailable));
}

#[test]
fn video_prefers_ffmpegthumbnailer_then_ffmpeg_at_one_second_then_zero() {
    let path = Path::new("/tmp/clip.mp4");
    let out_dir = Path::new("/tmp/sheprd-thumb");
    let expected = png_bytes(16, 9);

    // Primary tool succeeds: ffmpeg is never invoked.
    let mut seen = Vec::new();
    let bytes = generate_with(thumbnail::Kind::Video, path, out_dir, |spec| {
        seen.push((spec.program, spec.args.get(4).cloned()));
        Attempt::Produced(expected.clone())
    })
    .unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, "ffmpegthumbnailer");
    assert_eq!(bytes, expected);

    // Primary missing, ffmpeg fails at 00:00:01 (sub-second clip), succeeds at 00:00:00.
    let mut calls = Vec::new();
    let bytes = generate_with(thumbnail::Kind::Video, path, out_dir, |spec| {
        let seek = if spec.program == "ffmpeg" {
            spec.args[4].to_string_lossy().into_owned()
        } else {
            String::new()
        };
        calls.push((spec.program, seek.clone()));
        match (spec.program, seek.as_str()) {
            ("ffmpegthumbnailer", _) => Attempt::MissingTool,
            ("ffmpeg", "00:00:01") => Attempt::Failed(thumbnail::Error::Unavailable),
            ("ffmpeg", "00:00:00") => Attempt::Produced(expected.clone()),
            _ => unreachable!(),
        }
    })
    .unwrap();
    assert_eq!(
        calls,
        vec![
            ("ffmpegthumbnailer", String::new()),
            ("ffmpeg", "00:00:01".into()),
            ("ffmpeg", "00:00:00".into()),
        ]
    );
    assert_eq!(bytes, expected);
}

#[test]
fn video_returns_unavailable_when_no_tool_is_installed_and_stops_on_limit() {
    let path = Path::new("/tmp/clip.mp4");
    let out_dir = Path::new("/tmp/sheprd-thumb");

    // Neither tool installed: ffmpeg is not retried at 00:00:00.
    let mut seen = Vec::new();
    let error = generate_with(thumbnail::Kind::Video, path, out_dir, |spec| {
        seen.push(spec.program);
        Attempt::MissingTool
    })
    .unwrap_err();
    assert_eq!(seen, ["ffmpegthumbnailer", "ffmpeg"]);
    assert!(matches!(error, thumbnail::Error::Unavailable));

    // Timeout on ffmpegthumbnailer stops immediately without invoking ffmpeg.
    seen.clear();
    let error = generate_with(thumbnail::Kind::Video, path, out_dir, |spec| {
        seen.push(spec.program);
        Attempt::Failed(thumbnail::Error::Limit)
    })
    .unwrap_err();
    assert_eq!(seen, ["ffmpegthumbnailer"]);
    assert!(matches!(error, thumbnail::Error::Limit));

    // Timeout on ffmpeg 00:00:01 stops immediately without retrying at 00:00:00.
    seen.clear();
    let error = generate_with(thumbnail::Kind::Video, path, out_dir, |spec| {
        seen.push(spec.program);
        if spec.program == "ffmpegthumbnailer" {
            Attempt::MissingTool
        } else {
            Attempt::Failed(thumbnail::Error::Limit)
        }
    })
    .unwrap_err();
    assert_eq!(seen, ["ffmpegthumbnailer", "ffmpeg"]);
    assert!(matches!(error, thumbnail::Error::Limit));
}

#[test]
fn read_resized_preserves_bounded_images_and_scales_down_large_ones() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("gs.png");

    let small = png_bytes(120, 80);
    std::fs::write(&path, &small).unwrap();
    assert_eq!(read_resized(&path).unwrap(), small);

    image::RgbaImage::new(360, 480).save(&path).unwrap();
    let resized = read_resized(&path).unwrap();
    let (width, height) =
        image::ImageReader::with_format(Cursor::new(&resized), image::ImageFormat::Png)
            .into_dimensions()
            .unwrap();
    assert_eq!((width, height), (192, 256));

    image::RgbaImage::new(600, 200).save(&path).unwrap();
    let resized = read_resized(&path).unwrap();
    let (width, height) =
        image::ImageReader::with_format(Cursor::new(&resized), image::ImageFormat::Png)
            .into_dimensions()
            .unwrap();
    assert!(width <= 256 && height <= 256);
    assert_eq!(width, 256);
    assert!(height > 0);
}

#[test]
fn read_resized_enforces_byte_and_dimension_limits_and_preserves_errors() {
    use std::error::Error as _;
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("gs.png");

    std::fs::File::create(&path)
        .unwrap()
        .set_len(2 * 1024 * 1024 + 1)
        .unwrap();
    assert!(matches!(read_resized(&path), Err(thumbnail::Error::Limit)));

    std::fs::write(&path, b"not a png").unwrap();
    let error = read_resized(&path).unwrap_err();
    assert!(matches!(error, thumbnail::Error::Decode(_)));
    assert!(error.source().is_some());

    std::fs::remove_file(&path).unwrap();
    let error = read_resized(&path).unwrap_err();
    assert!(matches!(error, thumbnail::Error::Io(_)));
    assert!(error.source().is_some());
}

#[test]
fn run_command_reports_missing_tools_expired_deadlines_and_missing_outputs() {
    let root = tempfile::tempdir().unwrap();
    let output = root.path().join("out.png");
    let deadline = Instant::now() + Duration::from_secs(5);

    let missing = CommandSpec {
        program: "sheprd-nonexistent-thumbnail-tool-for-test",
        args: Vec::new(),
        output: output.clone(),
        resize_output: false,
    };
    assert!(matches!(
        run_command(&missing, deadline),
        Attempt::MissingTool
    ));

    // Expired deadline returns Limit without spawning.
    let expired = Instant::now().checked_sub(Duration::from_secs(1)).unwrap();
    assert!(matches!(
        run_command(&missing, expired),
        Attempt::Failed(thumbnail::Error::Limit)
    ));

    // A tool that exits 0 without writing its output maps cleanly to Unavailable.
    let no_output = CommandSpec {
        program: "true",
        args: Vec::new(),
        output,
        resize_output: false,
    };
    assert!(matches!(
        run_command(&no_output, deadline),
        Attempt::Failed(thumbnail::Error::Unavailable)
    ));
}

#[test]
fn linux_pdf_tools_render_fixture_within_bounds_when_installed() {
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/attachments/Review report.pdf");
    let root = tempfile::tempdir().unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);

    let mut rendered_any = false;
    for spec in [
        pdftoppm_command(&fixture, root.path()),
        gs_command(&fixture, root.path()),
    ] {
        match run_command(&spec, deadline) {
            Attempt::Produced(bytes) => {
                rendered_any = true;
                let (width, height) =
                    image::ImageReader::with_format(Cursor::new(&bytes), image::ImageFormat::Png)
                        .into_dimensions()
                        .unwrap();
                assert!(
                    width > 0 && width <= 256,
                    "{}: {width}x{height}",
                    spec.program
                );
                assert!(
                    height > 0 && height <= 256,
                    "{}: {width}x{height}",
                    spec.program
                );
            }
            Attempt::MissingTool => {}
            Attempt::Failed(error) => {
                panic!("{} failed on fixture PDF: {error}", spec.program);
            }
        }
    }

    if rendered_any {
        let drawn = thumbnail::draw(&file(&fixture)).unwrap();
        assert!(drawn.width > 0. && drawn.width <= 256.);
        assert!(drawn.height > 0. && drawn.height <= 256.);
        assert!(drawn.texture.as_bytes(0).unwrap().len() <= 256 * 256 * 4);
    }
}
