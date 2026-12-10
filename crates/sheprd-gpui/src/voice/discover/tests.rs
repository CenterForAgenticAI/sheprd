//! Discovery: a model's capability from its metadata or name, voice listings
//! of whatever shape a service gives them, and the queries a service at an
//! address of the user's own answers.

use super::*;
use crate::voice::Provider;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    time::Duration,
};

fn model(json: &str) -> FoundModel {
    classify(&serde_json::from_str::<Value>(json).unwrap()).unwrap()
}

/// Fluent isolates string arguments with bidi marks so an untrusted name
/// cannot spoof the text around it; the report keeps them, so a test that
/// matches a name has to include them.
fn isolated(value: &str) -> String {
    format!("\u{2068}{value}\u{2069}")
}

#[test]
fn a_models_capability_comes_from_its_metadata_or_its_name() {
    // The name alone: OpenAI's own model ids.
    assert!(model(r#"{"id":"tts-1"}"#).speech);
    assert!(!model(r#"{"id":"tts-1"}"#).transcribe);
    assert!(model(r#"{"id":"whisper-1"}"#).transcribe);
    assert!(!model(r#"{"id":"whisper-1"}"#).speech);
    assert!(model(r#"{"id":"gpt-4o-mini-transcribe"}"#).transcribe);
    // Neither: a chat model is not a speech or transcription model.
    let chat = model(r#"{"id":"gpt-4o","owned_by":"system"}"#);
    assert!(!chat.speech && !chat.transcribe);
    // Metadata wins when the name says nothing: a local server's model.
    let kokoro = model(r#"{"id":"kokoro","capabilities":["text-to-speech"]}"#);
    assert!(kokoro.speech && !kokoro.transcribe);
    let stt = model(r#"{"id":"my-model","tags":["whisper","asr"]}"#);
    assert!(stt.transcribe && !stt.speech);
}

#[test]
fn voices_are_read_whatever_shape_the_service_gives_them() {
    let bare = parse_voices(br#"{"data":["alloy","echo"]}"#);
    assert_eq!(bare.len(), 2);
    assert_eq!(bare[0].voice_id, "alloy");
    let objects = parse_voices(br#"{"voices":[{"voice_id":"a","name":"A"},{"id":"b"}]}"#);
    assert_eq!(objects.len(), 2);
    assert_eq!(objects[0].name, "A");
    assert_eq!(objects[1].voice_id, "b");
    // The same voice listed under both keys, or repeated, appears once.
    let dupes = parse_voices(br#"{"data":["alloy","echo","alloy"],"voices":["alloy"]}"#);
    assert_eq!(dupes.len(), 2);
    assert_eq!(dupes[0].voice_id, "alloy");
    assert_eq!(dupes[1].voice_id, "echo");
    // An unreadable or empty answer is simply no voices.
    assert!(parse_voices(b"not json").is_empty());
    assert!(parse_voices(br#"{"data":[]}"#).is_empty());
}

#[test]
fn the_summary_names_what_was_found() {
    let found = Discovery {
        models: vec![
            FoundModel {
                id: "tts-1".into(),
                speech: true,
                transcribe: false,
            },
            FoundModel {
                id: "whisper-1".into(),
                speech: false,
                transcribe: true,
            },
        ],
        voices: vec![Choice {
            voice_id: "alloy".into(),
            name: "alloy".into(),
        }],
    };
    let summary = found.summary();
    assert!(
        summary.contains(&format!("Speech: {}", isolated("tts-1"))),
        "{summary}"
    );
    assert!(
        summary.contains(&format!("Transcription: {}", isolated("whisper-1"))),
        "{summary}"
    );
    assert!(
        summary.contains(&format!("Voices: {}", isolated("alloy"))),
        "{summary}"
    );
    let empty = Discovery {
        models: vec![],
        voices: vec![],
    };
    let summary = empty.summary();
    assert!(summary.contains("No models listed"), "{summary}");
    assert!(summary.contains("lists none"), "{summary}");
    // A listing with models none of which can speak or transcribe counts
    // them, and the count is pluralized.
    let incapable = Discovery {
        models: vec![
            FoundModel {
                id: "img-1".into(),
                speech: false,
                transcribe: false,
            },
            FoundModel {
                id: "img-2".into(),
                speech: false,
                transcribe: false,
            },
        ],
        voices: vec![],
    };
    let summary = incapable.summary();
    assert!(
        summary.contains(&format!(
            "{} models, none for speech or transcription",
            isolated("2")
        )),
        "{summary}"
    );
    let one = Discovery {
        models: vec![FoundModel {
            id: "img-1".into(),
            speech: false,
            transcribe: false,
        }],
        voices: vec![],
    };
    assert!(
        one.summary().contains(&format!(
            "{} model, none for speech or transcription",
            isolated("1")
        )),
        "{}",
        one.summary()
    );
}

/// Reads a request's first line, then drains any body so the server's close
/// does not reset the connection under the client.
fn read_request(socket: &mut TcpStream) -> String {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        if socket.read_exact(&mut byte).is_err() {
            break;
        }
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).to_lowercase();
    let length: usize = head
        .lines()
        .find_map(|line| {
            line.strip_prefix("content-length:")
                .and_then(|value| value.trim().parse().ok())
        })
        .unwrap_or(0);
    if length > 0 {
        let mut body = vec![0; length];
        let _ = socket.read_exact(&mut body);
    }
    head.lines().next().unwrap_or_default().to_owned()
}

#[test]
fn the_voice_query_asks_what_speech_asks_by_default() {
    // With the Model field empty, speech names the default model, so the
    // voice listing must be scoped to that same model rather than to every
    // voice on the server — a voice of another model can fail during
    // Preview or read-aloud.
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let request = read_request(&mut socket);
        assert!(request.contains("model=tts-1"), "{request}");
        let body = br#"{"data":["alloy"]}"#.to_vec();
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .unwrap();
        socket.write_all(&body).unwrap();
        socket.flush().unwrap();
    });
    let account = Account {
        provider: Provider::Custom,
        voice: "alloy".to_owned(),
        key: secrecy::SecretString::from("").into(),
        address: Some(format!("http://{address}/v1")),
        model: None,
    };
    let found = voices(&account).unwrap();
    assert_eq!(found.len(), 1);
    server.join().unwrap();
}

#[test]
fn voices_are_scoped_to_the_model_that_was_chosen() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let request = read_request(&mut socket);
        // The listing names the model it was scoped to, so the server can
        // answer with just the voices that model serves.
        assert!(request.contains("/audio/voices"), "{request}");
        assert!(request.contains("model=tts-1"), "{request}");
        let body = br#"{"data":[{"voice_id":"alloy","name":"Alloy"}]}"#.to_vec();
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .unwrap();
        socket.write_all(&body).unwrap();
        socket.flush().unwrap();
    });
    let account = Account {
        provider: Provider::Custom,
        voice: "alloy".to_owned(),
        key: secrecy::SecretString::from("").into(),
        address: Some(format!("http://{address}/v1")),
        model: Some("tts-1".to_owned()),
    };
    let found = voices(&account).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].voice_id, "alloy");
    server.join().unwrap();
}

#[test]
fn discover_lists_models_and_tolerates_a_missing_voices_endpoint() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        // Answer the models listing, then refuse the voices endpoint.
        for _ in 0..2 {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let request = read_request(&mut socket);
            let (status, body): (&str, Vec<u8>) = if request.contains("/models") {
                (
                    "200 OK",
                    br#"{"data":[{"id":"tts-1"},{"id":"whisper-1"},{"id":"gpt-4o"}]}"#.to_vec(),
                )
            } else {
                ("404 Not Found", b"{\"error\":\"no voices here\"}".to_vec())
            };
            write!(
                socket,
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            socket.write_all(&body).unwrap();
            socket.flush().unwrap();
        }
    });
    let account = Account {
        provider: Provider::Custom,
        voice: "alloy".to_owned(),
        key: secrecy::SecretString::from("").into(),
        address: Some(format!("http://{address}/v1")),
        model: Some("tts-1".to_owned()),
    };
    let found = discover(&account).unwrap();
    assert_eq!(found.models.len(), 3);
    assert!(found.models.iter().any(|m| m.id == "tts-1" && m.speech));
    assert!(
        found
            .models
            .iter()
            .any(|m| m.id == "whisper-1" && m.transcribe && !m.speech)
    );
    // The voices endpoint answered 404, so no voices, but the models stand.
    assert!(found.voices.is_empty());
    let summary = found.summary();
    assert!(
        summary.contains(&format!("Speech: {}", isolated("tts-1"))),
        "{summary}"
    );
    assert!(
        summary.contains(&format!("Transcription: {}", isolated("whisper-1"))),
        "{summary}"
    );
    server.join().unwrap();
}
