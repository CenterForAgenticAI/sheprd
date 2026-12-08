#![allow(clippy::unwrap_used)]
use super::*;
use std::fs;

/// The fetch script run on this machine, as an SSH host would run it.
fn get(root: &Path, request: &str) -> Result<ServedFile, u16> {
    get_bounded(root, request, MAX_FILE_BYTES)
}

fn get_bounded(root: &Path, request: &str, max: u64) -> Result<ServedFile, u16> {
    let cancelled = AtomicBool::new(false);
    fetch(
        &ConnectTarget::Local,
        root.to_str().unwrap(),
        request,
        max,
        &cancelled,
    )
}

/// A page folder inside a private directory, resolved so link checks see
/// the same path the script does (`/var` is a link on macOS).
fn page_folder() -> (tempfile::TempDir, std::path::PathBuf) {
    // Not tempfile's default `.tmp` prefix: hidden folders are refused.
    let dir = tempfile::Builder::new()
        .prefix("host-page-")
        .tempdir()
        .unwrap();
    let base = dir.path().canonicalize().unwrap();
    let page = base.join("page");
    fs::create_dir_all(page.join("assets")).unwrap();
    fs::write(page.join("index.html"), "<link href=assets/site.css>").unwrap();
    fs::write(page.join("assets/site.css"), "body{}").unwrap();
    fs::write(base.join("secret.txt"), "secret").unwrap();
    (dir, page)
}

#[test]
fn serves_the_page_and_its_sibling_files() {
    let (_dir, page) = page_folder();
    let served = get(&page, "/index.html").unwrap();
    assert_eq!(served.bytes, b"<link href=assets/site.css>");
    assert_eq!(served.content_type, "text/html; charset=utf-8");
    let css = get(&page, "/assets/site.css").unwrap();
    assert_eq!(css.bytes, b"body{}");
    assert_eq!(css.content_type, "text/css; charset=utf-8");
    // A folder's address serves its index.
    assert_eq!(get(&page, "/").unwrap().bytes, served.bytes);
}

#[test]
fn serves_names_that_need_escaping() {
    let (_dir, page) = page_folder();
    fs::write(page.join("a b'c.txt"), "quoted").unwrap();
    assert_eq!(get(&page, "/a%20b'c.txt").unwrap().bytes, b"quoted");
}

#[test]
fn renders_markdown_as_a_page() {
    let (_dir, page) = page_folder();
    fs::write(page.join("notes.md"), "# Title\n\n<script>x()</script>").unwrap();
    let served = get(&page, "/notes.md").unwrap();
    assert!(served.markdown);
    let html = String::from_utf8(served.bytes).unwrap();
    assert!(html.contains("Title"));
    assert!(!html.contains("<script>x()"));
}

#[test]
fn refuses_paths_that_leave_the_folder() {
    let (_dir, page) = page_folder();
    assert_eq!(get(&page, "/../secret.txt").unwrap_err(), 404);
    assert_eq!(get(&page, "/assets/../../secret.txt").unwrap_err(), 404);
    assert_eq!(get(&page, "/%2e%2e/secret.txt").unwrap_err(), 404);
    assert_eq!(get(&page, "/.hidden").unwrap_err(), 404);
    assert_eq!(get(&page, "/a%00b").unwrap_err(), 404);
}

#[cfg(unix)]
#[test]
fn refuses_links_that_lead_out_of_the_folder() {
    let (_dir, page) = page_folder();
    let outside = page.parent().unwrap();
    std::os::unix::fs::symlink(outside, page.join("up")).unwrap();
    std::os::unix::fs::symlink(outside.join("secret.txt"), page.join("leak.txt")).unwrap();
    std::os::unix::fs::symlink(page.join("index.html"), page.join("alias.html")).unwrap();
    assert_eq!(get(&page, "/up/secret.txt").unwrap_err(), 403);
    assert_eq!(get(&page, "/leak.txt").unwrap_err(), 403);
    // Even a link that stays inside is refused: only the host resolves it.
    assert_eq!(get(&page, "/alias.html").unwrap_err(), 403);
}

#[cfg(unix)]
#[test]
fn refuses_a_folder_that_resolves_to_the_root_or_holds_home() {
    let (dir, _page) = page_folder();
    let base = dir.path().canonicalize().unwrap();
    let to_root = base.join("to-root");
    std::os::unix::fs::symlink("/", &to_root).unwrap();
    assert_eq!(get(&to_root, "/etc/hosts").unwrap_err(), 403);
    let home = std::env::var("HOME").unwrap();
    let home = Path::new(&home).canonicalize().unwrap();
    assert_eq!(get(&home, "/x.txt").unwrap_err(), 403);
    if let Some(parent) = home.parent().filter(|parent| *parent != Path::new("/")) {
        assert_eq!(get(parent, "/x.txt").unwrap_err(), 403);
    }
}

#[test]
fn reports_missing_files_and_folders() {
    let (_dir, page) = page_folder();
    assert_eq!(get(&page, "/nope.html").unwrap_err(), 404);
    assert_eq!(get(&page, "/assets").unwrap_err(), 404);
    assert_eq!(get(&page.join("gone"), "/index.html").unwrap_err(), 404);
}

#[test]
fn refuses_files_over_the_limit() {
    let (_dir, page) = page_folder();
    fs::write(page.join("big.bin"), vec![b'x'; 100]).unwrap();
    assert_eq!(get_bounded(&page, "/big.bin", 99).unwrap_err(), 413);
    assert_eq!(
        get_bounded(&page, "/big.bin", 100).unwrap().bytes.len(),
        100
    );
}

