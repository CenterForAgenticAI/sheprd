use super::fork_error;
use crate::control::{Error::Rejected, protocol::ErrorCode};

#[test]
fn an_older_server_rejecting_fork_is_unsupported() {
    for (code, expected) in [
        (ErrorCode::InvalidRequest, ErrorCode::Unsupported),
        (ErrorCode::NotFound, ErrorCode::NotFound),
        (ErrorCode::Failed, ErrorCode::Failed),
    ] {
        let error = fork_error(
            Rejected {
                code,
                message: String::new(),
            }
            .into(),
        );
        assert!(matches!(error, crate::Error::Control(Rejected { code, .. }) if code == expected));
    }
}
