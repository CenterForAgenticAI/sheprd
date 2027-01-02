use super::*;
use crate::protocol::WireResponse;

fn refusal(code: ErrorCode, message: &str) -> Error {
    WireResponse::error(code, message)
        .into_result()
        .expect_err("a refusal")
}

#[test]
fn only_a_name_the_broker_cannot_decode_makes_it_older() {
    let unknown = "invalid broker JSON: unknown variant `log_write`, expected `hello`";
    let error = refusal(ErrorCode::InvalidRequest, unknown);
    assert!(matches!(&error, Error::UnknownRequest { message } if message == unknown));
    assert!(error.is_unknown_request());
    assert_eq!(error.broker_code(), Some(ErrorCode::InvalidRequest));
    assert!(error.to_string().contains("older than this program"));

    for (code, message) in [
        (
            ErrorCode::InvalidRequest,
            "invalid request: host is required",
        ),
        // What someone typed may hold the same words.
        (
            ErrorCode::InvalidRequest,
            "invalid request: invalid name: unknown variant",
        ),
        (
            ErrorCode::InvalidRequest,
            "invalid request: invalid name: invalid broker JSON: unknown variant `x`",
        ),
        (
            ErrorCode::InvalidRequest,
            "invalid broker JSON: missing field `host`",
        ),
        (ErrorCode::NotFound, unknown),
    ] {
        let error = refusal(code, message);
        assert!(!error.is_unknown_request(), "{message}");
        assert!(
            matches!(&error, Error::Broker { code: c, message: m } if *c == code && m == message)
        );
    }
}
