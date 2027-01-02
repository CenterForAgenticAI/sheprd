//! An agent whose broker is from before the agent log, or restarts under it.

use crate::mcp::{BrokerTransport, SocketTransport};
use serde_json::Value;
use sheprd_machine_broker_client::protocol::{
    ErrorCode, LogQuery, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, Owner, OwnerKind, PROTOCOL_VERSION,
    Reply, Request, WireResponse, read_frame, write_frame,
};
use std::{os::unix::net::UnixListener, sync::mpsc};

fn greeting() -> WireResponse {
    WireResponse::ok(Reply::Hello {
        protocol: PROTOCOL_VERSION,
        broker_version: "20261228.526".into(),
        boot_id: "boot".into(),
    })
}

/// Answers a hello, and hangs up after anything else, as such a broker does.
/// Ends after `connections`, and returns how many requests it refused.
fn older_broker(listener: UnixListener, connections: usize) -> std::thread::JoinHandle<usize> {
    std::thread::spawn(move || {
        let mut refused = 0;
        for stream in listener.incoming().take(connections) {
            let stream = stream.unwrap();
            while let Ok(request) = read_frame::<Value>(&stream, MAX_REQUEST_BYTES) {
                let hello = request.to_string().contains("hello");
                let response = if hello {
                    greeting()
                } else {
                    refused += 1;
                    WireResponse::error(
                        ErrorCode::InvalidRequest,
                        "invalid broker JSON: unknown variant `log_read`, expected `hello`",
                    )
                };
                write_frame(&stream, &response, MAX_RESPONSE_BYTES).unwrap();
                if !hello {
                    break;
                }
            }
        }
        refused
    })
}

#[test]
fn an_older_broker_is_called_one_every_time() {
    let dir = crate::test_dir::private_dir();
    let socket = dir.path().join("broker.sock");
    let broker = older_broker(UnixListener::bind(&socket).unwrap(), 2);
    let owner = Owner::new("mcp-test", "Claude", OwnerKind::Agent).unwrap();
    let mut transport = SocketTransport::new(socket, owner);
    // The second call must not use the connection the first one lost.
    for _ in 0..2 {
        let query = LogQuery::default();
        let error = transport.call(Request::LogRead { query }).unwrap_err();
        assert_eq!(error.code, Some(ErrorCode::InvalidRequest));
        assert!(error.message.contains("older than this program"));
    }
    assert_eq!(broker.join().unwrap(), 2);
}

#[test]
fn a_call_after_the_broker_restarted_goes_through_once() {
    let dir = crate::test_dir::private_dir();
    let socket = dir.path().join("broker.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let (gone, wait) = mpsc::channel();
    // Each connection ends after one call, as with a broker that is replaced.
    let broker = std::thread::spawn(move || {
        let mut calls = Vec::new();
        for stream in listener.incoming().take(2) {
            let stream = stream.unwrap();
            let _: Request = read_frame(&stream, MAX_REQUEST_BYTES).unwrap();
            write_frame(&stream, &greeting(), MAX_RESPONSE_BYTES).unwrap();
            calls.push(read_frame::<Request>(&stream, MAX_REQUEST_BYTES).unwrap());
            let machines = WireResponse::ok(Reply::Machines {
                machines: Vec::new(),
            });
            write_frame(&stream, &machines, MAX_RESPONSE_BYTES).unwrap();
            // A concurrent fork can briefly hold a copy of the descriptor.
            // Make the hangup observable before signaling the client.
            stream.shutdown(std::net::Shutdown::Both).unwrap();
            gone.send(()).unwrap();
        }
        calls
    });
    let owner = Owner::new("mcp-test", "Claude", OwnerKind::Agent).unwrap();
    let mut transport = SocketTransport::new(socket, owner);
    for _ in 0..2 {
        transport.call(Request::ListMachines).unwrap();
        wait.recv().unwrap();
    }
    let calls = broker.join().unwrap();
    assert_eq!(calls, [Request::ListMachines, Request::ListMachines]);
}
