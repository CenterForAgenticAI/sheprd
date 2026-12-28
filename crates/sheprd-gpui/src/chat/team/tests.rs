use super::*;

fn standing(status: Status, proof: &Proof, merged: bool) -> Standing {
    let transcript = Transcript {
        status,
        ..Transcript::default()
    };
    Standing::unchecked(&transcript, merged).unwrap_or_else(|| Standing::checked(proof.verdict()))
}

#[test]
fn a_chat_stands_by_its_agent_first_then_its_merge_and_checks() {
    let nothing = Proof::default();
    assert_eq!(standing(Status::Idle, &nothing, false), Standing::Done);
    assert_eq!(standing(Status::Idle, &nothing, true), Standing::Merged);
    // Still at it, whatever it merged before.
    assert_eq!(standing(Status::Working, &nothing, true), Standing::Working);
    let exited = |restarts| Status::Exited {
        message: String::new(),
        restarts,
    };
    assert_eq!(standing(exited(true), &nothing, false), Standing::Done);
    assert_eq!(standing(exited(false), &nothing, false), Standing::Failed);
    assert_eq!(standing(exited(false), &nothing, true), Standing::Merged);
}
