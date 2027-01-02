//! Drive a real headless chat through its private attach socket. A loopback
//! endpoint cannot finish either request until the transcript changes.
#![cfg(all(unix, feature = "moltis"))]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use sheprd_chat_protocol::{
    self as chat, Agent, ClientKind, ClientMessage, CommandId, EndpointId, EntryKind, HostAgents,
    ServerMessage, Status, Transcript, TurnEnd,
};
use sheprd_client::private_endpoint::{Connection, Reader, Writer};

const WAIT: Duration = Duration::from_secs(15);

fn binary(root: &Path) -> Command {
    // Concurrent feature builds can replace Cargo's shared bin midway
    // through a fixture. Allow pinning a private copy of that same build.
    let executable = std::env::var_os("SHEPRD_ACP_TEST_HELPER")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_sheprd-acp").into());
    binary_at(root, executable)
}

fn binary_at(root: &Path, executable: std::ffi::OsString) -> Command {
    let mut cmd = sheprd_client::new_command(executable);
    cmd.current_dir(root)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", root)
        .env("XDG_STATE_HOME", root.join("state"))
        .env("XDG_CONFIG_HOME", root.join("config"))
        .env("SHEPRD_PROVIDER_PROFILE", "simple");
    cmd
}

fn inventory(root: &Path, profile: &str) -> chat::AgentInfo {
    let listing = binary(root)
        .env("SHEPRD_PROVIDER_PROFILE", profile)
        .args(["agents", "--json"])
        .output()
        .unwrap();
    assert!(listing.status.success());
    HostAgents::parse(&listing.stdout)
        .unwrap()
        .agents
        .into_iter()
        .find(|a| a.agent == Agent::Moltis)
        .unwrap()
}

fn setup(root: &Path, url: String) -> String {
    manage(root,json!({"op":"save","revision":0,"draft":{"kind":"custom","alias":"Local test","endpoint":url}}))["default_choice"].as_str().unwrap().to_owned()
}

fn manage(root: &Path, request: Value) -> Value {
    manage_with(binary(root), request)
}

