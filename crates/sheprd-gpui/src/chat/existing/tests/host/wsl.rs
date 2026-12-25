use super::*;

#[test]
fn name_only_claude_discovery_preserves_the_snapshot_session_fence() {
    for changed in [false, true] {
        let (temp, host) = fixture(changed, false);
        for file in ["before.json", "after.json"] {
            let path = temp.path().join(file);
            let mut snapshot: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            let pane = &mut snapshot["result"]["snapshot"]["panes"][0];
            pane["agent"] = serde_json::json!("claude");
            pane["agent_session"]["agent"] = serde_json::json!("claude");
            pane["agent_session"]["source"] = serde_json::json!("herdr:claude");
            fs::write(path, snapshot.to_string()).unwrap();
        }
        let path = temp.path().join("process.json");
        let mut info: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let process = &mut info["result"]["process_info"]["foreground_processes"][0];
        process.as_object_mut().unwrap().remove("argv");
        process["name"] = serde_json::json!("claude");
        fs::write(path, info.to_string()).unwrap();
        let found =
            inspect_host(&host, &scope(), &["w1:p1".into()], &AtomicBool::new(false)).unwrap();
        if changed {
            assert!(found.is_empty());
        } else {
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].agent, Agent::Claude);
            assert_eq!(found[0].pid, std::process::id());
            assert_eq!(found[0].session_id, binding().session_id);
            assert!(found[0].started_ticks > 0);
        }
    }
}
