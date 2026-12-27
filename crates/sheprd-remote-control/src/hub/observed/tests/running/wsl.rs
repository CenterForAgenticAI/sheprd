use super::*;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::UnixListener,
};

const SESSION: &str = "12345678-1234-4123-8123-123456789abc";

/// The binding found when Herdr names this process as `agent`, without
/// arguments. Real host identity, synthetic Herdr metadata: no personal
/// daemon or agent.
async fn name_only(agent: Agent) -> crate::hub::Result<Binding> {
    let pid = std::process::id();
    let identity = local_identity(pid).unwrap();
    let name = agent.name();
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let listener = UnixListener::bind(dir.path().join("h.sock")).unwrap();
    let peer = async move {
        for method in ["pane.get", "pane.process_info"] {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = String::new();
            BufReader::new(&mut stream)
                .read_line(&mut request)
                .await
                .unwrap();
            let request: Value = serde_json::from_str(&request).unwrap();
            assert_eq!(request["method"], method);
            assert_eq!(request["params"]["pane_id"], "w1:p1");
            let result = if method == "pane.get" {
                json!({"pane": {
                    "pane_id": "w1:p1", "tab_id": "w1:t1", "agent": name,
                    "agent_session": {"agent": name, "kind": "id",
                        "source": format!("herdr:{name}"), "value": SESSION}
                }})
            } else {
                json!({"process_info": {
                    "foreground_process_group_id": identity.group,
                    "shell_pid": 1,
                    "foreground_processes": [{"pid": pid, "name": name, "cwd": "/project"}]
                }})
            };
            let answer = format!("{}\n", json!({"id": "remote", "result": result}));
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    };
    let hub = Hub::offline_in(
        crate::hub::Layout::default(),
        None,
        Some(dir.path().join("h-client.sock")),
    );
    let (found, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(hub.binding("w1:p1"), peer)
    })
    .await
    .unwrap();
    found
}

#[tokio::test]
async fn binding_accepts_herdrs_name_only_claude_and_keeps_its_birth() {
    let pid = std::process::id();
    assert_eq!(
        name_only(Agent::Claude).await.unwrap(),
        Binding {
            pane: "w1:p1".into(),
            agent: Agent::Claude,
            session: SESSION.into(),
            pid,
            started: local_identity(pid).unwrap().started,
        }
    );
}

#[tokio::test]
async fn a_name_only_codex_is_refused_for_its_missing_arguments() {
    let refused = name_only(Agent::Codex).await.unwrap_err();
    assert!(matches!(
        refused,
        crate::hub::Error::Observed(Error::Arguments(Agent::Codex))
    ));
}
