use super::*;
use uuid::Uuid;

mod alerts;
mod badge;
mod own_session;
mod presence;
mod relay;
mod relay_off;
mod terminals;

#[test]
fn a_copy_skips_the_changes_it_already_holds() {
    let epoch = Uuid::new_v4();
    let at = |seq| Cursor { epoch, seq };
    let base = Base {
        transcript: Transcript::default(),
        cursor: Some(at(5)),
        pull: TurnPull::default(),
    };
    assert!(base.includes(at(4)));
    assert!(base.includes(at(5)));
    assert!(!base.includes(at(6)));
    // Another run's changes are never in this copy.
    assert!(!base.includes(Cursor {
        epoch: Uuid::new_v4(),
        seq: 1,
    }));
    let unknown = Base {
        transcript: Transcript::default(),
        cursor: None,
        pull: TurnPull::default(),
    };
    assert!(!unknown.includes(at(1)));
}

#[test]
fn a_worker_works_for_its_parent_until_its_turn_ends() {
    use sheprd_chat_protocol::{
        Turn,
        brief::{DelegatedTask, Delegation},
    };
    let parent = EndpointId::random();
    let mut worker = Transcript::new("Codex");
    worker.status = Status::Idle;
    worker.turn = Some(Turn {
        started_ms: 2,
        automated: false,
        answered: false,
    });
    assert!(!works_for(&worker, &parent), "nobody delegated it");
    let owner = Delegation {
        endpoint: parent.clone(),
        started_ms: 1,
    };
    worker.delegation = Some(DelegatedTask::new(owner, "Fix the relay"));
    assert!(works_for(&worker, &parent));
    assert!(!works_for(&worker, &EndpointId::random()));
    worker.turn = None;
    assert!(!works_for(&worker, &parent));
    worker.status = Status::Starting;
    assert!(works_for(&worker, &parent));
}
