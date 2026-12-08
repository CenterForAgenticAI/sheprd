use super::*;
use control::{ChatCommand, ControlCommand, Invocation};
use sheprd_chat_protocol::Agent;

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
fn chat_switch_parses_listing_agent_model_and_pane() {
    assert_eq!(
        command(&["chat", "switch"]),
        ControlCommand::Chat(ChatCommand::Switch {
            agent: None,
            model: None,
            pane: None,
        })
    );
    assert_eq!(
        command(&["chat", "switch", "claude"]),
        ControlCommand::Chat(ChatCommand::Switch {
            agent: Some(Agent::Claude),
            model: None,
            pane: None,
        })
    );
    assert_eq!(
        command(&[
            "chat", "switch", "Claude", "--model", "opus", "--pane", "w1:p2"
        ]),
        ControlCommand::Chat(ChatCommand::Switch {
            agent: Some(Agent::Claude),
            model: Some("opus".into()),
            pane: Some("w1:p2".into()),
        })
    );
    assert_eq!(
        command(&["chat", "switch", "--model", "gemini-2.5-flash"]),
        ControlCommand::Chat(ChatCommand::Switch {
            agent: None,
            model: Some("gemini-2.5-flash".into()),
            pane: None,
        })
    );
}

#[test]
fn chat_switch_refuses_unknown_agent_or_invalid_model() {
    assert!(matches!(
        parse(&["chat", "switch", "cursor"]),
        Err(CliError::InvalidValue("AGENT"))
    ));
    assert!(matches!(
        parse(&["chat", "switch", "--model", "   "]),
        Err(CliError::InvalidValue("MODEL"))
    ));
    assert!(parse(&["chat", "switch", "claude", "codex"]).is_err());
}
