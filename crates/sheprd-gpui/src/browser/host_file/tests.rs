#![allow(clippy::unwrap_used)]
use super::*;

/// The fetch script run for real, on Linux and macOS, which have the POSIX
/// shell a host runs it with.
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod script;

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

#[test]
fn fetches_at_once_never_overspend_a_load() {
    let budget = PageBudget::default();
    let mut held = Vec::new();
    while let Some(reserved) = budget.reserve() {
        held.push(reserved);
    }
    // Reserved before fetching, so the total holds whatever runs at once.
    let total: u64 = held.iter().map(|reserved| reserved.bytes).sum();
    assert_eq!(total, MAX_PAGE_BYTES);
    // What a fetch did not use comes back.
    let first = held.remove(0);
    budget.settle(first, 1024);
    assert_eq!(budget.reserve().unwrap().bytes, MAX_FILE_BYTES - 1024);
    assert!(budget.reserve().is_none());
}

#[test]
fn a_new_load_starts_a_new_budget() {
    let budget = PageBudget::default();
    let earlier = budget.reserve().unwrap();
    while budget.reserve().is_some() {}
    budget.start_load();
    let fresh = budget.reserve().unwrap();
    assert_eq!(fresh.bytes, MAX_FILE_BYTES);
    // A fetch of the earlier load gives nothing back to the new one.
    budget.settle(earlier, 0);
    let mut total = fresh.bytes;
    while let Some(reserved) = budget.reserve() {
        total += reserved.bytes;
    }
    assert_eq!(total, MAX_PAGE_BYTES);
}
