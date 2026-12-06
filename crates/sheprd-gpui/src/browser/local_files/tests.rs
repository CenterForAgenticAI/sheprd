#![allow(clippy::unwrap_used)]
use super::*;

#[test]
fn files_are_read_only_from_inside_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let site = dir.path().join("site");
    std::fs::create_dir_all(site.join("css")).unwrap();
    std::fs::write(site.join("index.html"), "<h1>hi</h1>").unwrap();
    std::fs::write(site.join("css/app.css"), "h1{}").unwrap();
    std::fs::write(site.join(".env"), "SECRET=1").unwrap();
    std::fs::create_dir_all(site.join(".hidden")).unwrap();
    std::fs::write(site.join(".hidden/a.txt"), "no").unwrap();
    std::fs::write(dir.path().join("secret.txt"), "no").unwrap();

    let served = read(&site, "/").unwrap();
    assert_eq!(
        (
            served.bytes.as_slice(),
            served.content_type,
            served.markdown
        ),
        (&b"<h1>hi</h1>"[..], "text/html; charset=utf-8", false)
    );
    assert_eq!(
        read(&site, "/css/app.css").unwrap().content_type,
        "text/css; charset=utf-8"
    );
    assert_eq!(read(&site, "/missing.html"), Err(404));
    assert_eq!(read(&site, "/../secret.txt"), Err(404));
    assert_eq!(read(&site, "/%2e%2e/secret.txt"), Err(404));
    assert_eq!(read(&site, "/.env"), Err(404));
    assert_eq!(read(&site, "/.hidden/a.txt"), Err(404));
    assert_eq!(read(&site, "/css"), Err(404));

    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path().join("secret.txt"), site.join("link.txt")).unwrap();
        assert_eq!(read(&site, "/link.txt"), Err(403));
    }
}

#[test]
fn oversized_files_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let site = dir.path().join("site");
    std::fs::create_dir_all(&site).unwrap();
    std::fs::write(site.join("big.txt"), "0123456789").unwrap();
    assert_eq!(read_bounded(&site, "/big.txt", 9), Err(413));
    assert!(read_bounded(&site, "/big.txt", 10).is_ok());
}

#[test]
fn markdown_files_are_served_rendered() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("plan.md"), "# Plan\n\n<script>x</script>\n").unwrap();
    std::fs::write(dir.path().join("NOTES.MARKDOWN"), b"# caf\xff\n").unwrap();
    std::fs::write(dir.path().join("notes.txt"), "# raw").unwrap();

    let served = read(dir.path(), "/plan.md").unwrap();
    let page = String::from_utf8(served.bytes).unwrap();
    assert_eq!(served.content_type, "text/html; charset=utf-8");
    assert!(served.markdown);
    assert!(page.contains("<h1 id=\"user-content-plan\">Plan</h1>"));
    assert!(!page.contains("<script"));

    let served = read(dir.path(), "/NOTES.MARKDOWN").unwrap();
    assert_eq!(served.content_type, "text/html; charset=utf-8");
    assert!(served.markdown);
    assert!(
        String::from_utf8(served.bytes)
            .unwrap()
            .contains("<title>caf\u{fffd}</title>")
    );

    let served = read(dir.path(), "/notes.txt").unwrap();
    assert_eq!(
        (served.bytes, served.content_type, served.markdown),
        (b"# raw".to_vec(), "text/plain; charset=utf-8", false)
    );
}
