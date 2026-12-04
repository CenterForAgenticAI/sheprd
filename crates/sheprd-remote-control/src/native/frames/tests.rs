use super::*;
use flate2::{Decompress, FlushDecompress};

/// What a phone does with each binary frame: inflates it through the
/// socket's one stream.
pub(crate) fn inflate(stream: &mut Decompress, frame: &[u8]) -> String {
    let mut out = Vec::with_capacity(frame.len() * 4);
    let mut read = 0;
    loop {
        if out.len() == out.capacity() {
            out.reserve(out.capacity().max(1024));
        }
        let before = stream.total_in();
        stream
            .decompress_vec(&frame[read..], &mut out, FlushDecompress::Sync)
            .unwrap();
        read += usize::try_from(stream.total_in() - before).unwrap();
        if read == frame.len() && out.len() < out.capacity() {
            return String::from_utf8(out).unwrap();
        }
    }
}

fn query(compress: Option<&str>) -> LiveQuery {
    LiveQuery {
        compress: compress.map(str::to_owned),
    }
}

fn bytes(frame: Message) -> Vec<u8> {
    match frame {
        Message::Binary(bytes) => bytes.to_vec(),
        other => panic!("not binary: {other:?}"),
    }
}

/// A home the size of one with many agents: a row each, most of it the
/// same from one send to the next.
fn home(working: usize) -> String {
    let chats: Vec<_> = (0..60)
        .map(|n| {
            serde_json::json!({
                "pane": format!("p{n}"),
                "tab": format!("t{n}"),
                "title": format!("Agent {n} fixing the flaky test in crate {n}"),
                "agent": "claude",
                "status": if n == working { "working" } else { "idle" },
                "summary": {
                    "connected": true,
                    "last_text": format!("Agent {n} ran the tests; all {n} of them pass now, and the change is ready for review."),
                    "turn_started_ms": 1_761_670_000_000_u64 + n as u64,
                },
            })
        })
        .collect();
    serde_json::json!({"type": "home", "home": {"computer": "build box", "workspaces": [{"id": "w1", "chats": chats}]}})
        .to_string()
}

#[test]
fn a_phone_that_does_not_ask_reads_text() {
    for compress in [None, Some("gzip"), Some("")] {
        let frame = query(compress)
            .encoding()
            .frame(r#"{"type":"bye"}"#.into())
            .unwrap();
        assert_eq!(frame, Message::Text(r#"{"type":"bye"}"#.into()));
    }
}

/// Each frame inflates in full on its own arrival, through one stream for
/// the socket, and a home that barely changed costs a fraction of the
/// first.
#[test]
fn deflated_frames_inflate_in_order_and_repeats_cost_little() {
    let mut encoding = query(Some("deflate")).encoding();
    let mut phone = Decompress::new(false);
    let messages = [
        home(1),
        home(2),
        r#"{"type":"bye","reason":"expired"}"#.into(),
        home(3),
    ];
    let mut sizes = Vec::new();
    for message in messages {
        let frame = bytes(encoding.frame(message.clone()).unwrap());
        // Every frame ends in the sync flush's empty stored block.
        assert!(frame.ends_with(&[0, 0, 0xff, 0xff]));
        sizes.push(frame.len());
        assert_eq!(inflate(&mut phone, &frame), message);
    }
    let first = home(1).len();
    // About 20 KB of JSON: the first send a tenth of it, the next, with
    // one row changed, a fiftieth.
    assert!(sizes[0] * 10 < first, "{sizes:?} of {first}");
    assert!(sizes[1] * 50 < first, "{sizes:?} of {first}");
}

/// A message larger than the first guess at its compressed size still
/// goes out whole.
#[test]
fn a_message_that_does_not_compress_goes_out_whole() {
    let mut encoding = query(Some("deflate")).encoding();
    let mut phone = Decompress::new(false);
    let noise: String = (0..20_000_u32)
        .map(|n| char::from(b'!' + u8::try_from(n.wrapping_mul(2_654_435_761) >> 26).unwrap()))
        .collect();
    let frame = bytes(encoding.frame(noise.clone()).unwrap());
    assert_eq!(inflate(&mut phone, &frame), noise);
}
