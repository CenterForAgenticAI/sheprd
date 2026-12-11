//! A service's refusal becomes a bounded, readable reason, and never reads
//! as audio.

use super::*;
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::Duration,
};

#[test]
fn a_refusal_is_a_bounded_single_line_with_a_fallback() {
    // A multi-line JSON answer collapses to one readable line.
    let detail = error_detail(b"{\n  \"error\": {\n    \"message\": \"model not found\"\n  }\n}");
    assert!(!detail.contains('\n'));
    assert!(detail.contains("model not found"));
    // Control bytes disappear; the readable text stays.
    assert_eq!(error_detail(b"bad\x00\x07key"), "badkey");
    // An empty or unreadable answer falls back rather than showing nothing.
    assert_eq!(error_detail(b""), "it gave no reason");
    assert_eq!(error_detail(b"  \n\t "), "it gave no reason");
    // A long answer is bounded, with an ellipsis marking the cut.
    let long = error_detail(&vec![b'x'; 5000]);
    assert!(long.chars().count() <= 401);
    assert!(long.ends_with('…'));
}

#[test]
fn a_provider_refusal_carries_its_reason_into_the_error() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        // Read the request head, then its body, so closing the socket does
        // not reset the connection while the client is still reading.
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
        let mut body = vec![0; length];
        let _ = socket.read_exact(&mut body);
        let answer = b"{\"error\":{\"message\":\"the model tts-1 is not served here\"}}";
        write!(
            socket,
            "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            answer.len()
        )
        .unwrap();
        socket.write_all(answer).unwrap();
        socket.flush().unwrap();
    });
    let account = Account {
        provider: Provider::Custom,
        voice: "alloy".to_owned(),
        key: SecretString::from("").into(),
        address: Some(format!("http://{address}/v1")),
        model: Some("tts-1".to_owned()),
    };
    let error = match request_speech(&account, "hello", &http_agent_lenient(5)) {
        Ok(_) => panic!("a 400 must not read as audio"),
        Err(error) => error,
    };
    match error {
        Error::Rejected { status, detail } => {
            assert_eq!(status, 400);
            assert!(detail.contains("not served here"), "got: {detail}");
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
    server.join().unwrap();
}
