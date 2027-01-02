use super::*;
use control::{ChatCommand, ControlCommand, Invocation, LinkSelector, Switch};

#[test]
fn chat_link_takes_a_pane_or_a_thread() {
    let thread = sheprd_chat_protocol::thread::ThreadId::random();
    let id = thread.to_string();
    assert_eq!(
        command(&["chat", "link"]),
        ControlCommand::Chat(ChatCommand::Link(LinkSelector::Current))
    );
    assert_eq!(
        command(&["chat", "link", "--thread", &id]),
        ControlCommand::Chat(ChatCommand::Link(LinkSelector::Thread(thread)))
    );
    assert_eq!(
        command(&["chat", "link", "--pane", "core:t1"]),
        ControlCommand::Chat(ChatCommand::Link(LinkSelector::Pane("core:t1".into())))
    );
    assert!(parse(&["chat", "link", "--thread", "t1"]).is_err());
    assert!(parse(&["chat", "link", "--thread", &id, "--pane", "p"]).is_err());
}

#[test]
fn inbox_failover_requests_one_named_agent() {
    use sheprd_chat_protocol::{Agent, inbox::Action};
    assert!(matches!(
        command(&["chat", "inbox", "failover", "claude", "--pane", "p"]),
        ControlCommand::Chat(ChatCommand::Inbox {
            action: Some(Action::RequestFailover(Agent::Claude)),
            pane: Some(pane),
            until_ms: None,
        }) if pane == "p"
    ));
    assert!(parse(&["chat", "inbox", "failover"]).is_err());
    assert!(parse(&["chat", "inbox", "failover", "other"]).is_err());
    assert!(parse(&["chat", "inbox", "failover", "claude", "--until-ms", "1"]).is_err());
    assert!(parse(&["chat", "inbox", "failover", "claude", "--yes"]).is_err());
}

#[test]
fn inbox_cannot_authorize_a_background_turn() {
    assert!(parse(&["chat", "inbox", "resume"]).is_err());
    assert!(parse(&["chat", "inbox", "snooze"]).is_err());
    assert!(matches!(
        command(&[
            "chat",
            "inbox",
            "snooze",
            "--until-ms",
            "123",
            "--pane",
            "p"
        ]),
        ControlCommand::Chat(ChatCommand::Inbox {
            until_ms: Some(123),
            ..
        })
    ));
}

fn parse(args: &[&str]) -> Result<Invocation, CliError> {
    LaunchOptions::parse(args.iter().copied()).map(|options| match options.mode {
        LaunchMode::Control(invocation) => invocation,
        mode => panic!("{args:?} parsed as {mode:?}"),
    })
}

fn command(args: &[&str]) -> ControlCommand {
    parse(args).unwrap().command
}

#[test]
fn chat_lists_by_default() {
    assert_eq!(
        command(&["chat"]),
        ControlCommand::Chat(ChatCommand::Status)
    );
    assert_eq!(
        command(&["chat", "status"]),
        ControlCommand::Chat(ChatCommand::Status)
    );
    let json = parse(&["chat", "--json", "--window", "7"]).unwrap();
    assert!(json.json);
    assert_eq!(json.window, Some(7));
}

#[test]
fn chat_shows_or_hides_a_pane() {
    for (verb, switch) in [
        ("show", Switch::On),
        ("hide", Switch::Off),
        ("toggle", Switch::Toggle),
    ] {
        assert_eq!(
            command(&["chat", verb]),
            ControlCommand::Chat(ChatCommand::View { switch, pane: None })
        );
    }
    assert_eq!(
        command(&["chat", "hide", "--pane", "w1:p2"]),
        ControlCommand::Chat(ChatCommand::View {
            switch: Switch::Off,
            pane: Some("w1:p2".into())
        })
    );
}

#[test]
fn chat_refuses_what_it_does_not_know() {
    assert!(parse(&["chat", "prompt", "hello"]).is_err());
    assert!(parse(&["chat", "show", "extra"]).is_err());
    assert!(matches!(
        command(&["chat", "--help"]),
        ControlCommand::Help(Some("chat"))
    ));
}

#[test]
fn chat_fork_takes_one_prompt_entry() {
    assert_eq!(
        command(&["chat", "fork", "42", "--pane", "core:t7"]),
        ControlCommand::Chat(ChatCommand::Fork {
            pane: Some("core:t7".into()),
            entry: 42
        })
    );
    assert!(parse(&["chat", "fork"]).is_err());
    assert!(parse(&["chat", "fork", "abc"]).is_err());
    assert!(parse(&["chat", "fork", "1", "2"]).is_err());
}

