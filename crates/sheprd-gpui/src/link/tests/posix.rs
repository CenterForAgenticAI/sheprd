//! POSIX / Linux `sheprd://` and `herdr-gpui://` link parsing invariants.

use super::*;

#[test]
fn posix_open_links_accept_both_schemes_and_encoded_paths() {
    for scheme in ["sheprd", "herdr-gpui", "SHEPRD", "HERDR-GPUI"] {
        let link = Link::parse(&format!(
            "{scheme}://open?path=%2Fhome%2Fme%2Fmy%20repo%2Fworktree"
        ))
        .unwrap();
        assert_eq!(
            link,
            Link::Open {
                path: PathBuf::from("/home/me/my repo/worktree"),
            }
        );
        assert_eq!(
            link.to_url(),
            "sheprd://open?path=%2Fhome%2Fme%2Fmy+repo%2Fworktree"
        );
        assert_eq!(Link::parse(&link.to_url()).unwrap(), link);
    }
}

#[test]
fn posix_open_links_reject_unc_traversal_controls_and_oversized_paths() {
    let oversized_path = format!("/{}", "a".repeat(MAX_PATH));
    let oversized_link = format!("sheprd://open?path=/{}", "a".repeat(MAX_LINK));
    for (url, expected) in [
        ("sheprd://open?path=//server/share", Error::Path),
        ("sheprd://open?path=///triple/slash", Error::Path),
        ("sheprd://open?path=relative/checkout", Error::Path),
        ("sheprd://open?path=/home/me/../etc", Error::Path),
        ("sheprd://open?path=/home/me/repo%00", Error::Path),
        ("sheprd://open?path=/home/me/repo%0A", Error::Path),
        ("sheprd://open?path=/home/me/repo%1B", Error::Path),
        ("herdr-gpui://open?path=", Error::Path),
        (&format!("sheprd://open?path={oversized_path}"), Error::Path),
        (&oversized_link, Error::TooLong),
        ("file:///etc/passwd", Error::Scheme),
        ("javascript:alert(1)", Error::Scheme),
    ] {
        assert_eq!(Link::parse(url), Err(expected), "{url}");
    }
}
