//! Commits that wait for the person before this computer signs them.

use crate::session::tests::*;
use sheprd_chat_protocol::{COMMIT_DENY, COMMIT_SIGN, CommitAsk, Rejection};

const PERSON: u64 = 1;
const HELPER: u64 = 2;

fn sign(subject: &str) -> Command {
    Command::SignCommit {
        ask: CommitAsk {
            subject: subject.to_owned(),
            ..CommitAsk::default()
        },
    }
}

fn answer(harness: &mut Harness, option: &str) {
    let permission = harness.transcript().permissions.last().unwrap().id;
    let option = option.to_owned();
    harness.command(PERSON, Command::Answer { option, permission });
}

fn acks(receiver: &Receiver<ServerMessage>, id: CommandId) -> Vec<Option<Rejection>> {
    let acked = |message| match message {
        ServerMessage::Ack { id: of, rejected } if of == id => Some(rejected),
        _ => None,
    };
    drain(receiver).into_iter().filter_map(acked).collect()
}

#[test]
fn a_commit_waits_for_the_persons_answer() {
    let mut harness = ready();
    let _person = harness.subscribe(PERSON, false, None);
    let helper = harness.subscribe(HELPER, false, None);
    for (option, outcome) in [(COMMIT_SIGN, None), (COMMIT_DENY, Some(Rejection::Denied))] {
        let id = harness.command(HELPER, sign("feat: one"));
        assert!(acks(&helper, id).is_empty(), "the outcome waits");
        let title = &harness.transcript().permissions.last().unwrap().title;
        assert_eq!(title, "Sign this commit?\nfeat: one");
        answer(&mut harness, option);
        assert_eq!(acks(&helper, id), [outcome]);
        assert!(harness.transcript().permissions.is_empty());
    }
}

/// Whether it is turned on before the commit or while it waits.
#[test]
fn accepting_all_requests_never_signs_a_commit() {
    let mut harness = ready();
    let _person = harness.subscribe(PERSON, false, None);
    let helper = harness.subscribe(HELPER, false, None);
    let before = harness.command(HELPER, sign("feat: one"));
    harness.command(PERSON, Command::SetAutoAccept { on: true });
    let after = harness.command(HELPER, sign("feat: two"));
    assert_eq!(harness.transcript().permissions.len(), 2);
    let all = drain(&helper);
    let acked = |id| {
        all.iter()
            .any(|m| matches!(m, ServerMessage::Ack { id: of, .. } if *of == id))
    };
    assert!(!acked(before) && !acked(after));
}

#[test]
fn a_commit_whose_git_ended_is_withdrawn() {
    let mut harness = ready();
    let _person = harness.subscribe(PERSON, false, None);
    let _helper = harness.subscribe(HELPER, false, None);
    harness.command(HELPER, sign("feat: one"));
    assert_eq!(harness.transcript().permissions.len(), 1);
    harness.input(Input::Detach(ConnId(HELPER)));
    assert!(harness.transcript().permissions.is_empty());
}
