//! What Settings reads about a server's tools, and how it reaches it.
use super::*;
use serde_json::json;

fn named(name: &str, item: serde_json::Value) -> ToolDetail {
    ToolDetail::new(name, &item)
}

#[test]
fn tools_split_by_the_access_their_server_declares() {
    let reads = named("list", json!({"annotations":{"readOnlyHint":true}}));
    let writes = named("save", json!({"annotations":{"readOnlyHint":false}}));
    let deletes = named("drop", json!({"annotations":{"destructiveHint":true}}));
    let silent = named("other", json!({"description":"Does a thing"}));
    assert_eq!(deletes.read_only, Some(false));
    assert!(by_access(&[]).is_none());
    assert!(by_access(std::slice::from_ref(&silent)).is_none());
    // Once a server marks some tools, one it leaves out may write.
    let tools = [reads.clone(), writes, silent, deletes];
    let (read, write) = by_access(&tools).unwrap();
    assert_eq!(read, [&reads]);
    assert_eq!(write.len(), 3);
}

#[test]
fn a_very_long_description_is_cut_between_characters() {
    let tool = named("long", json!({"description":"é".repeat(5000)}));
    assert_eq!(tool.description.chars().count(), 2001);
    assert!(tool.description.ends_with('…'));
}

#[cfg(unix)]
fn server() -> Record {
    let script = r#"
 read -r init
 echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18"}}'
 read -r notification
 read -r list
 echo '{"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"search","description":"Finds things","inputSchema":{},"annotations":{"readOnlyHint":true}}]}}'
 read -r wait
 "#;
    Record::new(Server {
        name: "a".into(),
        enabled: true,
        command: Some("/bin/sh".into()),
        args: vec!["-c".into(), script.into()],
        ..Server::default()
    })
}

#[cfg(unix)]
#[test]
fn a_running_gateway_describes_the_tools_it_connected_to() {
    let root = tempfile::tempdir().unwrap();
    let cfg = Config::at(root.path().join("s"));
    let record = cfg.put(None, server()).unwrap();
    listen(cfg.clone()).unwrap();
    assert!(tools(&cfg).unwrap().is_empty());
    let found = probe(&cfg, &record).unwrap();
    assert_eq!(found.count, 1);
    assert_eq!(found.tools[0].description, "Finds things");
    assert_eq!(tools(&cfg).unwrap()[&record.id], found.tools);
    // A changed server no longer vouches for the old list.
    let mut next = record.clone();
    next.server.enabled = false;
    cfg.put(Some(&record), next).unwrap();
    assert!(tools(&cfg).unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn an_older_gateway_still_answers_with_a_count() {
    use std::io::{BufRead, BufReader, Write};
    let root = tempfile::tempdir().unwrap();
    let cfg = Config::at(root.path().join("s"));
    let record = cfg.put(None, server()).unwrap();
    let runtime = cfg.directory.join("mcp-runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let listener = std::os::unix::net::UnixListener::bind(runtime.join("gateway.sock")).unwrap();
    let old = std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(stream.try_clone().unwrap())
                .read_line(&mut line)
                .unwrap();
            if line.contains("Probe") {
                stream.write_all(b"7\n").unwrap();
            }
        }
    });
    let found = probe(&cfg, &record).unwrap();
    assert_eq!((found.count, found.tools.len()), (7, 0));
    old.join().unwrap();
}
