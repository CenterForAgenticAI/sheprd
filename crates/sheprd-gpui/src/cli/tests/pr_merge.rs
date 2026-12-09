use super::*;
use sheprd_control_protocol::protocol::hosts::QueueOp;

fn command(args: &[&str]) -> control::ControlCommand {
    match LaunchOptions::parse(args.iter().copied()).unwrap().mode {
        LaunchMode::Control(invocation) => invocation.command,
        mode => panic!("not a control command: {mode:?}"),
    }
}

#[test]
fn merge_and_queue_parse_and_need_a_queue_change() {
    assert_eq!(
        command(&["pr", "merge", "--json"]),
        control::ControlCommand::Pr(control::PrCommand::Merge)
    );
    for (word, change) in [("add", QueueOp::Add), ("remove", QueueOp::Remove)] {
        assert_eq!(
            command(&["pr", "queue", word]),
            control::ControlCommand::Pr(control::PrCommand::Queue(change))
        );
    }
    assert!(LaunchOptions::parse(["pr", "queue"]).is_err());
    assert!(LaunchOptions::parse(["pr", "queue", "jump"]).is_err());
    assert!(LaunchOptions::parse(["pr", "merge", "extra"]).is_err());
}

#[test]
fn greptile_trigger_parses_optional_url_and_branch() {
    assert_eq!(
        command(&["pr", "greptile"]),
        control::ControlCommand::Pr(control::PrCommand::Greptile {
            url: None,
            branch: None,
        })
    );
    assert_eq!(
        command(&[
            "pr",
            "greptile",
            "https://github.com/acme/app/pull/42",
            "--branch",
            "develop",
            "--json"
        ]),
        control::ControlCommand::Pr(control::PrCommand::Greptile {
            url: Some("https://github.com/acme/app/pull/42".into()),
            branch: Some("develop".into()),
        })
    );
    assert!(LaunchOptions::parse(["pr", "greptile", "https://a", "extra"]).is_err());
}
