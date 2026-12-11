#![allow(clippy::unwrap_used)]

use super::*;

#[test]
fn bad_json_says_what_is_wrong() {
    let error = parse(br#"{"id":"a","title":"A","body":[{"type":"nope"}]}"#).unwrap_err();
    assert!(error.to_string().contains("nope"), "{error}");
    let error = parse(br#"{"id":"a b","title":"A"}"#).unwrap_err();
    assert!(matches!(error, Error::Panel(RailError::InvalidId(_))));
    let error = parse(&vec![b' '; MAX_PANEL_BYTES + 1]).unwrap_err();
    assert!(matches!(error, Error::Panel(RailError::TooLarge)));
}

#[test]
fn a_missing_folder_or_file_is_named() {
    let dir = tempfile::tempdir().unwrap();
    assert!(folder(dir.path()).is_ok());
    let missing = dir.path().join("gone");
    for error in [
        folder(&missing).unwrap_err(),
        read(format!("@{}", missing.display())).unwrap_err(),
    ] {
        assert!(matches!(&error, Error::Open { path, .. } if path.ends_with("gone")));
    }
}
