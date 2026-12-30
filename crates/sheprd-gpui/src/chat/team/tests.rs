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
fn a_chat_signed_out_asks_whatever_its_agent_does() {
    let mut transcript = Transcript {
        auth: Some(sheprd_chat_protocol::AuthPrompt {
            agent: "claude".into(),
            agent_name: "Claude".into(),
            methods: Vec::new(),
            state: sheprd_chat_protocol::AuthState::Failed {
                message: String::new(),
            },
        }),
        ..Transcript::default()
    };
    let exited = Status::Exited {
        message: String::new(),
        restarts: false,
    };
    for status in [Status::Starting, Status::Idle, exited] {
        transcript.status = status;
        assert_eq!(
            Standing::unchecked(&transcript, false),
            Some(Standing::Asks)
        );
    }
    // It answers, so it has an account.
    transcript.status = Status::Working;
    assert_eq!(
        Standing::unchecked(&transcript, false),
        Some(Standing::Working)
    );
}

#[test]
fn the_daemon_outweighs_a_transcript_that_stopped() {
    let transcript = |status| Transcript {
        status,
        ..Transcript::default()
    };
    let working = transcript(Status::Working);
    let idle = transcript(Status::Idle);
    let failed = transcript(Status::Failed {
        message: String::new(),
        restarts: false,
    });
    let exited = transcript(Status::Exited {
        message: String::new(),
        restarts: false,
    });
    let reported = Standing::reported;
    assert_eq!(reported(AgentStatus::Done, &working, false), None);
    assert_eq!(reported(AgentStatus::Done, &failed, false), None);
    assert_eq!(reported(AgentStatus::Idle, &failed, false), None);
    assert_eq!(reported(AgentStatus::Done, &exited, false), None);
    assert_eq!(
        reported(AgentStatus::Idle, &working, true),
        Some(Standing::Merged)
    );
    for (status, transcript, standing) in [
        (AgentStatus::Working, &idle, Standing::Working),
        (AgentStatus::Blocked, &idle, Standing::Asks),
        (AgentStatus::Blocked, &failed, Standing::Failed),
        (AgentStatus::Blocked, &exited, Standing::Asks),
        (AgentStatus::Idle, &exited, Standing::Failed),
        (AgentStatus::Unknown, &working, Standing::Working),
    ] {
        assert_eq!(reported(status, transcript, false), Some(standing));
    }
}
