#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn reads_the_first_line_only() {
    let password = read(&b"s3cret pass\nignored\n"[..]).unwrap();
    assert_eq!(password.expose(), "s3cret pass");
    let password = read(&b"crlf\r\n"[..]).unwrap();
    assert_eq!(password.expose(), "crlf");
}

#[test]
fn refuses_empty_overlong_and_binary_input() {
    assert!(matches!(read(&b""[..]), Err(Error::Empty)));
    assert!(matches!(read(&b"\n"[..]), Err(Error::Empty)));
    assert!(matches!(
        read(&vec![b'a'; MAX_INPUT + 1][..]),
        Err(Error::TooLong)
    ));
    assert!(matches!(read(&[0xff, 0xfe][..]), Err(Error::Text)));
}
