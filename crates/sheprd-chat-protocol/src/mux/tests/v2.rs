use super::*;
use flate2::{Compression, write::DeflateEncoder};

#[test]
fn v1_and_v2_frames_round_trip_and_reject_malformed_inputs() {
    let v1_hello = Frame::hello_v1(16);
    let v1_bytes = encoded(std::slice::from_ref(&v1_hello));
    assert_eq!(
        v1_bytes.len(),
        9 + 16,
        "v1 hello must stay 16 payload bytes"
    );
    assert_eq!(decode(&v1_bytes).unwrap(), Some(v1_hello));

    let v2_hello = Frame::hello(32);
    let v2_bytes = encoded(std::slice::from_ref(&v2_hello));
    assert_eq!(v2_bytes.len(), 9 + 20, "v2 hello carries 4-byte features");
    assert_eq!(decode(&v2_bytes).unwrap(), Some(v2_hello));

    let extra_frames = [
        Frame::SetPriority {
            stream: 3,
            priority: Priority::Background,
        },
        Frame::SetPriority {
            stream: 3,
            priority: Priority::High,
        },
        Frame::DataCompressed {
            stream: 3,
            bytes: vec![1, 2, 3, 4],
        },
    ];
    let bytes = encoded(&extra_frames);
    let mut reader = bytes.as_slice();
    for frame in &extra_frames {
        assert_eq!(Frame::read_from(&mut reader).unwrap().as_ref(), Some(frame));
    }
    assert!(Frame::read_from(&mut reader).unwrap().is_none());

    // A 20-byte Hello claiming version 1 is malformed.
    let mut bad_hello = v2_bytes;
    bad_hello[17..21].copy_from_slice(&VERSION_V1.to_le_bytes());
    assert!(matches!(decode(&bad_hello), Err(Error::Malformed(1))));

    // Invalid priority byte is malformed.
    let mut bad_priority = encoded(&[Frame::SetPriority {
        stream: 1,
        priority: Priority::High,
    }]);
    *bad_priority.last_mut().unwrap() = 7;
    assert!(matches!(decode(&bad_priority), Err(Error::Malformed(6))));

    // Decompression bomb (> MAX_DATA uncompressed) is refused with TooLarge.
    let mut bomb = DeflateEncoder::new(Vec::new(), Compression::best());
    bomb.write_all(&vec![b'A'; MAX_DATA + 1024]).unwrap();
    let bomb_bytes = bomb.finish().unwrap();
    assert!(bomb_bytes.len() < MAX_DATA);
    assert!(matches!(
        frame::decompress_payload(&bomb_bytes),
        Err(Error::TooLarge(_))
    ));

    // Corrupt deflate payload is refused as Malformed.
    assert!(matches!(
        frame::decompress_payload(&[0xff, 0xff, 0xff]),
        Err(Error::Malformed(7))
    ));
}

