use super::*;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::UnixListener,
};

/// Real host identity, synthetic Herdr metadata: no personal daemon or agent.
#[tokio::test]
async fn binding_accepts_herdrs_name_only_claude_and_keeps_its_birth() {
    let pid = std::process::id();
    let identity = local_identity(pid).unwrap();
    let session = "12345678-1234-4123-8123-123456789abc";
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
                    "pane_id": "w1:p1", "tab_id": "w1:t1", "agent": "claude",
                    "agent_session": {"agent": "claude", "kind": "id",
                        "source": "herdr:claude", "value": session}
                }})
            } else {
                json!({"process_info": {
                    "foreground_process_group_id": identity.group,
                    "shell_pid": 1,
                    "foreground_processes": [{"pid": pid, "name": "claude", "cwd": "/project"}]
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
    let found = found.unwrap();
    assert_eq!(
        found,
        Binding {
            pane: "w1:p1".into(),
            agent: Agent::Claude,
            session: session.into(),
            pid,
            started: identity.started,
        }
    );
}
