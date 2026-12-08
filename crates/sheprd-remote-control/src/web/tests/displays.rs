//! Tests for `Home.displays` publication and conditional JPEG frames from
//! `GET /api/v2/displays/{id}/frame`.

use super::*;
use crate::control::{
    Request, Response,
    displays::{DisplaySession, DisplaySessions},
    machines::{FrameAnswer, FrameFailure},
};
use base64::Engine as _;

fn sample_jpeg() -> String {
    // Valid minimal 4x6 SOF0 JPEG header + EOI.
    let mut raw = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00];
    raw.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x0B, 0x08]);
    raw.extend_from_slice(&6u16.to_be_bytes());
    raw.extend_from_slice(&4u16.to_be_bytes());
    raw.extend_from_slice(&[0x01, 0x01, 0x11, 0x00, 0xFF, 0xD9]);
    base64::engine::general_purpose::STANDARD.encode(raw)
}

fn signed(path: &str, token: &str) -> HttpRequest<Body> {
    HttpRequest::get(path)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap()
}

#[tokio::test]
async fn publishes_displays_and_serves_conditional_jpeg_frames() {
    let dir = tempfile::Builder::new()
        .prefix("displays")
        .tempdir()
        .unwrap();
    let state = state(dir.path());
    let (_, token) = signed_in(&state, 11);
    let (stop, _) = tokio::sync::watch::channel(false);
    let boot_id = state.hub.layout().boot.clone();

    let sessions = DisplaySessions {
        boot_id,
        displays: vec![DisplaySession {
            id: "dsp-0102030405060708".into(),
            target: "android:R3CT10ABCDE".into(),
            kind: "android_device".into(),
            label: "Pixel 9 Pro".into(),
            state: "device".into(),
            host: Some("linux-dev".into()),
            host_id: Some("ssh:linux-dev".into()),
            model: Some("Pixel 9 Pro".into()),
            panes: vec!["p-1".into()],
            action_seq: 3,
            last_action: Some("Tapping (540, 1200)".into()),
        }],
    };
    assert!(sessions.valid());

    let reply = crate::server::answer_for_tests(
        &state,
        &stop,
        Request::Displays {
            snapshot: sessions.clone(),
        },
    );
    assert!(matches!(reply, Response::Done));

    // Home lists the active Android display.
    let (status, _, body) = send(&state, signed("/api/v2/home", &token)).await;
    assert_eq!(status, StatusCode::OK);
    let home: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(home["displays"][0]["id"], "dsp-0102030405060708");
    assert_eq!(home["displays"][0]["kind"], "android_device");
    assert_eq!(home["displays"][0]["last_action"], "Tapping (540, 1200)");

    // Unknown display returns 404.
    let (status, _, _) = send(&state, signed("/api/v2/displays/unknown/frame", &token)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Phone requests a frame; supervisor polls DisplayFrameAsks and answers.
    let ask_state = state.clone();
    let ask_stop = stop.clone();
    let responder = tokio::task::spawn_blocking(move || {
        let Response::DisplayFrameAsks { asks } =
            crate::server::answer_for_tests(&ask_state, &ask_stop, Request::DisplayFrameAsks)
        else {
            panic!("expected DisplayFrameAsks");
        };
        assert_eq!(asks.len(), 1);
        assert_eq!(asks[0].target, "android:R3CT10ABCDE");
        assert_eq!(asks[0].host.as_deref(), Some("ssh:linux-dev"));
        let _ = crate::server::answer_for_tests(
            &ask_state,
            &ask_stop,
            Request::DisplayFrameAnswer {
                id: asks[0].id,
                answer: FrameAnswer::Frame {
                    hash: "hash-a1".into(),
                    width: 1080,
                    height: 2400,
                    jpeg: Some(sample_jpeg()),
                },
            },
        );
    });

    let (status, headers, _) = send(
        &state,
        signed(
            "/api/v2/displays/dsp-0102030405060708/frame?width=640&quality=55",
            &token,
        ),
    )
    .await;
    responder.await.unwrap();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers.get("etag").unwrap(), "\"hash-a1\"");
    assert_eq!(headers.get("x-sheprd-screen-width").unwrap(), "1080");
    assert_eq!(headers.get("x-sheprd-screen-height").unwrap(), "2400");

    // Conditional request matching ETag returns 304 Not Modified from cache (0 bytes).
    let (status, _, body) = send(
        &state,
        signed(
            "/api/v2/displays/dsp-0102030405060708/frame?width=640&quality=55&since=hash-a1",
            &token,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert!(body.is_empty());

    // Failure propagates cleanly as 503.
    let fail_state = state.clone();
    let fail_stop = stop.clone();
    let responder = tokio::task::spawn_blocking(move || {
        let Response::DisplayFrameAsks { asks } =
            crate::server::answer_for_tests(&fail_state, &fail_stop, Request::DisplayFrameAsks)
        else {
            panic!("expected DisplayFrameAsks");
        };
        let _ = crate::server::answer_for_tests(
            &fail_state,
            &fail_stop,
            Request::DisplayFrameAnswer {
                id: asks[0].id,
                answer: FrameAnswer::Failed {
                    failure: FrameFailure::Unavailable,
                },
            },
        );
    });
    let (status, _, _) = send(
        &state,
        signed(
            "/api/v2/displays/dsp-0102030405060708/frame?width=960&quality=70",
            &token,
        ),
    )
    .await;
    responder.await.unwrap();
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
}
