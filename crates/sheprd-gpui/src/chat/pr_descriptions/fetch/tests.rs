use super::*;

fn asked(src: &str) -> Option<(String, bool)> {
    ask(src, "Acme/app").map(|ask| (ask.url.to_string(), ask.signed))
}

#[test]
fn only_githubs_own_hosts_are_asked() {
    for src in [
        "https://example.com/pixel.png",
        "http://raw.githubusercontent.com/acme/app/main/a.png",
        "https://raw.githubusercontent.com.evil.example/acme/app/main/a.png",
        "https://user:pw@github.com/acme/app/raw/main/a.png",
        "https://github.com:8443/acme/app/raw/main/a.png",
        "https://github.com/acme/app/settings",
        "file:///etc/passwd",
        "docs/a.png",
        // Anyone can register a bucket named like GitHub's.
        "https://github-production-user-asset-0wned.s3.amazonaws.com/a.png",
    ] {
        assert_eq!(asked(src), None, "{src}");
    }
}

#[test]
fn a_storage_bucket_is_asked_only_when_github_names_it() {
    let bucket = "https://github-production-user-asset-6210df.s3.amazonaws.com/1/a.png?X-Amz=1";
    let from = |src: &str| Url::parse(src).unwrap();
    let attachment = from("https://github.com/user-attachments/assets/1-2");
    let raw = from("https://raw.githubusercontent.com/other/x/main/a.png");
    assert!(moved(&attachment, bucket).is_some());
    assert!(moved(&raw, bucket).is_none());
    assert!(
        moved(
            &attachment,
            "https://private-user-images.githubusercontent.com/1"
        )
        .is_some()
    );
    for to in [
        "https://example.com/a.png",
        "https://github.com/login",
        "http://private-user-images.githubusercontent.com/1",
        "/relative",
    ] {
        assert!(moved(&attachment, to).is_none(), "{to}");
    }
}

#[test]
fn the_token_goes_only_to_the_pull_requests_own_repository() {
    assert_eq!(
        asked("https://github.com/acme/app/raw/abc/docs/a.png?raw=1"),
        Some((
            "https://raw.githubusercontent.com/acme/app/abc/docs/a.png".into(),
            true
        ))
    );
    for (src, signed) in [
        (
            "https://raw.githubusercontent.com/acme/app/main/a.png",
            true,
        ),
        (
            "https://raw.githubusercontent.com/acme/app-2/main/a.png",
            false,
        ),
        (
            "https://raw.githubusercontent.com/other/x/main/a.png",
            false,
        ),
        ("https://avatars.githubusercontent.com/u/1", false),
        ("https://github.com/user-attachments/assets/1-2", true),
    ] {
        assert_eq!(asked(src).map(|(_, signed)| signed), Some(signed), "{src}");
    }
}