#[test]
fn chat_resume_lists_or_continues_a_session() {
    let resume = |pane: Option<&str>, cwd: Option<&str>, session: Option<&str>, all: bool| {
        ControlCommand::Chat(ChatCommand::Resume {
            pane: pane.map(Into::into),
            cwd: cwd.map(Into::into),
            session: session.map(Into::into),
            search: None,
            all,
            closed: false,
        })
    };
    assert_eq!(
        command(&["chat", "resume"]),
        resume(None, None, None, false)
    );
    assert_eq!(
        command(&["chat", "resume", "--cwd", "/code/app", "--pane", "w1:p2"]),
        resume(Some("w1:p2"), Some("/code/app"), None, false)
    );
    assert_eq!(
        command(&["chat", "resume", "--all"]),
        resume(None, None, None, true)
    );
    assert_eq!(
        command(&["chat", "resume", "abc-1", "--pane", "core:t7"]),
        resume(Some("core:t7"), None, Some("abc-1"), false)
    );
    assert!(
        matches!(command(&["chat","resume","--all","--search","closed chat"]),
        ControlCommand::Chat(ChatCommand::Resume {search: Some(text), all: true, ..}) if text == "closed chat")
    );
    assert!(parse(&["chat", "resume", "--search", "word", "abc-1"]).is_err());
    assert!(matches!(
        command(&["chat", "resume", "--closed", "--all", "--search", "fix"]),
        ControlCommand::Chat(ChatCommand::Resume {
            closed: true,
            all: true,
            search: Some(_),
            ..
        })
    ));
    assert!(parse(&["chat", "resume", "--closed", "abc-1"]).is_err());
    assert!(parse(&["chat", "resume", "--all", "abc-1"]).is_err());
    assert!(parse(&["chat", "resume", "--all", "--cwd", "/code"]).is_err());
    assert!(parse(&["chat", "resume", "abc-1", "abc-2"]).is_err());
}

#[test]
fn chat_convert_takes_an_optional_pane() {
    assert_eq!(
        command(&["chat", "convert"]),
        ControlCommand::Chat(ChatCommand::Convert { pane: None })
    );
    assert_eq!(
        command(&["chat", "convert", "--pane", "w1:p2"]),
        ControlCommand::Chat(ChatCommand::Convert {
            pane: Some("w1:p2".into())
        })
    );
    assert!(parse(&["chat", "convert", "claude"]).is_err());
}

#[test]
fn chat_new_names_a_built_in_agent() {
    for agent in sheprd_chat_protocol::Agent::ALL {
        assert_eq!(
            command(&["chat", "new", agent.name()]),
            ControlCommand::Chat(ChatCommand::New {
                model: None,
                no_push: false,
                agent: Some(*agent),
                pane: None,
                brief: None,
            })
        );
    }
    assert_eq!(
        command(&["chat", "new", "--pane", "w1:p2", "codex"]),
        ControlCommand::Chat(ChatCommand::New {
            model: None,
            no_push: false,
            agent: Some(sheprd_chat_protocol::Agent::Codex),
            pane: Some("w1:p2".into()),
            brief: None,
        })
    );
    assert!(matches!(
        parse(&["chat", "new", "cursor"]),
        Err(CliError::InvalidValue("AGENT"))
    ));
    // No agent: the caller's chat's own, with its settings.
    assert_eq!(
        command(&["chat", "new", "--pane", "w1:p2"]),
        ControlCommand::Chat(ChatCommand::New {
            model: None,
            no_push: false,
            agent: None,
            pane: Some("w1:p2".into()),
            brief: None,
        })
    );
    assert!(parse(&["chat", "new", "claude", "codex"]).is_err());
}

#[test]
fn chat_favorite_toggles_unless_told() {
    assert_eq!(
        command(&["chat", "favorite"]),
        ControlCommand::Chat(ChatCommand::Favorite {
            switch: Switch::Toggle,
            pane: None
        })
    );
    for (word, switch) in [
        ("on", Switch::On),
        ("off", Switch::Off),
        ("toggle", Switch::Toggle),
    ] {
        assert_eq!(
            command(&["chat", "favorite", word, "--pane", "w1:p2"]),
            ControlCommand::Chat(ChatCommand::Favorite {
                switch,
                pane: Some("w1:p2".into())
            })
        );
    }
    assert_eq!(
        command(&["chat", "favorite", "--pane", "core:t7", "off"]),
        ControlCommand::Chat(ChatCommand::Favorite {
            switch: Switch::Off,
            pane: Some("core:t7".into())
        })
    );
    assert!(parse(&["chat", "favorite", "maybe"]).is_err());
    assert!(parse(&["chat", "favorite", "on", "extra"]).is_err());
}

