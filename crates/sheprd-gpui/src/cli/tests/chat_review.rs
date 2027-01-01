use super::*;
use control::{ChatCommand, ChatReviewCommand, ControlCommand, ReviewTarget};
use sheprd_chat_protocol::ReviewStatus;

fn parse(args: &[&str]) -> Result<ChatReviewCommand, CliError> {
    let mut full = vec!["chat", "review"];
    full.extend_from_slice(args);
    match LaunchOptions::parse(full)?.mode {
        LaunchMode::Control(inv) => match inv.command {
            ControlCommand::Chat(ChatCommand::Review(command)) => Ok(command),
            other => panic!("unexpected command: {other:?}"),
        },
        other => panic!("unexpected mode: {other:?}"),
    }
}

#[test]
fn parses_list_publish_resolve_and_clear_commands() {
    assert_eq!(
        parse(&[]).unwrap(),
        ChatReviewCommand::List {
            target: ReviewTarget::default(),
        }
    );
    assert_eq!(
        parse(&["list", "--cwd", "/repo"]).unwrap(),
        ChatReviewCommand::List {
            target: ReviewTarget {
                pane: None,
                cwd: Some("/repo".into()),
            },
        }
    );
    assert_eq!(
        parse(&["publish", "-", "--pane", "w1:p2"]).unwrap(),
        ChatReviewCommand::Publish {
            source: "-".into(),
            target: ReviewTarget {
                pane: Some("w1:p2".into()),
                cwd: None,
            },
        }
    );
    assert_eq!(
        parse(&["resolve", "f-1"]).unwrap(),
        ChatReviewCommand::Resolve {
            report_id: "code-review".into(),
            finding_id: "f-1".into(),
            status: ReviewStatus::Resolved,
            target: ReviewTarget::default(),
        }
    );
    assert_eq!(
        parse(&["resolve", "security-review", "sec-1", "--reopen"]).unwrap(),
        ChatReviewCommand::Resolve {
            report_id: "security-review".into(),
            finding_id: "sec-1".into(),
            status: ReviewStatus::Open,
            target: ReviewTarget::default(),
        }
    );
    assert_eq!(
        parse(&["reopen", "f-2"]).unwrap(),
        ChatReviewCommand::Resolve {
            report_id: "code-review".into(),
            finding_id: "f-2".into(),
            status: ReviewStatus::Open,
            target: ReviewTarget::default(),
        }
    );
    assert_eq!(
        parse(&["clear"]).unwrap(),
        ChatReviewCommand::Clear {
            id: Some("code-review".into()),
            target: ReviewTarget::default(),
        }
    );
    assert_eq!(
        parse(&["clear", "security-review"]).unwrap(),
        ChatReviewCommand::Clear {
            id: Some("security-review".into()),
            target: ReviewTarget::default(),
        }
    );
    assert_eq!(
        parse(&["clear", "--all"]).unwrap(),
        ChatReviewCommand::Clear {
            id: None,
            target: ReviewTarget::default(),
        }
    );
    assert!(parse(&["list", "--pane", "w1:p1", "--cwd", "/repo"]).is_err());
    assert!(parse(&["clear", "--all", "code-review"]).is_err());
    assert!(parse(&["publish"]).is_err());
}
