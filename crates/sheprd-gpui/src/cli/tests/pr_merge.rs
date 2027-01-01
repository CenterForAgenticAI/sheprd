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
fn review_trigger_parses_optional_url_branch_and_service() {
    assert_eq!(
        command(&["pr", "review"]),
        control::ControlCommand::Pr(control::PrCommand::Review {
            url: None,
            branch: None,
            service: None,
        })
    );
    assert_eq!(
        command(&[
            "pr",
            "review",
            "https://github.com/acme/app/pull/42",
            "--branch",
            "develop",
            "--service",
            "mine",
            "--json"
        ]),
        control::ControlCommand::Pr(control::PrCommand::Review {
            url: Some("https://github.com/acme/app/pull/42".into()),
            branch: Some("develop".into()),
            service: Some("mine".into()),
        })
    );
    // `pr greptile`, from before review services, asks Greptile alone.
    assert_eq!(
        command(&["pr", "greptile", "https://github.com/acme/app/pull/42"]),
        control::ControlCommand::Pr(control::PrCommand::Review {
            url: Some("https://github.com/acme/app/pull/42".into()),
            branch: None,
            service: Some("greptile".into()),
        })
    );
    assert!(LaunchOptions::parse(["pr", "review", "https://a", "extra"]).is_err());
}

#[test]
fn review_service_lists_and_checks() {
    use control::ReviewServiceCommand;
    assert_eq!(
        command(&["review-service"]),
        control::ControlCommand::ReviewService(ReviewServiceCommand::List)
    );
    assert_eq!(
        command(&[
            "review-service",
            "check",
            "http://127.0.0.1:8484",
            "--pr",
            "https://github.com/acme/app/pull/7",
            "--trigger",
        ]),
        control::ControlCommand::ReviewService(ReviewServiceCommand::Check {
            url: "http://127.0.0.1:8484".into(),
            api_key: None,
            pr: Some("https://github.com/acme/app/pull/7".into()),
            trigger: true,
            tenant: None,
        })
    );
    assert!(LaunchOptions::parse(["review-service", "check"]).is_err());
    assert!(LaunchOptions::parse(["review-service", "nope"]).is_err());
}

#[test]
fn draft_and_ready_take_only_an_optional_pull_request_url() {
    let url = "https://github.com/example/project/pull/8";
    for (verb, draft) in [("draft", true), ("ready", false)] {
        let expected = |url| control::ControlCommand::Pr(control::PrCommand::Draft { draft, url });
        assert_eq!(command(&["pr", verb, "--json"]), expected(None));
        assert_eq!(command(&["pr", verb, url]), expected(Some(url.into())));
        assert!(LaunchOptions::parse(["pr", verb, url, url]).is_err());
        assert!(LaunchOptions::parse(["pr", verb, "--yes"]).is_err());
    }
}
