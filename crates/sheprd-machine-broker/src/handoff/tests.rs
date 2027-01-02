use super::*;

#[test]
fn reads_bounded_private_input() {
    assert!(read(br#"{"lease_id":"human"}"#.as_slice()).is_ok());
    assert!(read(br#"{"lease_id":"human","note":{"user_note":"ready"}}"#.as_slice()).is_ok());
    for raw in [
        r#"{"lease_id":"","note":{"user_note":"private"}}"#,
        r#"{"lease_id":"human","note":{"user_note":"private\u0000"}}"#,
        r#"{"lease_id":"human","note":{"private":"wrong field"}}"#,
    ] {
        let result = read(raw.as_bytes());
        assert!(result.is_err_and(|error| !error.to_string().contains("private")));
    }
    assert!(read(std::io::repeat(b' ')).is_err());
}
