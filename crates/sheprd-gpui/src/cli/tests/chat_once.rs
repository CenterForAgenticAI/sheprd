use super::*;
use control::{BriefSource, ChatCommand, ControlCommand};
use sheprd_chat_protocol::{Agent, Once, OnceContext};

fn parse(args: &[&str]) -> Result<ControlCommand, CliError> {
    LaunchOptions::parse(args.iter().copied()).map(|options| match options.mode {
        LaunchMode::Control(invocation) => invocation.command,
        mode => panic!("{args:?} parsed as {mode:?}"),
    })
}

#[test]
fn chat_once_names_who_answers_and_what_they_see() {
    assert_eq!(
        parse(&[
            "chat",
            "once",
            "Claude",
            "--model",
            "sonnet",
            "--context",
            "full",
            "--prompt",
            "Go",
        ])
        .unwrap(),
        ControlCommand::Chat(ChatCommand::Once {
            once: Once {
                agent: Some(Agent::Claude),
                model: Some("sonnet".into()),
                context: OnceContext::Full,
            },
            text: BriefSource::Text("Go".into()),
        })
    );
    assert_eq!(
        parse(&["chat", "once", "--model", "haiku", "--prompt-file", "-"]).unwrap(),
        ControlCommand::Chat(ChatCommand::Once {
            once: Once {
                agent: None,
                model: Some("haiku".into()),
                context: OnceContext::Short,
            },
            text: BriefSource::File("-".into()),
        })
    );
}

#[test]
fn chat_once_needs_a_prompt_and_someone_else_to_answer_it() {
    assert!(matches!(
        parse(&["chat", "once", "--prompt", "Go"]),
        Err(CliError::MissingArgument { .. })
    ));
    assert!(matches!(
        parse(&["chat", "once", "claude"]),
        Err(CliError::MissingArgument { .. })
    ));
    for args in [
        &["chat", "once", "cursor", "--prompt", "Go"][..],
        &["chat", "once", "--model", " ", "--prompt", "Go"],
        &[
            "chat",
            "once",
            "claude",
            "--context",
            "some",
            "--prompt",
            "Go",
        ],
    ] {
        assert!(
            matches!(parse(args), Err(CliError::InvalidValue(_))),
            "{args:?}"
        );
    }
}
