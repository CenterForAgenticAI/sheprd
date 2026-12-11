use crate::{AuthPrompt, AuthState, Permission, PermissionId, Standing, Status, Transcript};

fn signing_in() -> AuthPrompt {
    AuthPrompt {
        agent: "claude".into(),
        agent_name: "Claude".into(),
        methods: Vec::new(),
        state: AuthState::Required {
            message: "Sign in".into(),
        },
    }
}

fn with(status: Status) -> Transcript {
    Transcript {
        status,
        ..Transcript::default()
    }
}

fn failed() -> Status {
    Status::Failed {
        message: "no answer".into(),
        restarts: false,
    }
}

#[test]
fn each_status_has_its_standing() {
    let exited = Status::Exited {
        message: "exited".into(),
        restarts: true,
    };
    for (status, standing, needs_user, in_turn) in [
        (Status::Starting, Standing::Starting, false, false),
        (Status::Idle, Standing::Idle, false, false),
        (Status::Working, Standing::Working, false, true),
        (failed(), Standing::Failed, true, false),
        (exited, Standing::Exited, false, false),
    ] {
        let found = with(status).standing();
        assert_eq!(found, standing);
        assert_eq!(found.needs_user(), needs_user, "{standing:?}");
        assert_eq!(found.in_turn(), in_turn, "{standing:?}");
    }
}

#[test]
fn a_sign_in_needs_the_person_unless_a_turn_runs() {
    for (status, standing) in [
        (Status::Starting, Standing::SignIn),
        (Status::Idle, Standing::SignIn),
        (failed(), Standing::SignIn),
        // It quit for want of an account, and signing in starts it again.
        (
            Status::Exited {
                message: "exited".into(),
                restarts: true,
            },
            Standing::SignIn,
        ),
        (Status::Working, Standing::Working),
    ] {
        let mut transcript = with(status);
        transcript.auth = Some(signing_in());
        assert_eq!(transcript.standing(), standing);
    }
    assert!(Standing::SignIn.needs_user());
}

#[test]
fn an_open_question_comes_before_the_turn_it_holds() {
    let mut transcript = with(Status::Working);
    transcript.permissions.push(Permission {
        call_id: None,
        guest: None,
        id: PermissionId(1),
        options: Vec::new(),
        question: None,
        title: "Run cargo test".into(),
    });
    assert_eq!(transcript.standing(), Standing::Asking);
    assert!(Standing::Asking.needs_user() && Standing::Asking.in_turn());
}
