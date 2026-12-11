use super::*;
use crate::control::protocol::{
    app::ActivityPanel,
    suggest::{NewSuggestion, SuggestAction},
};
use control::{ControlCommand, Invocation, SuggestCommand};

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
fn suggest_lists_by_default_and_takes_list_show_and_dismiss() {
    assert_eq!(
        command(&["suggest"]),
        ControlCommand::Suggest(SuggestCommand::List)
    );
    assert_eq!(
        command(&["suggest", "list", "--json"]),
        ControlCommand::Suggest(SuggestCommand::List)
    );
    assert_eq!(
        command(&["suggest", "show"]),
        ControlCommand::Suggest(SuggestCommand::Show)
    );
    assert_eq!(
        command(&["suggest", "dismiss", "deploy"]),
        ControlCommand::Suggest(SuggestCommand::Dismiss {
            key: "deploy".into()
        })
    );
    assert!(parse(&["suggest", "dismiss"]).is_err());
    assert!(parse(&["suggest", "nope"]).is_err());
}

#[test]
fn suggest_add_takes_a_prompt_or_a_section() {
    assert_eq!(
        command(&[
            "suggest",
            "add",
            "Check",
            "the",
            "deploy",
            "--prompt",
            "Look at it",
            "--agent",
            "codex",
            "--reason",
            "It finished",
            "--key",
            "deploy",
        ]),
        ControlCommand::Suggest(SuggestCommand::Add(NewSuggestion {
            key: Some("deploy".into()),
            title: "Check the deploy".into(),
            reason: Some("It finished".into()),
            action: SuggestAction::Chat {
                agent: Some("codex".into()),
                prompt: "Look at it".into(),
            },
        }))
    );
    assert_eq!(
        command(&["suggest", "add", "Usage", "--open", "usage"]),
        ControlCommand::Suggest(SuggestCommand::Add(NewSuggestion {
            key: None,
            title: "Usage".into(),
            reason: None,
            action: SuggestAction::Open {
                panel: ActivityPanel::Usage
            },
        }))
    );
    for refused in [
        &["suggest", "add", "No action"][..],
        &["suggest", "add", "--prompt", "No title"],
        &["suggest", "add", "Both", "--prompt", "p", "--open", "usage"],
        &[
            "suggest", "add", "Agent", "--agent", "codex", "--open", "usage",
        ],
        &["suggest", "add", "Where", "--open", "nowhere"],
    ] {
        assert!(parse(refused).is_err(), "{refused:?}");
    }
}
