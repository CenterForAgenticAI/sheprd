use super::*;
use crate::cli::control::{ControlCommand, parse};

#[test]
fn signing_reads_status_by_default() {
    for (args, op) in [
        (&["--json"][..], SigningOp::Status),
        (&["status"], SigningOp::Status),
        (&["create"], SigningOp::Create),
        (&["open", "--window", "7"], SigningOp::Open),
    ] {
        let parsed = parse("signing".into(), args.iter().copied().map(Into::into)).unwrap();
        assert_eq!(parsed.command, ControlCommand::Signing(op));
    }
    for args in [&["remove"][..], &["status", "x"]] {
        assert!(parse("signing".into(), args.iter().copied().map(Into::into)).is_err());
    }
}
