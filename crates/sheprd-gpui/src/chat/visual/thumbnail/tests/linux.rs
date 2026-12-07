use super::*;
use crate::chat::visual::thumbnail::linux::{
    Attempt, CommandSpec, Plan, container, ffmpeg_command, ffmpegthumbnailer_command,
    generate_with, gs_command, pdftoppm_command, read_resized, run_command,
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

fn assert_bounded_png(bytes: &[u8], label: &str) {
    let (width, height) =
        image::ImageReader::with_format(Cursor::new(bytes), image::ImageFormat::Png)
            .into_dimensions()
            .unwrap();
    assert!(width > 0 && width <= 256, "{label}: {width}x{height}");
    assert!(height > 0 && height <= 256, "{label}: {width}x{height}");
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
            "-dPDFFitPage",
            "-g256x256",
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
            "-max_alloc",
            "134217728",
            "-protocol_whitelist",
            "file",
            "-threads",
            "1",
            "-max_pixels",
            "67108864",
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
    assert_eq!(ff_0s.args[12], OsString::from("00:00:00"));
    assert_eq!(ff_0s.output, out_dir.join("ffmpeg-0s.png"));
}

#[test]
fn relative_paths_are_rejected_before_running_any_tool() {
    let out_dir = Path::new("/tmp/sheprd-thumb");
    for (plan, path) in [
        (Plan::Pdf, Path::new("-evil.pdf")),
        (Plan::Pdf, Path::new("relative.pdf")),
        (Plan::VideoBounded, Path::new("-evil.mp4")),
        (Plan::VideoCappedOnly, Path::new("http://example.com/a.mp4")),
    ] {
        let mut called = false;
        let result = generate_with(plan, path, out_dir, |_| {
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
    let bytes = generate_with(Plan::Pdf, path, out_dir, |spec| {
        seen.push(spec.program);
        Attempt::Produced(expected.clone())
    })
    .unwrap();
    assert_eq!(seen, ["pdftoppm"]);
    assert_eq!(bytes, expected);

    seen.clear();
    let bytes = generate_with(Plan::Pdf, path, out_dir, |spec| {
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
    let error = generate_with(Plan::Pdf, path, out_dir, |spec| {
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
    let error = generate_with(Plan::Pdf, path, out_dir, |spec| {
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
    let bytes = generate_with(Plan::VideoBounded, path, out_dir, |spec| {
        seen.push(spec.program);
        Attempt::Produced(expected.clone())
    })
    .unwrap();
    assert_eq!(seen, ["ffmpegthumbnailer"]);
    assert_eq!(bytes, expected);

    // Primary missing, ffmpeg fails at 00:00:01 (sub-second clip), succeeds at 00:00:00.
    let mut calls = Vec::new();
    let bytes = generate_with(Plan::VideoBounded, path, out_dir, |spec| {
        let seek = if spec.program == "ffmpeg" {
            spec.args[12].to_string_lossy().into_owned()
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

    // Unknown track dimensions skip uncapped ffmpegthumbnailer and invoke only ffmpeg.
    let mut capped_calls = Vec::new();
    let bytes = generate_with(Plan::VideoCappedOnly, path, out_dir, |spec| {
        capped_calls.push((spec.program, spec.args[12].to_string_lossy().into_owned()));
        Attempt::Produced(expected.clone())
    })
    .unwrap();
    assert_eq!(capped_calls, vec![("ffmpeg", "00:00:01".into())]);
    assert_eq!(bytes, expected);
}

#[test]
fn video_returns_unavailable_when_no_tool_is_installed_and_stops_on_limit() {
    let path = Path::new("/tmp/clip.mp4");
    let out_dir = Path::new("/tmp/sheprd-thumb");

    // Neither tool installed: ffmpeg is not retried at 00:00:00.
    let mut seen = Vec::new();
    let error = generate_with(Plan::VideoBounded, path, out_dir, |spec| {
        seen.push(spec.program);
        Attempt::MissingTool
    })
    .unwrap_err();
    assert_eq!(seen, ["ffmpegthumbnailer", "ffmpeg"]);
    assert!(matches!(error, thumbnail::Error::Unavailable));

    // Timeout on ffmpegthumbnailer stops immediately without invoking ffmpeg.
    seen.clear();
    let error = generate_with(Plan::VideoBounded, path, out_dir, |spec| {
        seen.push(spec.program);
        Attempt::Failed(thumbnail::Error::Limit)
    })
    .unwrap_err();
    assert_eq!(seen, ["ffmpegthumbnailer"]);
    assert!(matches!(error, thumbnail::Error::Limit));

    // Timeout on ffmpeg 00:00:01 stops immediately without retrying at 00:00:00.
    seen.clear();
    let error = generate_with(Plan::VideoBounded, path, out_dir, |spec| {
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
fn header_validation_rejects_disguised_playlists_and_accepts_containers() {
    let playlists: &[&[u8]] = &[
        b"#EXTM3U\n#EXT-X-TARGETDURATION:10\nhttp://attacker.invalid/seg.ts\n",
        b"<?xml version=\"1.0\"?><MPD><BaseURL>http://attacker.invalid/</BaseURL></MPD>",
        b"ffconcat version 1.0\nfile http://attacker.invalid/clip.mp4\n",
        b"v=0\no=- 0 0 IN IP4 127.0.0.1\n",
    ];
    for ext in ["avi", "m4v", "mkv", "mov", "mp4", "pdf", "webm"] {
        for payload in playlists {
            assert!(
                !container::header_matches_extension(ext, payload),
                "{ext} must reject disguised playlist"
            );
        }
    }

    assert!(container::header_matches_extension(
        "pdf",
        b"%PDF-1.7\n1 0 obj"
    ));
    assert!(container::header_matches_extension(
        "mp4",
        b"\x00\x00\x00\x20ftypisom\x00\x00\x02\x00"
    ));
    assert!(container::header_matches_extension(
        "m4v",
        b"\x00\x00\x00\x18ftypM4V "
    ));
    assert!(container::header_matches_extension(
        "mov",
        b"\x00\x00\x00\x14ftypqt  "
    ));
    assert!(container::header_matches_extension(
        "mkv",
        &[0x1A, 0x45, 0xDF, 0xA3, 0x9F]
    ));
    assert!(container::header_matches_extension(
        "webm",
        &[0x1A, 0x45, 0xDF, 0xA3, 0x01]
    ));
    assert!(container::header_matches_extension(
        "avi",
        b"RIFF\x24\x00\x00\x00AVI LIST"
    ));

    let root = tempfile::tempdir().unwrap();
    let disguised = root.path().join("playlist.mp4");
    std::fs::write(&disguised, playlists[0]).unwrap();
    assert_eq!(
        container::inspect_video(&disguised),
        container::VideoInspection::InvalidHeader
    );
    assert!(matches!(
        thumbnail::draw(&file(&disguised)),
        Err(visual::Error::Thumbnail(thumbnail::Error::Unavailable))
    ));

    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/attachments");
    assert!(container::has_valid_pdf_header(
        &fixtures.join("Review report.pdf")
    ));
    assert_eq!(
        container::inspect_video(&fixtures.join("Video walkthrough.mp4")),
        container::VideoInspection::Bounded
    );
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
                assert_bounded_png(&bytes, spec.program);
            }
            Attempt::MissingTool => {}
            Attempt::Failed(error) => {
                panic!("{} failed on fixture PDF: {error}", spec.program);
            }
        }
    }

    // Verify Ghostscript bounds even a huge page directly to <= 256px.
    let huge_pdf = root.path().join("huge.pdf");
    std::fs::write(
        &huge_pdf,
        b"%PDF-1.4\n\
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n\
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 20000 10000]>>endobj\n\
xref\n0 4\n\
0000000000 65535 f \n\
0000000009 00000 n \n\
0000000052 00000 n \n\
0000000101 00000 n \n\
trailer<</Size 4/Root 1 0 R>>\n\
startxref\n167\n%%EOF\n",
    )
    .unwrap();
    match run_command(&gs_command(&huge_pdf, root.path()), deadline) {
        Attempt::Produced(bytes) => assert_bounded_png(&bytes, "gs-huge"),
        Attempt::MissingTool => {}
        Attempt::Failed(error) => panic!("gs failed on huge-page PDF: {error}"),
    }

    if rendered_any {
        let drawn = thumbnail::draw(&file(&fixture)).unwrap();
        assert!(drawn.width > 0. && drawn.width <= 256.);
        assert!(drawn.height > 0. && drawn.height <= 256.);
        assert!(drawn.texture.as_bytes(0).unwrap().len() <= 256 * 256 * 4);
    }
}

#[test]
fn linux_video_tools_render_fixture_within_bounds_when_installed() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/attachments/Video walkthrough.mp4");
    let root = tempfile::tempdir().unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);

    let mut rendered_any = false;
    match run_command(&ffmpegthumbnailer_command(&fixture, root.path()), deadline) {
        Attempt::Produced(bytes) => {
            rendered_any = true;
            assert_bounded_png(&bytes, "ffmpegthumbnailer");
        }
        Attempt::MissingTool => {}
        Attempt::Failed(error) => {
            panic!("ffmpegthumbnailer failed on fixture video: {error}");
        }
    }

    // Exercise the real `ffmpeg` fallback chain, including the 00:00:01 -> 00:00:00
    // retry on the 1-second fixture clip.
    let mut ffmpeg_missing = false;
    let ffmpeg_result = generate_with(Plan::VideoCappedOnly, &fixture, root.path(), |spec| {
        let attempt = run_command(spec, deadline);
        if matches!(attempt, Attempt::MissingTool) {
            ffmpeg_missing = true;
        }
        attempt
    });
    if !ffmpeg_missing {
        let bytes = ffmpeg_result.unwrap();
        rendered_any = true;
        assert_bounded_png(&bytes, "ffmpeg");
    }

    if rendered_any {
        let drawn = thumbnail::draw(&file(&fixture)).unwrap();
        assert!(drawn.width > 0. && drawn.width <= 256.);
        assert!(drawn.height > 0. && drawn.height <= 256.);
        assert!(drawn.texture.as_bytes(0).unwrap().len() <= 256 * 256 * 4);
    }
}
