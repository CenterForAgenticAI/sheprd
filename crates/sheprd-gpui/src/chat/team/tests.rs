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

#[test]
fn a_sign_in_prompt_takes_priority_except_during_a_working_turn() {
    use sheprd_chat_protocol::{AuthPrompt, AuthState};
    let mut transcript = Transcript {
        auth: Some(AuthPrompt {
            agent: "codex".into(),
            agent_name: "Codex".into(),
            methods: Vec::new(),
            state: AuthState::Required {
                message: String::new(),
            },
        }),
        ..Transcript::default()
    };
    for status in [
        Status::Starting,
        Status::Idle,
        Status::Failed {
            message: String::new(),
            restarts: false,
        },
        Status::Exited {
            message: String::new(),
            restarts: true,
        },
    ] {
        transcript.status = status;
        assert_eq!(
            Standing::unchecked(&transcript, false),
            Some(Standing::SignIn)
        );
    }
    transcript.status = Status::Working;
    assert_eq!(
        Standing::unchecked(&transcript, false),
        Some(Standing::Working)
    );
}
