use crate::{
    Endpoint,
    wire::{
        ControlFrame, ControlRequest, DataChunk, DataControl, DataFrameParser,
        GHOSTTY_SNAPSHOT_MAGIC,
    },
};
use serde_json::json;
use std::path::PathBuf;

#[test]
fn parses_endpoints_for_unix_tcp_ipv6_port80_and_ssh() {
    assert_eq!(
        Endpoint::parse("/tmp/rex.sock").unwrap(),
        Endpoint::Unix(PathBuf::from("/tmp/rex.sock"))
    );
    assert_eq!(
        Endpoint::parse("unix:///run/user/1000/rex/server.sock").unwrap(),
        Endpoint::Unix(PathBuf::from("/run/user/1000/rex/server.sock"))
    );
    assert_eq!(
        Endpoint::parse("127.0.0.1:7297").unwrap(),
        Endpoint::tcp("127.0.0.1", 7297)
    );
    assert_eq!(
        Endpoint::parse("tcp://100.64.0.5:7297").unwrap(),
        Endpoint::tcp("100.64.0.5", 7297)
    );
    // Explicit and default port 80.
    assert_eq!(
        Endpoint::parse("127.0.0.1:80").unwrap(),
        Endpoint::tcp("127.0.0.1", 80)
    );
    assert_eq!(
        Endpoint::parse("ws://127.0.0.1:80").unwrap(),
        Endpoint::tcp("127.0.0.1", 80)
    );
    assert_eq!(
        Endpoint::parse("http://localhost:80").unwrap(),
        Endpoint::tcp("localhost", 80)
    );
    // IPv6 stores bare address without brackets and formats URI with one pair.
    let ipv6 = Endpoint::parse("ws://[::1]:7297").unwrap();
    assert_eq!(ipv6, Endpoint::tcp("::1", 7297));
    assert_eq!(
        ipv6.ws_uri("/api/control", None),
        "ws://[::1]:7297/api/control"
    );
    assert_eq!(
        Endpoint::parse("[::1]:80").unwrap(),
        Endpoint::tcp("::1", 80)
    );
    assert_eq!(
        Endpoint::parse("ssh://dev@buildbox/run/rex.sock").unwrap(),
        Endpoint::Ssh {
            target: "dev@buildbox".into(),
            remote_socket: Some(PathBuf::from("/run/rex.sock")),
        }
    );
    assert!(Endpoint::parse("").is_err());
    assert!(Endpoint::parse("localhost").is_err());
    assert!(Endpoint::parse("tcp://127.0.0.1").is_err());
    assert!(Endpoint::parse("ftp://example.com:21").is_err());
}

#[test]
fn control_frames_round_trip_and_tolerate_unknown_types() {
    let req = ControlRequest::new("7", "session.list", json!({}));
    let encoded = serde_json::to_string(&req).unwrap();
    assert!(encoded.contains(r#""type":"request""#));
    assert!(encoded.contains(r#""id":"7""#));

    let resp: ControlFrame =
        serde_json::from_str(r#"{"type":"response","id":"7","result":{"sessions":[]}}"#).unwrap();
    assert!(matches!(resp, ControlFrame::Response { id, .. } if id == "7"));

    let evt: ControlFrame = serde_json::from_str(
        r#"{"type":"event","event":"block.pwd_changed","session_id":"s1","payload":{"block_id":"b1","pwd":"/tmp"}}"#,
    )
    .unwrap();
    assert!(matches!(evt, ControlFrame::Event { event, .. } if event == "block.pwd_changed"));

    let future: ControlFrame = serde_json::from_str(r#"{"type":"future_frame","x":1}"#).unwrap();
    assert_eq!(future, ControlFrame::Other);
}

#[test]
fn data_parser_splits_ghostsnp_nonce_controls_and_preserves_kitty_apc() {
    let mut parser = DataFrameParser::default();

    // First binary frame carries the libghostty GHOSTSNP snapshot.
    let mut snap = GHOSTTY_SNAPSHOT_MAGIC.to_vec();
    snap.extend_from_slice(&[1, 2, 3, 4]);
    assert_eq!(parser.feed_frame(&snap), vec![DataChunk::Snapshot(snap)]);

    // Next frames carry mixed text, fragmented rex1 APC resize control, and
    // a Kitty graphics APC that must pass through untouched to the emulator.
    let stream = b"hello\x1b_rex1;n-42;{\"type\":\"resize\",\"cols\":120,\"rows\":40}\x1b\\\x1b_Ga=q,i=1;AAAA\x1b\\world";
    let mut chunks = Vec::new();
    for byte in stream {
        chunks.extend(parser.feed_frame(&[*byte]));
    }

    let mut controls = Vec::new();
    let mut bytes = Vec::new();
    for chunk in chunks {
        match chunk {
            DataChunk::Control { nonce, control } => controls.push((nonce, control)),
            DataChunk::Bytes(b) => bytes.extend_from_slice(&b),
            DataChunk::Snapshot(_) => panic!("unexpected second snapshot"),
        }
    }
    assert_eq!(
        controls,
        vec![(
            "n-42".into(),
            DataControl::Resize {
                cols: 120,
                rows: 40,
            }
        )]
    );
    assert_eq!(bytes, b"hello\x1b_Ga=q,i=1;AAAA\x1b\\world");
}

#[test]
fn ghostsnp_header_validation_checks_magic_version_and_bounds() {
    use crate::ghostsnp::{SnapshotError, SnapshotHeader, parse_header};
    let mut valid = GHOSTTY_SNAPSHOT_MAGIC.to_vec();
    valid.extend_from_slice(&1u16.to_le_bytes());
    valid.extend_from_slice(&0u16.to_le_bytes());
    valid.extend_from_slice(&[0xaa, 0xbb]);
    assert_eq!(
        parse_header(&valid),
        Ok(SnapshotHeader {
            version: 1,
            flags: 0,
            total_bytes: 14,
        })
    );
    assert_eq!(parse_header(b"GHOST"), Err(SnapshotError::Truncated));
    assert_eq!(
        parse_header(b"NOTGHOST\x01\x00\x00\x00"),
        Err(SnapshotError::BadMagic)
    );
    assert_eq!(
        parse_header(b"GHOSTSNP\x00\x00\x00\x00"),
        Err(SnapshotError::UnsupportedVersion(0))
    );
}