fn manage_with(mut command: Command, mut request: Value) -> Value {
    request["version"] = 1.into();
    request["profile"] = "simple".into();
    let mut setup = command
        .args(["providers", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = setup.stdin.take().unwrap();
    writeln!(input, "{request}").unwrap();
    let mut result = None;
    for line in BufReader::new(setup.stdout.take().unwrap()).lines() {
        let event: Value = serde_json::from_str(&line.unwrap()).unwrap();
        if event["event"] == "progress" {
            continue;
        }
        assert_eq!(event["event"], "result", "{event}");
        result = Some(event["snapshot"].clone());
        break;
    }
    assert!(setup.wait().unwrap().success());
    result.unwrap()
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Chat {
    _child: Process,
    reader: Reader,
    writer: Writer,
    transcript: Transcript,
}

impl Chat {
    fn open(root: &Path, session: Option<&str>) -> Self {
        Self::open_with(binary(root), root, session)
    }

    fn open_with(mut command: Command, root: &Path, session: Option<&str>) -> Self {
        let endpoint = EndpointId::random();
        let dir = chat::endpoint_dir_with(|key| {
            (key == "XDG_STATE_HOME").then(|| root.join("state").into_os_string())
        })
        .unwrap();
        let path = chat::endpoint_path(&dir, &endpoint);
        command
            .env(chat::ENDPOINT_ENV, endpoint.as_str())
            .args(["--headless", "--no-gateway"]);
        if let Some(id) = session {
            command.args(["--resume", id]);
        }
        // Start with the legacy spelling (also accepted by the previous
        // helper) and resume that same session through the public name.
        let agent = if session.is_some() { "lumen" } else { "moltis" };
        let mut child = Process(command.arg(agent).stdin(Stdio::null()).spawn().unwrap());
        let start = Instant::now();
        let conn = loop {
            if let Ok(conn) = Connection::connect(&path, WAIT) {
                break conn;
            }
            assert!(
                child.0.try_wait().unwrap().is_none() && start.elapsed() < WAIT,
                "No chat socket"
            );
            thread::sleep(Duration::from_millis(10));
        };
        let (mut reader, mut writer, _) = conn.split().unwrap();
        reader.set_timeout(Some(WAIT)).unwrap();
        chat::write_frame(
            &mut writer,
            &ClientMessage::Hello {
                client: ClientKind::Gui,
                revision: chat::REVISION,
                since: None,
                version: chat::VERSION,
                drafts: false,
                auth: false,
                initial_tail: 0,
                lazy_media: false,
                viewed: false,
                reports: false,
                roles: false,
                time_limits: false,
            },
        )
        .unwrap();
        let mut chat = Self {
            _child: child,
            reader,
            writer,
            transcript: Transcript::new("Moltis"),
        };
        chat.until(|t| t.status == Status::Idle && t.session.is_some());
        chat
    }

    fn until(&mut self, condition: impl Fn(&Transcript) -> bool) {
        let start = Instant::now();
        while !condition(&self.transcript) {
            let next = chat::read_frame::<_, ServerMessage>(&mut self.reader)
                .unwrap_or_else(|e| panic!("{e}: {:?}", self.transcript.entries))
                .unwrap();
            match next {
                ServerMessage::Snapshot { transcript, .. } => self.transcript = *transcript,
                ServerMessage::Change { change, .. } => self.transcript.apply(&change).unwrap(),
                ServerMessage::Ack {
                    rejected: Some(r), ..
                } => panic!("Rejected {r:?}"),
                _ => {}
            }
            assert!(
                !matches!(
                    self.transcript.status,
                    Status::Failed { .. } | Status::Exited { .. }
                ),
                "{:?}",
                self.transcript.status
            );
            assert!(start.elapsed() < WAIT);
        }
    }

    fn send(&mut self, command: chat::Command) {
        chat::write_frame(
            &mut self.writer,
            &ClientMessage::Command {
                id: CommandId::random(),
                command,
            },
        )
        .unwrap();
    }

    fn select(&mut self, id: &str, value: &str) {
        self.send(chat::Command::SetOption {
            id: id.into(),
            value: chat::OptionValue::Choice { id: value.into() },
        });
        self.until(|t| {
            t.options.iter().any(|option| {
                option.id == id
                    && matches!(&option.kind,chat::OptionKind::Select{current,..} if current==value)
            })
        });
    }

    fn prompt(&mut self, text: &str) {
        self.send(chat::Command::Prompt {
            text: text.into(),
            attachments: Vec::new(),
            origin: None,
        });
        self.until(|t| t.status == Status::Working);
    }
}

// A failed route selection should fail the fixture promptly even if the
// worker never opens the socket we expect.
fn accept(listener: &TcpListener) -> TcpStream {
    let start = Instant::now();
    listener.set_nonblocking(true).unwrap();
    loop {
        match listener.accept() {
            Ok((socket, _)) => {
                listener.set_nonblocking(false).unwrap();
                socket.set_nonblocking(false).unwrap();
                socket.set_read_timeout(Some(WAIT)).unwrap();
                return socket;
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock && start.elapsed() < WAIT =>
            {
                thread::sleep(Duration::from_millis(2))
            }
            Err(error) => panic!("Expected a provider request: {error}"),
        }
    }
}

fn request_with_key(listener: &TcpListener, route: &str, key: Option<&str>) -> (TcpStream, Value) {
    let socket = accept(listener);
    let mut reader = BufReader::new(socket);
    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    assert!(line.starts_with(route), "{line}");
    let mut size = 0;
    let mut authorized = false;
    loop {
        line.clear();
        assert_ne!(reader.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        if let Some(key) = key
            && let Some((header, value)) = line.split_once(':')
            && header.eq_ignore_ascii_case("authorization")
        {
            assert!(
                !authorized && value.trim() == format!("Bearer {key}"),
                "unexpected credential"
            );
            authorized = true;
        }
        if let Some(length) = line.to_ascii_lowercase().strip_prefix("content-length: ") {
            size = length.trim().parse().unwrap();
        }
    }
    assert!(key.is_none() || authorized, "missing credential");
    let mut bytes = vec![0; size];
    reader.read_exact(&mut bytes).unwrap();
    let body = if size == 0 {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (reader.into_inner(), body)
}

fn completion(listener: &TcpListener) -> (TcpStream, Value) {
    completion_with_key(listener, None)
}

fn completion_with_key(listener: &TcpListener, key: Option<&str>) -> (TcpStream, Value) {
    let (mut socket, body) = request_with_key(listener, "POST /v1/chat/completions ", key);
    assert_eq!(body["stream"], true);

    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    (socket, body)
}

fn delta(socket: &mut TcpStream, delta: Value) {
    write!(
        socket,
        "data: {}\n\n",
        json!({"choices":[{"index":0,"delta":delta}]})
    )
    .unwrap();
}

fn finish(mut socket: TcpStream, reason: &str) {
    write!(
        socket,
        "data: {}\n\ndata: [DONE]\n\n",
        json!({"choices":[{"index":0,"delta":{},"finish_reason":reason}],
        "usage":{"prompt_tokens":7,"completion_tokens":2,"total_tokens":9}})
    )
    .unwrap();
}

fn answer(t: &Transcript) -> String {
    t.entries
        .iter()
        .filter_map(|e| match &e.kind {
            EntryKind::Agent { text } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn discover(listener: &TcpListener) {
    discover_with_key(listener, None);
}

fn discover_with_key(listener: &TcpListener, key: Option<&str>) {
    let (mut models, _) = request_with_key(listener, "GET /v1/models ", key);
    let list = json!({"data":[{"id":"fixture-chat"},{"id":"other"}]}).to_string();
    write!(models,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{list}",list.len()).unwrap();
    drop(models);
}

#[test]
fn progressive_tool_turn_resume_and_cancel() {
    let tmp = tempfile::tempdir_in("/tmp").unwrap();
    let root = tmp.path();
    assert!(inventory(root, "simple").model_choices().is_empty());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let (release, gate) = crossbeam_channel::bounded(1);
    let server = thread::spawn(move || {
        discover(&listener);
        let (mut first, body) = completion(&listener);
        assert_eq!(body["model"], "fixture-chat");
        assert!(
            body["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["function"]["name"] == "mcp__sheprd-thread__thread_read")
        );
        assert!(
            body["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["function"]["name"] == "read_file")
        );
        delta(&mut first, json!({"reasoning_content":"Thinking"}));
        delta(&mut first, json!({"content":"Checking "}));
        gate.recv_timeout(WAIT).unwrap();
        delta(
            &mut first,
            json!({"tool_calls":[{"index":2,"id":"read-1","type":"function",
            "function":{"name":"read_file","arguments":"{\"path\":\""}}]}),
        );
        delta(
            &mut first,
            json!({"tool_calls":[{"index":2,"function":{"arguments":"note.txt\"}"}}]}),
        );
        finish(first, "tool_calls");
        let (mut second, body) = completion(&listener);
        assert!(
            body["messages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["role"] == "tool"
                    && m["tool_call_id"] == "read-1"
                    && m["content"].as_str().unwrap().contains("fixture value"))
        );
        delta(&mut second, json!({"content":"Found"}));
        gate.recv_timeout(WAIT).unwrap();
        delta(&mut second, json!({"content":" it."}));
        finish(second, "stop");
        let (mut third, body) = completion(&listener);
        assert!(
            body["messages"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["role"] == "tool" && m["tool_call_id"] == "read-1")
        );
        delta(&mut third, json!({"content":"Interrupted"}));
        gate.recv_timeout(WAIT).unwrap();
    });
    let choice = setup(root, url);
    assert!(inventory(root, "sheprd").model_choices().is_empty());
    assert!(
        inventory(root, "simple")
            .model_choices()
            .iter()
            .any(|c| c.id == choice)
    );
    std::fs::write(root.join("note.txt"), "fixture value").unwrap();
    let mut chat = Chat::open(root, None);
    let id = chat.transcript.session.as_ref().unwrap().id.clone();
    chat.prompt("read note.txt");
    chat.until(|t| answer(t) == "Checking ");
    assert!(
        chat.transcript
            .entries
            .iter()
            .any(|e| matches!(&e.kind,EntryKind::Thought{text} if text=="Thinking"))
    );
    release.send(()).unwrap();
    chat.until(|t| !t.permissions.is_empty());
    let permission = chat.transcript.permissions[0].id;
    chat.send(chat::Command::Answer {
        permission,
        option: "allow".into(),
    });
    chat.until(|t| answer(t) == "Checking Found");
    release.send(()).unwrap();
    chat.until(|t| t.status == Status::Idle);
    assert_eq!(answer(&chat.transcript), "Checking Found it.");
    assert!(chat.transcript.entries.iter().any(|e| matches!(&e.kind,EntryKind::Turn(turn) if turn.end==TurnEnd::Done && turn.tokens.is_some_and(|tokens|tokens.total==18))));
    drop(chat);
    let mut chat = Chat::open(root, Some(&id));
    assert_eq!(answer(&chat.transcript), "Checking Found it.");
    chat.prompt("continue");
    chat.until(|t| answer(t).ends_with("Interrupted"));
    chat.send(chat::Command::Cancel);
    chat.until(|t| t.status == Status::Idle);
    assert!(
        chat.transcript
            .entries
            .iter()
            .any(|e| matches!(&e.kind,EntryKind::Turn(turn) if turn.end==TurnEnd::Cancelled))
    );
    release.send(()).unwrap();
    server.join().unwrap();
}

#[test]
fn configure_an_open_chat_deny_a_write_then_switch_to_plain_chat() {
    let tmp = tempfile::tempdir_in("/tmp").unwrap();
    let root = tmp.path();
    let mut chat = Chat::open(root, None);
    assert!(
        chat.transcript
            .options
            .iter()
            .all(|o| o.id == "refresh_models")
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let (release, gate) = crossbeam_channel::bounded(1);
    let server = thread::spawn(move || {
        discover(&listener);
        let (mut tool, _) = completion(&listener);
        delta(
            &mut tool,
            json!({"tool_calls":[{"index":0,"id":"write-1","type":"function",
            "function":{"name":"write_file","arguments":json!({"path":"new.txt","content":"unexpected"}).to_string()}}]}),
        );
        finish(tool, "tool_calls");
        let (mut reply, body) = completion(&listener);
        assert!(body["messages"].as_array().unwrap().iter().any(|item| {
            item["role"] == "tool"
                && item["content"]
                    .as_str()
                    .unwrap()
                    .contains("Permission denied")
        }));
        delta(&mut reply, json!({"content":"Denied."}));
        finish(reply, "stop");

        let (mut plain, body) = completion(&listener);
        assert!(body.get("tools").is_none());
        assert_eq!(body["model"], "other");
        delta(&mut plain, json!({"content":"No tools"}));
        gate.recv_timeout(WAIT).unwrap();
        delta(&mut plain, json!({"content":" needed."}));
        finish(plain, "stop");
    });
    let initial = setup(root, url);
    let configured = inventory(root, "simple");
    let other = configured
        .model_choices()
        .iter()
        .find(|c| c.id != initial)
        .unwrap();
    chat.prompt("try writing");
    chat.until(|t| !t.permissions.is_empty());
    assert!(!root.join("new.txt").exists());
    let permission = chat.transcript.permissions[0].id;
    chat.send(chat::Command::Answer {
        permission,
        option: "deny".into(),
    });
    chat.until(|t| t.status == Status::Idle);
    assert_eq!(answer(&chat.transcript), "Denied.");
    assert!(!root.join("new.txt").exists());

    chat.select("model", &other.id);
    chat.select("tools", "off");
    chat.prompt("plain");
    approve(&mut chat);
    chat.until(|t| answer(t) == "Denied.No tools");
    release.send(()).unwrap();
    chat.until(|t| t.status == Status::Idle);
    assert_eq!(answer(&chat.transcript), "Denied.No tools needed.");
    server.join().unwrap();
}

#[test]
fn cancelled_permission_cannot_authorize_another_turn_with_the_same_provider_call_id() {
    let tmp = tempfile::tempdir_in("/tmp").unwrap();
    let root = tmp.path();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        discover(&listener);
        for path in ["cancelled.txt", "approved.txt"] {
            let (mut tool, body) = completion(&listener);
            assert!(
                !body["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|m| m["role"] == "tool")
            );
            delta(
                &mut tool,
                json!({"tool_calls":[{"index":0,"id":"same","type":"function",
                "function":{"name":"write_file","arguments":json!({"path":path,"content":"written"}).to_string()}}]}),
            );
            finish(tool, "tool_calls");
        }
        let (mut reply, body) = completion(&listener);
        assert!(body["messages"].as_array().unwrap().iter().any(|m| {
            m["role"] == "tool"
                && m["tool_call_id"] == "same"
                && m["content"].as_str().unwrap().contains("approved.txt")
        }));
        delta(&mut reply, json!({"content":"Saved."}));
        finish(reply, "stop");
    });
    setup(root, url);
    let mut chat = Chat::open(root, None);
    chat.prompt("abandon");
    chat.until(|t| !t.permissions.is_empty());
    let first = chat.transcript.permissions[0].id;
    chat.send(chat::Command::Cancel);
    chat.until(|t| t.status == Status::Idle && t.permissions.is_empty());
    assert!(!root.join("cancelled.txt").exists());
    chat.prompt("write again");
    chat.until(|t| !t.permissions.is_empty());
    let second = chat.transcript.permissions[0].id;
    assert_ne!(first, second);
    assert!(!root.join("approved.txt").exists());
    chat.send(chat::Command::Answer {
        permission: second,
        option: "allow".into(),
    });
    chat.until(|t| t.status == Status::Idle);
    assert_eq!(answer(&chat.transcript), "Saved.");
    assert!(chat.transcript.entries.iter().any(
        |entry| matches!(&entry.kind, EntryKind::Tool(tool)
        if tool.status == chat::ToolStatus::Completed && tool.content.iter().any(|block|
            matches!(block, chat::ToolContent::Diff { new, old: None, .. } if new == "written")))
    ));
    assert!(!root.join("cancelled.txt").exists());
    assert_eq!(
        std::fs::read_to_string(root.join("approved.txt")).unwrap(),
        "written"
    );
    assert!(!chat.transcript.entries.iter().any(|entry| matches!(&entry.kind, EntryKind::Tool(tool) if matches!(tool.status,chat::ToolStatus::Pending | chat::ToolStatus::InProgress))));
    server.join().unwrap();
}

#[test]
fn changing_an_endpoint_requires_explicit_reselection_even_if_the_model_id_matches() {
    let tmp = tempfile::tempdir_in("/tmp").unwrap();
    let root = tmp.path();
    let first = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", first.local_addr().unwrap());
    let original = thread::spawn(move || discover(&first));
    let previous = setup(root, url);
    original.join().unwrap();
    let mut chat = Chat::open(root, None);
    let snapshot = manage(root, json!({"op":"snapshot"}));
    let second = TcpListener::bind("127.0.0.1:0").unwrap();
    let replacement_url = format!("http://{}/v1", second.local_addr().unwrap());
    let replacement = thread::spawn(move || {
        discover(&second);
        let (mut socket, body) = completion(&second);
        assert_eq!(body["model"], "fixture-chat");
        assert!(!body.to_string().contains("private prompt"));
        assert!(body.to_string().contains("after selection"));
        delta(&mut socket, json!({"content":"Received."}));
        finish(socket, "stop");
    });
    let updated = manage(
        root,
        json!({"op":"save","revision":snapshot["revision"],"draft":{
            "id":snapshot["providers"][0]["id"],"kind":"custom","alias":"Local test","endpoint":replacement_url
        }}),
    );
    let choice = updated["default_choice"].as_str().unwrap();
    assert_ne!(choice, previous);
    chat.prompt("private prompt");
    chat.until(|t| t.status == Status::Idle);
    assert!(
        chat.transcript
            .entries
            .iter()
            .any(|entry| matches!(&entry.kind,EntryKind::Turn(turn) if turn.end==TurnEnd::Failed))
    );
    assert!(chat.transcript.options.iter().any(|o| o.id == "model"
        && o.find_choice(choice).is_some()
        && o.find_choice(&previous).is_none()));
    chat.select("model", choice);
    chat.prompt("after selection");
    chat.until(|t| t.status == Status::Idle);
    assert_eq!(answer(&chat.transcript), "Received.");
    replacement.join().unwrap();
}

#[test]
fn provider_disables_tools_and_broken_stream_never_claims_success_or_retries() {
    let tmp = tempfile::tempdir_in("/tmp").unwrap();
    let root = tmp.path();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        discover(&listener);
        let (mut socket, body) = completion(&listener);
        assert!(body.get("tools").is_none());
        delta(&mut socket, json!({"content":"Partial"}));
        drop(socket);
        let (mut retry, body) = completion(&listener);
        assert!(body.to_string().contains("manual follow-up"));
        assert!(body.get("tools").is_none());
        delta(&mut retry, json!({"content":"Recovered"}));
        finish(retry, "stop");
    });
    let choice = setup(root, url);
    let snapshot = manage(root, json!({"op":"snapshot"}));
    manage(
        root,
        json!({"op":"tune","revision":snapshot["revision"],"choice":choice,
        "tuning":{"tool_mode":"off"}}),
    );
    let mut chat = Chat::open(root, None);
    assert!(chat.transcript.options.iter().any(|o| o.id == "tools"
        && o.find_choice("off").is_some()
        && o.find_choice("native").is_none()));
    chat.prompt("interrupt this response");
    chat.until(|t| t.status == Status::Idle);
    assert_eq!(answer(&chat.transcript), "Partial");
    assert!(
        chat.transcript
            .entries
            .iter()
            .any(|entry| matches!(&entry.kind,EntryKind::Turn(turn) if turn.end==TurnEnd::Failed))
    );
    chat.prompt("manual follow-up");
    chat.until(|t| t.status == Status::Idle);
    assert_eq!(answer(&chat.transcript), "PartialRecovered");
    server.join().unwrap();
}

#[test]
fn approved_thread_search_uses_the_real_sheprd_mcp_server() {
    let tmp = tempfile::tempdir_in("/tmp").unwrap();
    let root = tmp.path();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = thread::spawn(move || {
        discover(&listener);
        let (mut initial, _) = completion(&listener);
        delta(&mut initial, json!({"content":"Recorded."}));
        finish(initial, "stop");
        let (mut tool, _) = completion(&listener);
        delta(
            &mut tool,
            json!({"tool_calls":[{"index":0,"id":"search","type":"function",
            "function":{"name":"mcp__sheprd-thread__thread_search","arguments":json!({"query":"lantern"}).to_string()}}]}),
        );
        finish(tool, "tool_calls");
        let (mut reply, body) = completion(&listener);
        assert!(body["messages"].as_array().unwrap().iter().any(|m| {
            m["role"] == "tool"
                && m["tool_call_id"] == "search"
                && m["content"]
                    .as_str()
                    .unwrap()
                    .contains("green lantern fixture")
        }));
        delta(&mut reply, json!({"content":"Found."}));
        finish(reply, "stop");
    });
    setup(root, url);
    let mut chat = Chat::open(root, None);
    chat.prompt("green lantern fixture");
    chat.until(|t| t.status == Status::Idle);
    chat.prompt("search the thread");
    chat.until(|t| !t.permissions.is_empty());
    chat.send(chat::Command::Answer {
        permission: chat.transcript.permissions[0].id,
        option: "allow".into(),
    });
    chat.until(|t| t.status == Status::Idle);
    assert_eq!(answer(&chat.transcript), "Recorded.Found.");
    server.join().unwrap();
}

fn approve(chat: &mut Chat) {
    chat.until(|t| !t.permissions.is_empty());
    let p = &chat.transcript.permissions[0];
    assert!(p.allow_option().is_none());
    let permission = p.id;
    let kind = chat::PermissionKind::Other;
    let option = p
        .options
        .iter()
        .find(|o| o.kind == kind)
        .unwrap()
        .id
        .clone();
    chat.send(chat::Command::Answer { permission, option });
    chat.until(|t| t.permissions.iter().all(|p| p.id != permission));
}
