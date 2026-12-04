#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn the_brief_goes_before_the_agent() {
    let chat = Chat {
        argv: vec![
            "env".into(),
            "A=1".into(),
            "/app/herdr-acp".into(),
            "--choose".into(),
            "claude".into(),
        ],
    };
    assert_eq!(
        chat.line(Path::new("/tmp/sheprd-brief-x.md")).unwrap(),
        " sh -c 'exec \"$0\" \"$@\"' 'env' 'A=1' '/app/herdr-acp' '--choose' \
         '--brief-file' '/tmp/sheprd-brief-x.md' 'claude'"
    );
}

#[test]
fn a_word_that_cannot_be_quoted_makes_no_line() {
    let chat = Chat {
        argv: vec!["/app/herdr-acp".into(), "claude".into()],
    };
    assert!(chat.line(Path::new("/tmp/it's.md")).is_none());
    assert!(
        Chat { argv: Vec::new() }
            .line(Path::new("/tmp/b.md"))
            .is_none()
    );
}

#[test]
fn the_brief_is_a_private_file_with_the_prompt() {
    let path = write_brief("Fix issue #3").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "Fix issue #3");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
    }
    std::fs::remove_file(path).unwrap();
}