#[test]
fn parse_requires_exactly_the_announced_bytes() {
    assert_eq!(parse(b"ok 3\nabc".to_vec(), 10).unwrap(), b"abc");
    assert_eq!(parse(b"ok 0\n".to_vec(), 10).unwrap(), b"");
    assert_eq!(parse(b"ok 3\nab".to_vec(), 10).unwrap_err(), 502);
    assert_eq!(parse(b"ok 3\nabcd".to_vec(), 10).unwrap_err(), 502);
    assert_eq!(parse(b"ok 30\n".to_vec(), 10).unwrap_err(), 413);
    assert_eq!(parse(b"ok x\n".to_vec(), 10).unwrap_err(), 502);
    assert_eq!(parse(b"missing\n".to_vec(), 10).unwrap_err(), 404);
    assert_eq!(parse(b"refused\n".to_vec(), 10).unwrap_err(), 403);
    assert_eq!(parse(b"large\n".to_vec(), 10).unwrap_err(), 413);
    assert_eq!(parse(b"no newline".to_vec(), 10).unwrap_err(), 502);
    assert_eq!(parse(Vec::new(), 10).unwrap_err(), 502);
}

#[test]
fn host_files_are_absolute_plain_paths() {
    let file = HostFile::from_path("ssh-box", "/tmp/x/approval.html").unwrap();
    assert_eq!(file.served(), ("/tmp/x", "approval.html"));
    assert_eq!(file.path(), "/tmp/x/approval.html");
    assert_eq!(file.name(), "approval.html");
    assert_eq!(file.endpoint(), "ssh-box");
    assert_eq!(file.page_url(), "herdr-preview://localhost/approval.html");
    let spaced = HostFile::from_path("ssh-box", "/tmp/my%20page/a%20b.html").unwrap();
    assert_eq!(spaced.served(), ("/tmp/my page", "a b.html"));
    assert_eq!(spaced.page_url(), "herdr-preview://localhost/a%20b.html");
    for bad in [
        "relative/a.html",
        "/a.html",
        "/tmp/../etc/a.html",
        "/tmp/.hidden/a.html",
        "/tmp/x/.a.html",
        "/tmp//a.html",
        "/tmp/x/",
        "/tmp/x/a%0a.html",
        "/tmp/x/%ff.html",
    ] {
        assert!(HostFile::from_path("ssh-box", bad).is_err(), "{bad}");
    }
    assert!(HostFile::from_path("", "/tmp/x/a.html").is_err());
    assert!(HostFile::from_path("a b", "/tmp/x/a.html").is_err());
}

#[test]
fn addresses_escape_what_a_request_cannot_carry() {
    let address = HostFile::address("/tmp/my page/100%/é.html");
    assert_eq!(address, "/tmp/my%20page/100%25/%C3%A9.html");
    let file = HostFile::from_path("h", &address).unwrap();
    assert_eq!(file.path(), "/tmp/my page/100%/é.html");
}

#[test]
fn siblings_stay_in_the_folder() {
    let file = HostFile::from_path("h", "/tmp/x/index.html").unwrap();
    let next = file.sibling("docs/next.html?x=1#top").unwrap();
    assert_eq!(next.served(), ("/tmp/x", "docs/next.html"));
    assert!(file.sibling("../etc/passwd").is_none());
    assert!(file.sibling(".git/config").is_none());
}

#[test]
fn saved_host_files_are_checked_again() {
    let json = r#"{"endpoint":"h","root":"/tmp/x","entry":"a.html"}"#;
    let file: HostFile = serde_json::from_str(json).unwrap();
    assert_eq!(file.path(), "/tmp/x/a.html");
    let escaped = r#"{"endpoint":"h","root":"/","entry":"etc/passwd"}"#;
    assert!(serde_json::from_str::<HostFile>(escaped).is_err());
    let hidden = r#"{"endpoint":"h","root":"/tmp/x","entry":"../a"}"#;
    assert!(serde_json::from_str::<HostFile>(hidden).is_err());
}

#[test]
fn hosts_remember_only_reachable_endpoints() {
    let mut hosts = Hosts::default();
    hosts.remember("local", &ConnectTarget::Local);
    assert!(hosts.get("local").is_none());
    let ssh = ConnectTarget::Ssh {
        target: "me@box".into(),
        session: "default".into(),
    };
    hosts.remember("box", &ssh);
    assert_eq!(
        hosts.get("box").is_some(),
        cfg!(any(target_os = "linux", target_os = "macos"))
    );
}

/// Opt-in: the same fetches through a real SSH host's shared connection.
/// `SHEPRD_TEST_SSH_TARGET=localhost cargo test -p sheprd-gpui --lib
/// host_file::tests::fetches_over_ssh -- --ignored`, with that host able to
/// read this machine's temporary folder (as `localhost` can).
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
#[ignore = "needs SHEPRD_TEST_SSH_TARGET, an SSH host that can read this machine's temp folder"]
fn fetches_over_ssh() {
    let target = std::env::var("SHEPRD_TEST_SSH_TARGET").unwrap();
    let ssh = ConnectTarget::Ssh {
        target,
        session: "default".into(),
    };
    let (_dir, page) = page_folder();
    std::os::unix::fs::symlink(page.parent().unwrap(), page.join("up")).unwrap();
    let root = page.to_str().unwrap();
    let cancelled = AtomicBool::new(false);
    let get = |path: &str| fetch(&ssh, root, path, MAX_FILE_BYTES, &cancelled);
    assert_eq!(
        get("/index.html").unwrap().bytes,
        b"<link href=assets/site.css>"
    );
    assert_eq!(get("/assets/site.css").unwrap().bytes, b"body{}");
    assert_eq!(get("/up/secret.txt").unwrap_err(), 403);
    assert_eq!(get("/../secret.txt").unwrap_err(), 404);
    assert_eq!(get("/missing.html").unwrap_err(), 404);
}
