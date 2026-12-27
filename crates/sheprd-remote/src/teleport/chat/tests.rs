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
        "a prompt",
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
            "/ab"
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
    let launch = launch(&["sheprd-acp", "gemini", "--", "--unknown", "x"]).unwrap();
    let chat = Chat::new(EndpointId::random(), launch, &live);
    assert!(!chat.carries());
    // Nor do arguments nobody reviewed.
    assert_eq!(chat.argv("/p".into(), false, "/a", "/b"), ["/p", "gemini"]);
}