#[test]
fn high_priority_frames_preempt_queued_background_frames() {
    let host = Mux::host(MAX_STREAMS);
    let (mut input_r, mut input_w) = io::pipe().unwrap();
    let receiver = host.clone();
    let recv_thread = thread::spawn(move || receiver.receive_loop(&mut input_r));

    // Open two streams: stream 1 is Background, stream 2 is High.
    let setup = encoded(&[
        Frame::Open {
            stream: 1,
            endpoint: endpoint(ID),
        },
        Frame::SetPriority {
            stream: 1,
            priority: Priority::Background,
        },
        Frame::Open {
            stream: 2,
            endpoint: endpoint(OTHER),
        },
    ]);
    input_w.write_all(&setup).unwrap();

    let (_, mut bg) = host.accept().unwrap();
    let (_, mut hi) = host.accept().unwrap();
    // Wait until host applied SetPriority(1, Background).
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while bg.priority() != Priority::Background {
        assert!(std::time::Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }

    // Queue multiple background chunks BEFORE queuing high-priority chunks,
    // before send_loop starts draining.
    for chunk in [b"bg-1", b"bg-2", b"bg-3"] {
        bg.write_all(chunk).unwrap();
    }
    for chunk in [b"hi-1", b"hi-2"] {
        hi.write_all(chunk).unwrap();
    }

    let (mut out_r, out_w) = io::pipe().unwrap();
    let sender = host.clone();
    let send_thread = thread::spawn(move || sender.send_loop(out_w));

    // First frame is Hello, followed by High stream data BEFORE Background stream data.
    assert_eq!(
        Frame::read_from(&mut out_r).unwrap(),
        Some(Frame::hello(MAX_STREAMS))
    );
    let mut data_order = Vec::new();
    while data_order.len() < 2 {
        match Frame::read_from(&mut out_r).unwrap().unwrap() {
            Frame::Data { stream, bytes } => data_order.push((stream, bytes)),
            Frame::DataCompressed { stream, bytes } => {
                data_order.push((stream, frame::decompress_payload(&bytes).unwrap()));
            }
            _ => {}
        }
    }
    assert_eq!(
        data_order[0].0, 2,
        "high-priority stream must dequeue first"
    );
    assert_eq!(data_order[0].1, b"hi-1hi-2");
    assert_eq!(
        data_order[1].0, 1,
        "background stream still drains once high-priority is idle"
    );
    assert_eq!(data_order[1].1, b"bg-1bg-2bg-3");

    host.shutdown();
    drop(input_w);
    let _ = recv_thread.join();
    let _ = send_thread.join();
}

#[test]
fn promoting_stream_preserves_per_stream_byte_order() {
    let (client, host) = connected(MAX_STREAMS);
    let stream = client
        .open_with_priority(&endpoint(ID), Priority::Background)
        .unwrap();
    let (_, mut server_stream) = host.accept().unwrap();

    // Write chunks while Background, then promote to High mid-flight, then write more.
    stream.clone().write_all(b"part-1:").unwrap();
    stream.set_priority(Priority::High);
    stream.clone().write_all(b"part-2:").unwrap();
    stream.set_priority(Priority::Background);
    stream.clone().write_all(b"part-3").unwrap();
    stream.close();

    let mut received = Vec::new();
    server_stream.read_to_end(&mut received).unwrap();
    assert_eq!(received, b"part-1:part-2:part-3");
}

#[test]
fn wire_compression_compresses_json_skips_tiny_and_incompressible_and_tracks_window() {
    let host = Mux::host(MAX_STREAMS);
    let (mut from_host, mut to_host) = wire(&host);
    assert_eq!(
        Frame::read_from(&mut from_host).unwrap(),
        Some(Frame::hello(MAX_STREAMS))
    );
    to_host
        .write_all(&encoded(&[Frame::Open {
            stream: 1,
            endpoint: endpoint(ID),
        }]))
        .unwrap();
    let (_, mut stream) = host.accept().unwrap();

    // 1. Compressible JSON payload (> 256 bytes) goes out as DataCompressed and shrinks significantly.
    let json_payload =
        r#"{"type":"change","change":{"change":"append","id":42,"text":"hello world "}}"#
            .repeat(40);
    stream.write_all(json_payload.as_bytes()).unwrap();
    let frame = Frame::read_from(&mut from_host).unwrap().unwrap();
    match frame {
        Frame::DataCompressed { stream: 1, bytes } => {
            assert!(
                bytes.len() * 4 < json_payload.len(),
                "expected strong compression ratio: {} vs {}",
                bytes.len(),
                json_payload.len()
            );
            assert_eq!(
                frame::decompress_payload(&bytes).unwrap(),
                json_payload.as_bytes()
            );
        }
        other => panic!("expected DataCompressed for JSON payload, got {other:?}"),
    }

    // 2. Tiny payload (< 256 bytes) is sent uncompressed as Frame::Data.
    stream.write_all(b"tiny").unwrap();
    assert_eq!(
        Frame::read_from(&mut from_host).unwrap(),
        Some(Frame::Data {
            stream: 1,
            bytes: b"tiny".to_vec(),
        })
    );

    // 3. Incompressible pseudo-random payload falls back to Frame::Data.
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let random: Vec<u8> = (0..1024)
        .map(|_| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as u8
        })
        .collect();
    stream.write_all(&random).unwrap();
    assert_eq!(
        Frame::read_from(&mut from_host).unwrap(),
        Some(Frame::Data {
            stream: 1,
            bytes: random,
        })
    );

    // 4. End-to-end compressed transfer > 2x WINDOW preserves credit accounting.
    let (client, _echo_host) = echoing(MAX_STREAMS);
    assert_eq!(client.negotiated_features(), Features::ALL);
    let s = client.open(&endpoint(ID)).unwrap();
    let big = "repetitive transcript json chunk ".repeat((WINDOW as usize * 2) / 32 + 10);
    let writer = {
        let s = s.clone();
        let big = big.clone();
        thread::spawn(move || s.clone().write_all(big.as_bytes()))
    };
    let mut back = vec![0; big.len()];
    s.clone().read_exact(&mut back).unwrap();
    writer.join().unwrap().unwrap();
    assert_eq!(back, big.as_bytes());
}

#[test]
fn v2_client_interoperates_cleanly_with_v1_host() {
    let client = Mux::client();
    let host_v1 = Mux::host_v1(MAX_STREAMS);
    let (client_in, client_out) = wire(&client);
    let (host_in, host_out) = wire(&host_v1);
    thread::spawn(move || io::copy(&mut { client_in }, &mut { host_out }));
    thread::spawn(move || io::copy(&mut { host_in }, &mut { client_out }));

    let hello = client.wait_hello(Duration::from_secs(5)).unwrap();
    assert_eq!(hello.version, VERSION_V1);
    assert_eq!(hello.features, Features::NONE);
    assert_eq!(client.negotiated_features(), Features::NONE);

    let accepting = host_v1.clone();
    thread::spawn(move || {
        while let Some((_, stream)) = accepting.accept() {
            thread::spawn(move || {
                let _ = io::copy(&mut stream.clone(), &mut stream.clone());
                stream.close();
            });
        }
    });

    // Opening as Background and toggling priority must NOT send SetPriority or
    // DataCompressed to the v1 host.
    let stream = client
        .open_with_priority(&endpoint(ID), Priority::Background)
        .unwrap();
    stream.set_priority(Priority::High);
    let payload = "compatible payload ".repeat(64);
    round_trip(&stream, payload.as_bytes());
    assert!(!host_v1.is_ended());

    // A v1 host refuses unexpected v2 frames sent by a misbehaving peer.
    let strict_v1 = Mux::host_v1(MAX_STREAMS);
    let bad = encoded(&[
        Frame::Open {
            stream: 1,
            endpoint: endpoint(ID),
        },
        Frame::SetPriority {
            stream: 1,
            priority: Priority::Background,
        },
    ]);
    assert!(matches!(
        strict_v1.receive_loop(bad.as_slice()),
        Err(Error::Unexpected(6))
    ));
}
