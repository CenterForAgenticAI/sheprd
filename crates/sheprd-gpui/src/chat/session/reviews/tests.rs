#![allow(clippy::unwrap_used)]

use super::*;
use sheprd_chat_protocol::{
    ClientMessage, CommandId, Cursor, Rejection, ReviewStatus, ServerMessage, Transcript, VERSION,
};

fn live() -> Session {
    let mut session = Session::default();
    session.begin();
    session
        .receive(ServerMessage::Welcome {
            agent: "Claude".into(),
            pane: None,
            version: VERSION,
        })
        .unwrap();
    session
        .receive(ServerMessage::Snapshot {
            cursor: Cursor::new_epoch(),
            transcript: Box::new(Transcript::new("Claude")),
        })
        .unwrap();
    session
}

fn submit(session: &mut Session, command: Command) -> CommandId {
    let ClientMessage::Command { id, .. } = session.submit(command).unwrap() else {
        panic!("expected a command");
    };
    id
}

fn resolve(finding: &str) -> Command {
    Command::SetWorktreeReviewStatus {
        report_id: "code-review".into(),
        finding_id: finding.into(),
        status: ReviewStatus::Resolved,
    }
}

#[test]
fn a_resolved_finding_is_pending_from_the_click_until_the_answer() {
    let mut session = live();
    let id = submit(&mut session, resolve("f-1"));
    assert!(session.updating_review("code-review", "f-1"));
    assert!(!session.updating_review("code-review", "f-2"));
    assert!(!session.updating_review("security-review", "f-1"));
    assert!(!session.clearing_reviews());

    let changed = session
        .receive(ServerMessage::Ack { id, rejected: None })
        .unwrap();
    assert!(changed, "the row is drawn again without its pending state");
    assert_eq!(session.pending_reviews(), 0);
    assert!(session.rejection.is_none());
}

#[test]
fn a_refused_clear_ends_its_pending_state_with_the_reason() {
    let mut session = live();
    let id = submit(
        &mut session,
        Command::RemoveWorktreeReview {
            id: "code-review".into(),
        },
    );
    assert!(session.clearing_reviews());
    let rejected = Some(Rejection::Other);
    assert!(
        session
            .receive(ServerMessage::Ack { id, rejected })
            .unwrap()
    );
    assert!(!session.clearing_reviews());
    assert_eq!(session.rejection, rejected);
}

#[test]
fn a_change_no_connection_answers_is_given_up_with_an_error() {
    let mut session = live();
    submit(&mut session, resolve("f-1"));
    for _ in 0..super::super::delivery::SENDS {
        session.begin();
        session.resend();
        session
            .receive(ServerMessage::Welcome {
                agent: "Claude".into(),
                pane: None,
                version: VERSION,
            })
            .unwrap();
    }
    session.begin();
    session.resend();
    assert_eq!(session.pending_reviews(), 0);
    assert_eq!(session.rejection, Some(Rejection::Unsupported));
}
