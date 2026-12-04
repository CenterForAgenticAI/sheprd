//! `live_deflate.json`: frames of a socket opened with `?compress=deflate`,
//! base64, and the messages they inflate to, which the iOS and Android
//! tests inflate through one stream. A compressor may write other bytes
//! for the same messages, so the file is only rewritten with
//! `HERDR_UPDATE_FIXTURES`; otherwise its frames must still inflate to its
//! messages.

use super::fixtures::dir;
use crate::native::{
    frames::{LiveQuery, tests::inflate},
    wire::ServerMessage,
};
use axum::extract::ws::Message;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use flate2::Decompress;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
struct Fixture {
    frames: Vec<String>,
    messages: Vec<String>,
}

/// A fixture message, as the socket writes it: compact JSON.
fn message(name: &str) -> String {
    let path = dir().join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path).unwrap();
    serde_json::from_str::<serde_json::Value>(&text)
        .unwrap()
        .to_string()
}

#[test]
fn live_deflate_frames_inflate_to_their_messages() {
    let path = dir().join("live_deflate.json");
    if std::env::var_os("HERDR_UPDATE_FIXTURES").is_some() {
        // A home, what changed of it, and the home again, which the
        // stream sends as little more than a back reference. Only the
        // lists are compressed.
        let messages: Vec<String> = ["home", "home_changes", "home"]
            .into_iter()
            .map(message)
            .collect();
        let mut encoding = serde_json::from_str::<LiveQuery>(r#"{"compress":"deflate"}"#)
            .unwrap()
            .encoding();
        let frames = messages
            .iter()
            .map(|json| {
                let message: ServerMessage = serde_json::from_str(json).unwrap();
                encoding.frame(&message, json.clone()).unwrap()
            })
            .map(|frame| match frame {
                Message::Binary(bytes) => STANDARD.encode(bytes),
                other => panic!("not binary: {other:?}"),
            })
            .collect();
        let fixture = Fixture { frames, messages };
        let json = format!("{}\n", serde_json::to_string_pretty(&fixture).unwrap());
        std::fs::write(&path, json).unwrap();
        return;
    }
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let fixture: Fixture = serde_json::from_str(&text).unwrap();
    assert_eq!(fixture.frames.len(), fixture.messages.len());
    let mut phone = Decompress::new(false);
    for (frame, message) in fixture.frames.iter().zip(&fixture.messages) {
        let frame = STANDARD.decode(frame).unwrap();
        assert_eq!(&inflate(&mut phone, &frame), message);
    }
}