#[test]
fn chat_voice_toggles_unless_told() {
    assert_eq!(
        command(&["chat", "voice"]),
        ControlCommand::Chat(ChatCommand::Voice {
            switch: Switch::Toggle,
            pane: None
        })
    );
    assert_eq!(
        command(&["chat", "voice", "on", "--pane", "w1:p2"]),
        ControlCommand::Chat(ChatCommand::Voice {
            switch: Switch::On,
            pane: Some("w1:p2".into())
        })
    );
    assert_eq!(
        command(&["chat", "voice", "--pane", "core:t7", "off"]),
        ControlCommand::Chat(ChatCommand::Voice {
            switch: Switch::Off,
            pane: Some("core:t7".into())
        })
    );
    assert!(parse(&["chat", "voice", "loud"]).is_err());
}

#[test]
fn palette_commands_target_the_callers_chat_or_a_pane() {
    assert_eq!(
        command(&["chat", "commands"]),
        ControlCommand::Chat(ChatCommand::Commands { pane: None })
    );
    assert_eq!(
        command(&["chat", "commands", "--pane", "core:t7"]),
        ControlCommand::Chat(ChatCommand::Commands {
            pane: Some("core:t7".into())
        })
    );
}

#[test]
fn suggestions_list_one_chats_prompts() {
    let invocation = parse(&[
        "chat",
        "suggestions",
        "--pane",
        "core:t7",
        "--json",
        "--window",
        "3",
    ])
    .unwrap();
    assert_eq!(
        invocation.command,
        ControlCommand::Chat(ChatCommand::Suggestions {
            pane: Some("core:t7".into())
        })
    );
    assert!(invocation.json);
    assert_eq!(invocation.window, Some(3));
    assert_eq!(
        command(&["chat", "suggestions"]),
        ControlCommand::Chat(ChatCommand::Suggestions { pane: None })
    );
    assert!(parse(&["chat", "suggestions", "send"]).is_err());
}

#[test]
fn chat_push_is_explicit_and_targeted() {
    use sheprd_chat_protocol::inbox::Action;
    for (value, action) in [("off", Action::MutePush), ("on", Action::UnmutePush)] {
        assert_eq!(
            command(&["chat", "push", value, "--pane", "core:t7"]),
            ControlCommand::Chat(ChatCommand::Inbox {
                pane: Some("core:t7".into()),
                action: Some(action),
                until_ms: None
            })
        );
    }
    assert!(matches!(
        command(&["chat", "push"]),
        ControlCommand::Chat(ChatCommand::Inbox { action: None, .. })
    ));
    assert!(parse(&["chat", "push", "toggle"]).is_err());
}

#[test]
fn chat_auto_parses_like_the_other_switches() {
    assert_eq!(
        command(&["chat", "auto"]),
        ControlCommand::Chat(ChatCommand::Auto {
            switch: Switch::Toggle,
            pane: None
        })
    );
    assert_eq!(
        command(&["chat", "auto", "off", "--pane", "w1:p2"]),
        ControlCommand::Chat(ChatCommand::Auto {
            switch: Switch::Off,
            pane: Some("w1:p2".into())
        })
    );
    assert!(parse(&["chat", "auto", "maybe"]).is_err());
}

#[test]
fn a_role_is_listed_or_switched_for_one_chat() {
    let role = |pane: Option<&str>, role: Option<&str>| {
        ControlCommand::Chat(ChatCommand::Role {
            pane: pane.map(str::to_owned),
            role: role.map(str::to_owned),
        })
    };
    assert_eq!(command(&["chat", "role"]), role(None, None));
    assert_eq!(
        command(&["chat", "role", "security-auditor", "--pane", "core:t7"]),
        role(Some("core:t7"), Some("security-auditor"))
    );
    assert_eq!(command(&["chat", "role", "none"]), role(None, Some("none")));
}

#[test]
fn chat_timer_reads_or_takes_a_time() {
    assert_eq!(
        command(&["chat", "timer"]),
        ControlCommand::Chat(ChatCommand::Timer {
            seconds: None,
            pane: None
        })
    );
    assert_eq!(
        command(&["chat", "timer", "1h30m", "--pane", "w1:p2"]),
        ControlCommand::Chat(ChatCommand::Timer {
            seconds: Some(5400),
            pane: Some("w1:p2".into())
        })
    );
    // Only the person lifts a limit, in the chat itself.
    for bad in ["off", "60", "8d", "5s"] {
        assert!(parse(&["chat", "timer", bad]).is_err(), "{bad}");
    }
}
