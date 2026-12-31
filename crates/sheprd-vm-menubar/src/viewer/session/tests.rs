#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn an_unreachable_broker_is_reported() {
    let dir = tempfile::tempdir().expect("tempdir");
    let session = ViewerSession::preview(dir.path().join("missing.sock"), "cast".into());
    let deadline = Instant::now() + Duration::from_secs(5);
    while matches!(session.state().status, ViewerStatus::Connecting) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(20));
    }
    assert!(matches!(session.state().status, ViewerStatus::Failed(_)));
}

#[test]
fn only_a_guest_without_frames_falls_back_to_screenshots() {
    let said = |refusal, message: &str| {
        sheprd_machine_broker_client::Error::Agent(agent::Error::Refused {
            refusal,
            message: message.into(),
        })
    };
    let refused = |refusal| said(refusal, "unknown op");
    let ubuntu = "frame capture failed: jpeg support disabled";
    assert!(cannot_frame(&said(agent::Refusal::Failed, ubuntu)));
    assert!(!cannot_frame(&refused(agent::Refusal::Failed)));
    assert!(cannot_frame(&refused(agent::Refusal::Invalid)));
    assert!(cannot_frame(&refused(agent::Refusal::Unsupported)));
    assert!(!cannot_frame(&refused(agent::Refusal::ScreenRecording)));
    assert!(!cannot_frame(
        &sheprd_machine_broker_client::Error::Protocol("x")
    ));
}
