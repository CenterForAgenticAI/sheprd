use super::*;

fn process_info(processes: serde_json::Value) -> ProcessInfo {
    serde_json::from_value(serde_json::json!({
        "foreground_process_group_id": 20,
        "shell_pid": 10,
        "foreground_processes": processes,
    }))
    .unwrap()
}

fn identity(pid: u32) -> Option<ProcessIdentity> {
    Some(ProcessIdentity {
        parent: if pid == 30 { 20 } else { 10 },
        group: 20,
        started: u64::from(pid),
    })
}

#[test]
fn omitted_claude_argv_supports_observation_but_cannot_supply_conversion_flags() {
    let info = process_info(serde_json::json!([{"pid": 20, "name": "claude", "cwd": "/project"}]));
    let process = &info.foreground_processes[0];
    assert_eq!(process.name.as_deref(), Some("claude"));
    assert!(process.argv.is_empty());
    assert_eq!(agent_pid(Agent::Claude, &info, identity), Some(20));
    let args = observed_args(Agent::Claude, process).unwrap();
    assert!(super::super::super::observe::launch_agrees(
        Agent::Claude,
        args,
        "session"
    ));
    assert!(agent_processes(Agent::Claude, &info).unwrap().is_empty());
}

#[test]
fn missing_or_inexact_names_and_unknown_codex_launches_are_refused() {
    for name in [
        serde_json::Value::Null,
        serde_json::json!("node"),
        serde_json::json!("Claude"),
        serde_json::json!("/bin/claude"),
        serde_json::json!("claude-helper"),
        serde_json::json!("codex"),
    ] {
        let info = process_info(serde_json::json!([{"pid": 20, "name": name}]));
        assert_eq!(agent_pid(Agent::Claude, &info, identity), None);
        assert_eq!(agent_pid(Agent::Codex, &info, identity), None);
        assert!(observed_args(Agent::Codex, &info.foreground_processes[0]).is_none());
    }
}

#[test]
fn reported_arguments_take_precedence_over_the_process_name() {
    let info = process_info(
        serde_json::json!([{"pid": 20, "name": "claude", "argv": ["echo", "claude"]}]),
    );
    assert_eq!(agent_pid(Agent::Claude, &info, identity), None);
    assert!(observed_args(Agent::Claude, &info.foreground_processes[0]).is_none());
    let info =
        process_info(serde_json::json!([{"pid": 20, "argv": ["claude", "--model", "example"]}]));
    assert_eq!(agent_pid(Agent::Claude, &info, identity), Some(20));
    assert_eq!(
        observed_args(Agent::Claude, &info.foreground_processes[0]).unwrap(),
        ["--model", "example"]
    );
}

#[test]
fn name_fallback_still_requires_a_live_identity_in_the_foreground_group() {
    let info = process_info(serde_json::json!([{"pid": 20, "name": "claude"}]));
    assert_eq!(agent_pid(Agent::Claude, &info, |_| None), None);
    assert_eq!(
        agent_pid(Agent::Claude, &info, |pid| {
            Some(ProcessIdentity {
                group: 99,
                ..identity(pid).unwrap()
            })
        }),
        None
    );
}

#[test]
fn a_known_launcher_ancestor_can_wrap_the_name_only_native_child() {
    let info = process_info(serde_json::json!([
        {"pid": 20, "argv": ["node", "/bin/claude"]},
        {"pid": 30, "name": "claude"}
    ]));
    assert_eq!(agent_pid(Agent::Claude, &info, identity), Some(30));
    assert_eq!(
        agent_pid(Agent::Claude, &info, |pid| {
            Some(ProcessIdentity {
                parent: 10,
                ..identity(pid).unwrap()
            })
        }),
        None
    );
    assert_eq!(
        agent_pid(Agent::Claude, &info, |pid| {
            Some(ProcessIdentity {
                started: if pid == 20 { 100 } else { 30 },
                ..identity(pid).unwrap()
            })
        }),
        None
    );
}

#[test]
fn ambiguous_and_excessive_name_only_candidates_are_refused() {
    let info = process_info(serde_json::json!([
        {"pid": 20, "name": "claude"}, {"pid": 30, "name": "claude"}
    ]));
    assert_eq!(agent_pid(Agent::Claude, &info, identity), None);
    let mut info = info;
    info.foreground_processes = (0..=MAX_MATCHING_PROCESSES)
        .map(|_| info.foreground_processes[0].clone())
        .collect();
    assert!(observed_processes(Agent::Claude, &info).is_none());
}

#[test]
fn the_npm_binary_name_is_the_agent_with_or_without_arguments() {
    let info = process_info(serde_json::json!([{"pid": 20, "name": "claude.exe"}]));
    assert_eq!(agent_pid(Agent::Claude, &info, identity), Some(20));
    let info = process_info(serde_json::json!([
        {"pid": 20, "argv": ["node", "/bin/claude"]},
        {"pid": 30, "argv": ["/opt/claude-code/bin/claude.exe", "--model", "example"]}
    ]));
    assert_eq!(agent_pid(Agent::Claude, &info, identity), Some(30));
    assert_eq!(
        agent_args(Agent::Claude, &info.foreground_processes[1].argv).unwrap(),
        ["--model", "example"]
    );
    for name in ["claude.exe.exe", "claude.js", "claude-helper.exe", ".exe"] {
        let info = process_info(serde_json::json!([{"pid": 20, "name": name}]));
        assert_eq!(agent_pid(Agent::Claude, &info, identity), None, "{name}");
    }
}

#[test]
fn arguments_are_withheld_only_when_the_agent_is_named_without_them() {
    for (process, withheld) in [
        (serde_json::json!({"pid": 20, "name": "codex"}), true),
        (serde_json::json!({"pid": 20, "name": "claude"}), false),
        (serde_json::json!({"pid": 20}), false),
        (
            serde_json::json!({"pid": 20, "name": "codex", "argv": ["codex"]}),
            false,
        ),
    ] {
        let info = process_info(serde_json::json!([process]));
        assert_eq!(arguments_withheld(Agent::Codex, &info), withheld);
    }
}
