//! `fleet update`: refuses outside a fleet or on daemon error, and validates
//! the fleet view before asking the window.
use super::*;

#[test]
fn fleet_update_view_rejects_errors_and_no_fleet() {
    assert!(matches!(
        fleet_update_view(None, Some("down".into())),
        Err(Response::Error {
            code: ErrorCode::Failed,
            ..
        })
    ));
    assert!(matches!(
        fleet_update_view(None, None),
        Err(Response::Error {
            code: ErrorCode::NotFound,
            ..
        })
    ));
    let v = view();
    assert_eq!(fleet_update_view(Some(&v), None).unwrap(), &v);
}
