use crate::{
    Endpoint, RexBackend,
    wire::{CONTROL_PATH, DATA_PATH, GHOSTTY_SNAPSHOT_MAGIC},
};
use serde_json::{Value, json};
use sheprd_backend::{
    AgentStatus, Backend, ClientPaneInputEvent, ProgramState, Role, Size, SurfaceUpdate, Terminal,
};
use std::{
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use tungstenite::{
    Message,
    handshake::server::{Request, Response},
};

type RecordedCalls = Arc<Mutex<Vec<(String, Value)>>>;

/// In-process mock `rex-server` speaking `rex.control.v1` and
/// `rex.data.terminal.v1` over loopback TCP.
fn spawn_mock_server() -> (Endpoint, RecordedCalls) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let calls: RecordedCalls = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&calls);

    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let calls = Arc::clone(&recorded);
            thread::spawn(move || {
                let mut uri_path = String::new();
                #[allow(clippy::result_large_err)]
                let callback = |req: &Request, mut resp: Response| {
                    uri_path = req.uri().path().to_owned();
                    if let Some(proto) = req.headers().get("Sec-WebSocket-Protocol") {
                        resp.headers_mut()
                            .insert("Sec-WebSocket-Protocol", proto.clone());
                    }
                    Ok(resp)
                };
                let mut ws = match tungstenite::accept_hdr(stream, callback) {
                    Ok(ws) => ws,
                    Err(_) => return,
                };

                if uri_path == DATA_PATH {
                    // 1) Initial libghostty GHOSTSNP binary snapshot.
                    let mut snap = GHOSTTY_SNAPSHOT_MAGIC.to_vec();
                    snap.extend_from_slice(b"v1-dummy");
                    let _ = ws.send(Message::Binary(snap.into()));
                    // 2) Nonce-tagged resize control + live VT output + OSC 7501 status.
                    let payload = b"\x1b_rex1;n1;{\"type\":\"resize\",\"cols\":40,\"rows\":10}\x1b\\live-output\x1b]7501;state=working:app=codex\x07";
                    let _ = ws.send(Message::Binary(payload.to_vec().into()));
                    thread::sleep(Duration::from_millis(200));
                    let _ = ws.close(None);
                    return;
                }

                if uri_path == CONTROL_PATH {
                    while let Ok(msg) = ws.read() {
                        let Message::Text(text) = msg else {
                            continue;
                        };
                        let req: Value = serde_json::from_str(text.as_str()).unwrap();
                        let id = req["id"].as_str().unwrap_or_default().to_owned();
                        let method = req["method"].as_str().unwrap_or_default().to_owned();
                        let params = req["params"].clone();
                        calls.lock().unwrap().push((method.clone(), params));

                        let result = match method.as_str() {
                            "session.list" => json!({
                                "sessions": [{
                                    "id": "session:1",
                                    "label": "work",
                                    "windows": [{
                                        "id": "win:1",
                                        "title": "main",
                                        "layout": {
                                            "type": "block",
                                            "id": "block:1",
                                            "cwd": "/tmp",
                                            "title": "shell",
                                            "status": { "state": "idle", "app": "codex" }
                                        }
                                    }]
                                }]
                            }),
                            "session.attach" | "block.write" | "block.resize" | "block.close" => {
                                json!({ "ok": true })
                            }
                            "data.connect" => json!({
                                "ticket": "tok-123",
                                "reconnect_token": "rc-1",
                                "subprotocol": "rex.data.terminal.v1"
                            }),
                            "block.capture" => json!({
                                "text": "seeded-from-capture\r\n"
                            }),
                            _ => json!({}),
                        };
                        let reply = json!({
                            "type": "response",
                            "id": id,
                            "result": result,
                        });
                        if ws.send(Message::Text(reply.to_string().into())).is_err() {
                            break;
                        }
                    }
                }
            });
        }
    });

    (
        Endpoint::Tcp {
            host: "127.0.0.1".into(),
            port,
        },
        calls,
    )
}

#[test]
fn mock_rex_server_projects_sessions_and_streams_terminal_output() {
    let (endpoint, calls) = spawn_mock_server();
    let backend = RexBackend::new(endpoint, 1000).with_timeout(Duration::from_secs(2));

    // Session tree projection works end-to-end.
    let projected = backend.projected_sessions().unwrap();
    assert_eq!(projected.len(), 1);
    assert_eq!(projected[0].label, "work");
    assert_eq!(projected[0].tabs[0].blocks[0].agent, AgentStatus::Idle);

    // Flat Backend::terminals + attach + capture hydration + live stream + OSC 7501.
    let infos = backend.terminals().unwrap();
    assert_eq!(infos.len(), 1);
    let mut term = backend
        .attach(&infos[0].id, Size::new(40, 10).unwrap(), Role::Active)
        .unwrap();

    let mut saw_status = false;
    let mut screen_text = String::new();
    for _ in 0..10 {
        let updates = term.next(Duration::from_millis(50)).unwrap();
        for update in updates {
            match update {
                SurfaceUpdate::Frame(frame) => {
                    screen_text = frame
                        .cells
                        .iter()
                        .map(|c| c.symbol.as_str())
                        .collect::<String>();
                }
                SurfaceUpdate::Rows { rows, .. } => {
                    for row in rows {
                        let line: String = row.cells.iter().map(|c| c.symbol.as_str()).collect();
                        screen_text.push_str(&line);
                    }
                }
                SurfaceUpdate::ProgramStatus(status)
                    if status.state == ProgramState::Working
                        && status.app.as_deref() == Some("codex") =>
                {
                    saw_status = true;
                }
                _ => {}
            }
        }
        if saw_status && screen_text.contains("live-output") {
            break;
        }
    }
    assert!(
        screen_text.contains("seeded-from-capture"),
        "expected block.capture hydration, got: {screen_text:?}"
    );
    assert!(
        screen_text.contains("live-output"),
        "expected live VT stream bytes, got: {screen_text:?}"
    );
    assert!(
        saw_status,
        "expected OSC 7501 ProgramStatus from live stream"
    );

    // Input routes through block.write, kill routes through block.close.
    term.input(&ClientPaneInputEvent::TextCommit("ls\r".into()))
        .unwrap();
    backend.kill(&infos[0].id).unwrap();

    let recorded = calls.lock().unwrap();
    assert!(recorded.iter().any(|(m, _)| m == "block.capture"));
    assert!(
        recorded
            .iter()
            .any(|(m, p)| m == "block.write" && p["data"] == "ls\r")
    );
    assert!(recorded.iter().any(|(m, _)| m == "block.close"));
}
