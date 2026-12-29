//! Live virtual machine sessions in `/api/v2/home` and conditional binary JPEG
//! frames from `/api/v2/machines/{name}/frame`.

use super::*;
use crate::control::{
    Request, Response,
    machines::{FrameAnswer, FrameFailure, MachineSession, MachineSessions},
};
use base64::Engine as _;

fn signed(path: &str, token: &str) -> HttpRequest<Body> {
    HttpRequest::get(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn home_lists_active_machines_and_serves_conditional_jpeg_frames() {
    let dir = tempfile::Builder::new()
        .prefix("machines")
        .tempdir()
        .unwrap();
    let state = state(dir.path());
    let (stop, _) = tokio::sync::watch::channel(false);
    let snapshot = MachineSessions {
        boot_id: "b".into(),
        machines: vec![MachineSession {
            name: "linux-dev".into(),
            os: "linux".into(),
            state: "running".into(),
            host: None,
            host_id: None,
            panes: vec!["w1:p2".into()],
            workspaces: vec!["w1".into()],
            action_seq: 4,
            last_action: Some("Clicking (320, 200)".into()),
        }],
    };
    assert_eq!(
        crate::server::answer_for_tests(
            &state,
            &stop,
            Request::Machines {
                snapshot: snapshot.clone()
            }
        ),
        Response::Done
    );
    let (_, token) = signed_in(&state, 9);

    // 1. `/api/v2/home` advertises the active VM and its bound chat pane.
    let (status, _, body) = send(&state, signed("/api/v2/home", &token)).await;
    assert_eq!(status, StatusCode::OK);
    let home: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(home["machines"][0]["name"], "linux-dev");
    assert_eq!(home["machines"][0]["panes"][0], "w1:p2");
    assert_eq!(home["machines"][0]["action_seq"], 4);
    assert_eq!(home["machines"][0]["last_action"], "Clicking (320, 200)");

    // 2. Unlisted VM is rejected with 404 without asking Sheprd.
    let (status, _, _) = send(
        &state,
        signed("/api/v2/machines/unknown/frame?width=640", &token),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 3. Phone requests a frame; desktop polls `MachineFrameAsks` and answers.
    let jpeg_bytes = vec![
        0xff, 0xd8, 0xff, 0xc0, 0x00, 0x0b, 0x08, 0x01, 0x90, 0x02, 0x80, 0x01, 0x01, 0x11, 0x00,
        0xff, 0xd9,
    ];
    let responder_state = state.clone();
    let responder_stop = stop.clone();
    let responder_jpeg = jpeg_bytes.clone();
    let responder = tokio::task::spawn_blocking(move || {
        let Response::MachineFrameAsks { asks } = crate::server::answer_for_tests(
            &responder_state,
            &responder_stop,
            Request::MachineFrameAsks,
        ) else {
            panic!("expected machine frame asks");
        };
        assert_eq!(asks.len(), 1);
        assert_eq!(asks[0].name, "linux-dev");
        assert_eq!(asks[0].width, 640);
        assert_eq!(asks[0].quality, 55);
        assert_eq!(
            crate::server::answer_for_tests(
                &responder_state,
                &responder_stop,
                Request::MachineFrameAnswer {
                    id: asks[0].id,
                    answer: FrameAnswer::Frame {
                        hash: "hash-v1".into(),
                        width: 1280,
                        height: 800,
                        jpeg: Some(
                            base64::engine::general_purpose::STANDARD.encode(&responder_jpeg)
                        ),
                    },
                },
            ),
            Response::Done
        );
    });

    let mut req = signed(
        "/api/v2/machines/linux-dev/frame?width=640&quality=55",
        &token,
    );
    req.extensions_mut()
        .insert(ConnectInfo(Peer(SocketAddr::from((
            [192, 168, 1, 50],
            50_000,
        )))));
    let response = router(state.clone()).oneshot(req).await.unwrap();
    responder.await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()[header::CONTENT_TYPE], "image/jpeg");
    assert_eq!(response.headers()[header::ETAG], "\"hash-v1\"");
    assert_eq!(response.headers()["x-sheprd-screen-width"], "1280");
    assert_eq!(response.headers()["x-sheprd-screen-height"], "800");
    let raw = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(raw.as_ref(), jpeg_bytes.as_slice());

    state.machine_frames.hold_cache();
    // 4. Conditional repeat with `since=hash-v1` hits the short-TTL cache and
    // returns 304 Not Modified with 0 bytes!
    let (status, headers, body) = send(
        &state,
        signed(
            "/api/v2/machines/linux-dev/frame?width=640&quality=55&since=hash-v1",
            &token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert_eq!(headers[header::ETAG], "\"hash-v1\"");
    assert!(body.is_empty());

    // 5. Desktop failure propagates a clean 503 status.
    let fail_state = state.clone();
    let fail_stop = stop.clone();
    let fail_responder = tokio::task::spawn_blocking(move || {
        let Response::MachineFrameAsks { asks } =
            crate::server::answer_for_tests(&fail_state, &fail_stop, Request::MachineFrameAsks)
        else {
            panic!("expected machine frame asks");
        };
        let _ = crate::server::answer_for_tests(
            &fail_state,
            &fail_stop,
            Request::MachineFrameAnswer {
                id: asks[0].id,
                answer: FrameAnswer::Failed {
                    failure: FrameFailure::NotReady,
                },
            },
        );
    });
    // Use a different width bucket to bypass the cache from step 3.
    let (status, _, _) = send(
        &state,
        signed(
            "/api/v2/machines/linux-dev/frame?width=960&quality=65",
            &token,
        ),
    )
    .await;
    fail_responder.await.unwrap();
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}
