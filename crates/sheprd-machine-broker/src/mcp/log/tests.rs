#![allow(clippy::unwrap_used)]

use crate::{
    BrokerEngine, HttpMcpConfig, KeyScope, TokenStore,
    mcp::{
        BrokerMcpHandler, InProcessTransport, LogHandler,
        http::{serve_http, serve_log},
        tests::{MockBackend, send_http},
    },
};
use serde_json::{Value, json};
use sheprd_machine_broker_client::protocol::{
    AgentLog, LogQuery, Owner, OwnerKind, Reply, Request,
};
use sheprd_mcp::{Call, Handler, ToolResult};
use std::{net::SocketAddr, sync::Arc};
use tempfile::TempDir;

struct Broker {
    engine: Arc<BrokerEngine<MockBackend>>,
    tokens: Arc<TokenStore>,
    _dir: TempDir,
}

fn broker() -> Broker {
    let dir = crate::test_dir::private_dir();
    let tokens = Arc::new(TokenStore::new(dir.path().join("tokens.json")));
    let engine = Arc::new(BrokerEngine::new(MockBackend::new(2)));
    engine.keep_agent_log(dir.path(), Arc::clone(&tokens));
    Broker {
        engine,
        tokens,
        _dir: dir,
    }
}

impl Broker {
    fn transport(&self) -> InProcessTransport<MockBackend> {
        InProcessTransport::new(Arc::clone(&self.engine))
    }

    fn log(&self) -> AgentLog {
        let query = LogQuery::default();
        match self.engine.handle(Request::LogRead { query }).unwrap() {
            Reply::AgentLog { log } => log,
            other => panic!("{other:?}"),
        }
    }
}

fn owner(id: &str) -> Owner {
    Owner::new(id, "MCP Client", OwnerKind::Agent).unwrap()
}

fn call(handler: &mut impl Handler, name: &str, args: Value) -> ToolResult {
    let Value::Object(arguments) = args else {
        panic!("arguments are an object");
    };
    handler
        .call(Call {
            name: name.into(),
            arguments,
            client: None,
        })
        .unwrap()
}

#[test]
fn an_agent_logs_a_command_and_how_it_went() {
    let broker = broker();
    let mut handler = LogHandler::new(broker.transport(), owner("a"), None);
    let names: Vec<String> = handler
        .tools()
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    assert_eq!(names, ["log_finish", "log_write"]);

    let incomplete = json!({"level":"destructive","message":"Clean up","command":"rm -rf target"});
    assert!(call(&mut handler, "log_write", incomplete.clone()).is_error);
    let mut complete = incomplete;
    complete["host"] = "db-01".into();
    complete["project"] = "infra".into();
    assert!(!call(&mut handler, "log_write", complete).is_error);
    let id = broker.log().entries[0].id;
    let result = json!({"id": id, "ok": false, "exit_code": 1, "message": "Denied"});

    // Beside the machine tools, as another agent.
    let mut other = BrokerMcpHandler::new(broker.transport(), owner("b"), false, None);
    assert!(call(&mut other, "log_finish", result.clone()).is_error);
    assert!(!call(&mut handler, "log_finish", result).is_error);
    let note = json!({"level":"info","message":"Starting"});
    assert!(!call(&mut other, "log_write", note).is_error);

    let log = broker.log();
    assert_eq!(log.entries.len(), 2);
    let entry = &log.entries[1];
    assert_eq!(entry.owner.context.as_ref().unwrap().project, "infra");
    assert_eq!(entry.result.as_ref().unwrap().exit_code, Some(1));
}

#[test]
fn a_log_session_controls_no_machine() {
    let broker = broker();
    let mut handler = LogHandler::new(broker.transport(), owner("a"), None);
    for name in ["vm_list", "vm_claim", "vm_exec", "vm_audit"] {
        let call = Call {
            name: name.into(),
            arguments: Default::default(),
            client: None,
        };
        assert!(handler.call(call).is_err(), "{name}");
    }
}

fn post(addr: SocketAddr, key: &str, session: Option<&str>, body: &Value) -> (u16, Value, String) {
    let body = body.to_string();
    let session = session.map_or(String::new(), |id| format!("Mcp-Session-Id: {id}\r\n"));
    let request = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:20001\r\nAuthorization: Bearer {key}\r\n{session}Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let (status, headers, body) = send_http(addr, &request);
    let session = headers
        .into_iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("mcp-session-id"))
        .map_or(String::new(), |(_, id)| id);
    (
        status,
        serde_json::from_str(&body).unwrap_or(Value::Null),
        session,
    )
}

#[test]
fn a_log_key_opens_the_log_and_a_machine_key_does_not() {
    let broker = broker();
    let (summary, log_key) = broker.tokens.create_for_log("framework").unwrap();
    assert_eq!(summary.scope, KeyScope::Log);
    let (_, machine_key) = broker.tokens.create("Claude", OwnerKind::Agent).unwrap();
    let serve = HttpMcpConfig::loopback(0);
    let machines = serve_http(
        serve.clone(),
        Arc::clone(&broker.engine),
        Arc::clone(&broker.tokens),
    )
    .unwrap();
    let log = serve_log(
        serve,
        Arc::clone(&broker.engine),
        Arc::clone(&broker.tokens),
    )
    .unwrap();
    let hello = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-06-18","capabilities":{},
        "clientInfo":{"name":"claude-code","version":"1"}}});
    assert_eq!(post(machines.addr(), &log_key, None, &hello).0, 401);
    assert_eq!(post(log.addr(), &machine_key, None, &hello).0, 401);

    let (status, _, session) = post(log.addr(), &log_key, None, &hello);
    assert_eq!(status, 200);
    let ready = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    post(log.addr(), &log_key, Some(&session), &ready);
    let write = json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
        "name":"log_write","arguments":{"level":"change","message":"Restart it",
        "command":"systemctl restart relay","host":"relay-eu"}}});
    let (status, reply, _) = post(log.addr(), &log_key, Some(&session), &write);
    assert_eq!(status, 200, "{reply}");
    let entry = broker.log().entries.remove(0);
    assert_eq!(entry.owner.label, "claude-code");
    // From the key, whatever the agent says.
    assert_eq!(entry.sent_from.as_deref(), Some("framework"));

    broker.tokens.revoke_for_log("framework").unwrap();
    assert_eq!(post(log.addr(), &log_key, Some(&session), &write).0, 401);
}

#[test]
fn an_older_store_file_cannot_widen_a_log_key() {
    let broker = broker();
    let (_, key) = broker.tokens.create_for_log("framework").unwrap();
    // As a broker that does not know the field would write it back.
    let path = broker.tokens.path();
    let mut store: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    store["tokens"][0].as_object_mut().unwrap().remove("scope");
    std::fs::write(path, store.to_string()).unwrap();
    let found = broker.tokens.verify(&key).unwrap().unwrap();
    assert_eq!(found.scope, KeyScope::Log);
}

#[test]
fn only_a_person_lets_another_computer_in() {
    let broker = broker();
    let connect = |owner: Owner| Request::LogConnect {
        owner,
        host: "db-01".into(),
    };
    assert!(broker.engine.handle(connect(owner("a"))).is_err());
    let Reply::LogComputers { computers } = broker.engine.handle(Request::LogComputers).unwrap()
    else {
        panic!("expected computers");
    };
    assert!(computers.is_empty());
}
