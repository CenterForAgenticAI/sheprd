use super::*;

fn launch(words: &[&str]) -> Option<Launch> {
    Launch::read(
        &words
            .iter()
            .map(|&word| word.to_owned())
            .collect::<Vec<_>>(),
    )
}

#[test]
fn a_chat_is_read_from_its_command_line() {
    let plain = launch(&["/apps/sheprd-acp", "claude"]).unwrap();
    assert_eq!((plain.agent, plain.adapter), (Agent::Claude, false));
    assert!(plain.args.is_empty());

    let resumed = launch(&[
        "sheprd-acp",
        "--resume",
        "s",
        "--brief-from",
        "codex",
        "--acp",
        "claude",
        "--",
        "--model",
        "opus",
    ])
    .unwrap();
    assert_eq!((resumed.agent, resumed.adapter), (Agent::Claude, true));
    assert_eq!(resumed.args, ["--model", "opus"]);

    let server = r#"{"name":"bot","command":"/apps/x","args":[],"env":[]}"#;
    let tools = launch(&["sheprd-acp", "--mcp-server", server, "codex"]).unwrap();
    assert_eq!(
        (tools.agent, tools.tools),
        (Agent::Codex, vec!["bot".to_owned()])
    );

    for other in [
        &["claude"][..],
        &["sheprd-acp"],
        &["sheprd-acp", "t3", "codex"],
        &["sheprd-acp", "observe", "codex", "s", "1", "2"],
        &["sheprd-acp", "--", "my-agent", "claude"],
    ] {
        assert_eq!(launch(other), None, "{other:?}");
    }
}

#[test]
fn arguments_follow_the_checkout_and_stay_with_their_agent() {
    let live = |agent| Live {
        agent: Some(agent),
        idle: true,
        last: None,
        session: Some("s".into()),
        thread: Some(ThreadId::random()),
    };
    let words = [
        "sheprd-acp",
        "claude",
        "--",
        "--add-dir=/a/docs",
        "--settings",
        "/a/x",
        "--mcp-config",
        "/ab",
        "--model",
        "opus",
        "--unknown-flag",
        "its value",
    ];
    let chat = |agent| Chat::new(EndpointId::random(), launch(&words).unwrap(), &live(agent));

    let same = chat(Agent::Claude);
    let argv = same.argv("/p".into(), true, "/a", "/b");
    let thread = same.thread.unwrap().to_string();
    assert_eq!(
        argv,
        [
            "/p",
            "--resume",
            "s",
            "--thread",
            &thread,
            "claude",
            "--",
            "--add-dir=/b/docs",
            "--settings",
            "/b/x",
            "--mcp-config",
            "/ab",
            "--model",
            "opus",
            "--unknown-flag",
            "its value"
        ]
    );

    // The chat switched agents: those arguments were the first one's.
    let switched = chat(Agent::Codex);
    assert_eq!(
        switched.argv("/p".into(), false, "/a", "/b"),
        ["/p", "codex"]
    );
}

#[test]
fn an_agent_whose_storage_is_unknown_does_not_carry() {
    let live = Live {
        agent: Some(Agent::Gemini),
        idle: true,
        last: None,
        session: Some("s".into()),
        thread: Some(ThreadId::random()),
    };
    let launch = launch(&["sheprd-acp", "gemini", "--", "--sandbox", "strict"]).unwrap();
    let chat = Chat::new(EndpointId::random(), launch, &live);
    assert!(!chat.carries());
    assert_eq!(chat.arguments(), ["--sandbox", "strict"]);
    assert_eq!(
        chat.argv("/p".into(), false, "/a", "/b"),
        ["/p", "gemini", "--", "--sandbox", "strict"]
    );
}

#[test]
fn arguments_that_cannot_be_read_exactly_are_refused() {
    let place = Place {
        endpoint_id: "local".into(),
        label: "Mac".into(),
        host: Host::new(&sheprd_client::ConnectTarget::Local).unwrap(),
    };
    let argv = ["sheprd-acp", "claude", "--", "--disallowedTools", "Bash"].map(str::to_owned);
    let endpoint = EndpointId::random().as_str().to_owned();
    assert!(matches!(
        read(&place, Some(&endpoint), &argv, true, &AtomicBool::new(false)),
        Err(Error::ArgumentsJoined { program, host }) if program == "claude" && host == "Mac"
    ));
}

/// The destination's `sheprd-acp` runs a Pi chat with any pi build.
#[test]
fn a_pi_chat_moves_where_any_pi_build_is_installed() {
    use crate::teleport::{
        job::plan::{Action, plan_action},
        launch::Work,
    };
    let action = |agent: Agent, installed: &str| {
        let launch = launch(&["sheprd-acp", agent.name()]).unwrap();
        let live = Live {
            agent: Some(agent),
            idle: true,
            last: None,
            session: Some("s".into()),
            thread: Some(ThreadId::random()),
        };
        let chat = Chat::new(EndpointId::random(), launch, &live);
        plan_action(
            &Work::Chat(Box::new(chat)),
            &[installed.to_owned()],
            String::new,
        )
    };
    for build in PiProgram::ALL {
        assert_eq!(
            action(Agent::Pi, build.name()),
            Action::ResumeChat(Agent::Pi)
        );
    }
    assert_eq!(
        action(Agent::Pi, "claude"),
        Action::Missing("pi".to_owned())
    );
    assert_eq!(
        action(Agent::Codex, "pi-bolt"),
        Action::Missing("codex".to_owned())
    );
}

/// `--acp` runs an adapter, which starts the stock pi: neither another
/// build nor the agent alone is enough.
#[test]
fn an_adapter_chat_needs_its_agent_and_its_adapter() {
    use crate::teleport::{
        job::plan::{Action, plan_action, probe_programs},
        launch::Work,
    };
    let work = |agent: Agent| {
        let launch = launch(&["sheprd-acp", "--acp", agent.name()]).unwrap();
        let live = Live {
            agent: Some(agent),
            idle: true,
            last: None,
            session: Some("s".into()),
            thread: Some(ThreadId::random()),
        };
        Work::Chat(Box::new(Chat::new(EndpointId::random(), launch, &live)))
    };
    let action = |agent: Agent, installed: &[&str]| {
        let installed: Vec<String> = installed.iter().map(|&name| name.to_owned()).collect();
        plan_action(&work(agent), &installed, String::new)
    };
    let missing = |program: &str| Action::Missing(program.to_owned());
    assert_eq!(action(Agent::Pi, &["pi-bolt", "pi-acp"]), missing("pi"));
    assert_eq!(action(Agent::Pi, &["pi"]), missing("pi-acp"));
    for adapter in ["pi-acp", "npx"] {
        assert_eq!(
            action(Agent::Pi, &["pi", adapter]),
            Action::ResumeChat(Agent::Pi)
        );
    }
    assert_eq!(
        action(Agent::Claude, &["claude"]),
        missing("claude-agent-acp")
    );
    // Everything the check asks about is looked for.
    let pi = work(Agent::Pi);
    let probed = probe_programs([&pi]);
    for program in ["pi", "pi-acp", "npx"] {
        assert!(probed.contains(&program), "{program}");
    }
}
