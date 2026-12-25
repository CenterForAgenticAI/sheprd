use super::*;

#[test]
fn a_name_only_agent_is_not_stopped_without_the_flags_to_continue_it() {
    let info: ProcessInfo = serde_json::from_value(serde_json::json!({
        "foreground_process_group_id": 20,
        "shell_pid": 10,
        "foreground_processes": [{"pid": 20, "name": "claude", "cwd": "/project"}],
    }))
    .unwrap();
    assert!(matches!(
        resume(
            &pane(serde_json::json!({})),
            &info,
            Agent::Claude,
            |_| panic!("must refuse before reading a fallback session")
        ),
        Err(Error::NoArguments(Agent::Claude))
    ));
}
