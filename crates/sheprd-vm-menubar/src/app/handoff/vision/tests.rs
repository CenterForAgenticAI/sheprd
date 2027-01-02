#![allow(clippy::unwrap_used)]
use super::*;

#[test]
fn reject_unusable_or_sensitive_drafts() {
    for text in [
        "NONE",
        "Password: apple",
        "123456",
        "https://example.org",
        "a@b.example",
    ] {
        assert_eq!(filter(text), Err(Failure::Unclear));
    }
    assert!(filter("1. The connection is active.").is_ok());
}

fn frame(value: u8) -> Frame {
    Frame::read(Pixels {
        width: 160,
        height: 100,
        rgb: vec![value; 160 * 100 * 3],
    })
    .unwrap()
}

#[test]
fn reserve_the_last_frame_and_keep_repeated_destinations() {
    let mut frames = Frames::default();
    assert!(!frames.wants_sample(NoteMode::Manual));
    frames.push(frame(0));
    assert!(!frames.wants_sample(NoteMode::Summary));
    frames.push(frame(2));
    assert!(!frames.enough());
    for n in 0..10 {
        frames.push(frame(if n % 2 == 0 { 255 } else { 0 }));
    }
    assert!(!frames.wants_sample(NoteMode::Detailed));
    frames.push(frame(128));
    frames.push(frame(0));
    assert_eq!(frames.0.len(), MAX_FRAMES);
    assert_eq!(frames.0.last().unwrap().preview[0], 128);
}

fn read_post(socket: &TcpStream, method: &str) -> serde_json::Value {
    use std::io::{BufRead, BufReader, Read};
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut reader = BufReader::new(socket);
    let mut length = 0;
    let mut lines = reader.by_ref().lines();
    assert!(
        lines
            .next()
            .unwrap()
            .unwrap()
            .starts_with(&format!("POST /api/{method} "))
    );
    for line in lines {
        let line = line.unwrap().to_ascii_lowercase();
        if line.is_empty() {
            break;
        }
        if let Some(value) = line.strip_prefix("content-length: ") {
            length = value.parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    serde_json::from_slice(&body).unwrap()
}

#[test]
fn local_service_receives_only_selected_model_and_frames() {
    use std::io::Write;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        for method in ["show", "generate"] {
            let payload = read_post(&socket, method);
            assert_eq!(payload["model"], "qwen3-vl:4b");
            let data = if method == "show" {
                assert!(payload.get("images").is_none());
                r#"{"capabilities":["vision"]}"#
            } else {
                assert_eq!(payload["images"].as_array().unwrap().len(), 2);
                assert_eq!(payload["stream"], false);
                r#"{"response":"1. Settings opened.","done":true}"#
            };
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{data}",
                data.len()
            )
            .unwrap();
        }
    });
    let frames = Frames(vec![frame(0), frame(255)]);
    let output = generate(
        address,
        |_| true,
        frames,
        VisionModel::Medium,
        NoteMode::Detailed,
        &AtomicBool::new(false),
    );
    assert_eq!(output.as_deref(), Ok("1. Settings opened."));
    server.join().unwrap();
}

#[test]
fn never_send_frames_to_remote_or_text_only_models() {
    for details in [
        json!({"capabilities":["vision"],"remote_model":"cloud"}),
        json!({"capabilities":["vision"],"remote_host":"other"}),
        json!({"capabilities":["completion"]}),
        json!({}),
    ] {
        assert!(
            !serde_json::from_value::<Model>(details)
                .unwrap()
                .local_vision()
        );
    }
    let frames = Frames(vec![frame(0), frame(255)]);
    assert_eq!(
        draft(
            frames,
            VisionModel::Medium,
            NoteMode::Detailed,
            &AtomicBool::new(true)
        ),
        Err(Failure::Cancelled)
    );
}

#[test]
fn unrelated_loopback_listener_receives_no_request() {
    use std::io::Read;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let result = generate(
        address,
        peer::owned_by_ollama,
        Frames(vec![frame(0), frame(255)]),
        VisionModel::Medium,
        NoteMode::Detailed,
        &AtomicBool::new(false),
    );
    assert_eq!(result, Err(Failure::Unverified));
    let (mut socket, _) = listener.accept().unwrap();
    assert_eq!(socket.read(&mut [0]).unwrap(), 0);
}

#[test]
fn a_model_check_cannot_authorize_a_different_connection() {
    use std::io::Write;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let payload = read_post(&socket, "show");
        assert!(payload.get("images").is_none());
        let data = r#"{"capabilities":["vision"]}"#;
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",
            data.len()
        )
        .unwrap();
        listener
    });
    let result = generate(
        address,
        |_| true,
        Frames(vec![frame(0), frame(255)]),
        VisionModel::Medium,
        NoteMode::Detailed,
        &AtomicBool::new(false),
    );
    assert_eq!(result, Err(Failure::Unavailable));
    let listener = server.join().unwrap();
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}
