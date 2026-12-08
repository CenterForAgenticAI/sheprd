use super::*;
use gpui::ClipboardEntry;
use std::path::PathBuf;

fn external_paths(item: Option<ClipboardItem>) -> Vec<PathBuf> {
    match item.as_ref().map(ClipboardItem::entries) {
        Some([ClipboardEntry::ExternalPaths(paths)]) => paths.paths().to_vec(),
        other => panic!("expected only external paths, got {other:?}"),
    }
}

#[test]
fn uri_list_parses_multiple_paths_crlf_lf_comments_and_percent_encoding() {
    let payload = concat!(
        "# Nautilus file copy\r\n",
        "\r\n",
        "file:///home/user/my%20file%20%231%3F.txt\r\n",
        "# file:///ignored/commented.txt\n",
        "file:///home/user/caf%C3%A9-%E6%97%A5%E6%9C%AC%E8%AA%9E.png\n",
        "\n",
        "file://localhost/tmp/local%20dir/notes.md",
    );
    assert_eq!(
        uri_list_paths(payload.as_bytes()),
        [
            PathBuf::from("/home/user/my file #1?.txt"),
            PathBuf::from("/home/user/café-日本語.png"),
            PathBuf::from("/tmp/local dir/notes.md"),
        ]
    );
}

#[test]
fn uri_list_ignores_non_file_schemes_remote_hosts_and_invalid_entries() {
    let mut payload = Vec::new();
    payload.extend_from_slice(
        concat!(
            "https://example.com/report.pdf\r\n",
            "http://localhost/index.html\r\n",
            "ftp://files.example.com/archive.tar.gz\r\n",
            "file://remotehost/share/doc.txt\r\n",
            "file://127.0.0.1/tmp/loopback.txt\r\n",
            "/plain/absolute/path.txt\r\n",
            "file:///tmp/bad%00name.txt\r\n",
        )
        .as_bytes(),
    );
    payload.extend_from_slice(b"\xff\xfe\r\n");
    assert_eq!(uri_list_paths(&payload), Vec::<PathBuf>::new());

    payload.extend_from_slice(b"file:///tmp/kept.txt\r\n");
    assert_eq!(uri_list_paths(&payload), [PathBuf::from("/tmp/kept.txt")]);
}

/// Ignored entries must not consume the `MAX_PATHS + 1` cap and hide later
/// files: a copy one path over the drop limit still fails `quote_paths`.
#[test]
fn uri_list_caps_at_one_past_drop_limit_after_filtering() {
    use crate::window::file_drop::{self, MAX_PATHS, quote_paths};

    let mut payload = String::from("# header\r\n\r\nhttps://example.com/\r\nfile://remote/a\r\n");
    let expected: Vec<_> = (0..=MAX_PATHS)
        .map(|index| PathBuf::from(format!("/tmp/file-{index}.txt")))
        .collect();
    for index in 0..MAX_PATHS + 5 {
        payload.push_str(&format!("file:///tmp/file-{index}.txt\r\n"));
    }

    let parsed = uri_list_paths(payload.as_bytes());
    assert_eq!(parsed, expected);
    assert!(matches!(
        quote_paths(&parsed),
        Err(crate::Error::FileDrop(file_drop::Error::Size))
    ));
}

#[test]
fn wayland_and_x11_file_copies_return_external_paths_and_skip_text_and_images() -> Result<()> {
    let payload = b"file:///tmp/first%20file.txt\r\nfile:///tmp/second.png\r\n";
    let expected = [
        PathBuf::from("/tmp/first file.txt"),
        PathBuf::from("/tmp/second.png"),
    ];

    let mut wayland_calls = 0;
    let wayland_item = read_commands(false, true, true, |program, args, limit, _| {
        wayland_calls += 1;
        assert_eq!(program, "wl-paste");
        assert_eq!(args, ["--no-newline", "--type", "text/uri-list"]);
        assert_eq!(limit, TEXT_LIMIT);
        Ok(Some(payload.to_vec()))
    })?;
    assert_eq!(wayland_calls, 1);
    assert_eq!(external_paths(wayland_item), expected);

    let mut x11_calls = 0;
    let x11_item = read_commands(false, false, true, |program, args, limit, _| {
        x11_calls += 1;
        assert_eq!(program, "xclip");
        assert_eq!(
            args,
            ["-selection", "clipboard", "-t", "text/uri-list", "-o"]
        );
        assert_eq!(limit, TEXT_LIMIT);
        Ok(Some(payload.to_vec()))
    })?;
    assert_eq!(x11_calls, 1);
    assert_eq!(external_paths(x11_item), expected);
    Ok(())
}

#[test]
fn image_only_paste_skips_uri_list() -> Result<()> {
    let png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    for (wayland, x11, expected_program) in [(true, true, "wl-paste"), (false, true, "xclip")] {
        let item = read_commands(true, wayland, x11, |program, args, limit, _| {
            assert_eq!(program, expected_program);
            assert!(!args.contains(&"text/uri-list"));
            assert_eq!(limit, IMAGE_LIMIT);
            Ok(args.contains(&"image/png").then(|| png.clone()))
        })?;
        assert!(matches!(
            item.as_ref().map(ClipboardItem::entries),
            Some([ClipboardEntry::Image(image)]) if image.format == ImageFormat::Png && image.bytes == png
        ));
    }
    Ok(())
}

#[test]
fn non_file_or_empty_uri_list_falls_back_to_plain_text_with_shared_deadline() -> Result<()> {
    for uri_payload in [
        &b""[..],
        b"# only comments\r\n\r\n",
        b"https://example.com/page\r\n",
        b"file://remotehost/share/file.txt\r\n",
        b"\xff\xfe",
    ] {
        let mut calls = Vec::new();
        let mut first_deadline = None;
        let item = read_commands(false, true, true, |program, args, limit, deadline| {
            assert_eq!(program, "wl-paste");
            assert_eq!(limit, TEXT_LIMIT);
            assert_eq!(*first_deadline.get_or_insert(deadline), deadline);
            calls.push(args[2].to_owned());
            match args[2] {
                "text/uri-list" => Ok(Some(uri_payload.to_vec())),
                "text/plain;charset=utf-8" => Ok(Some(b"https://example.com/page".to_vec())),
                other => panic!("unexpected fallback mime type: {other}"),
            }
        })?;
        assert_eq!(calls, ["text/uri-list", "text/plain;charset=utf-8"]);
        assert_eq!(
            item.and_then(|item| item.text()).as_deref(),
            Some("https://example.com/page")
        );
    }
    Ok(())
}

#[test]
fn oversized_uri_list_errors_without_falling_back() {
    let mut calls = 0;
    let result = read_commands(false, true, true, |program, args, limit, _| {
        calls += 1;
        assert_eq!(program, "wl-paste");
        assert_eq!(args, ["--no-newline", "--type", "text/uri-list"]);
        assert_eq!(limit, TEXT_LIMIT);
        Ok(Some(vec![b'a'; TEXT_LIMIT + 1]))
    });
    assert_eq!(calls, 1);
    assert!(matches!(
        result,
        Err(crate::Error::Clipboard(Error::Size { limit: TEXT_LIMIT }))
    ));
}
