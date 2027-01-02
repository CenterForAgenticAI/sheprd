use super::*;

#[test]
fn the_resume_request_has_a_stable_wire_form() {
    let request: Request =
        serde_json::from_str(r#"{"method":"chat","caller":{},"op":{"op":"resume"}}"#).unwrap();
    assert!(matches!(
        request,
        Request::Chat(Call {
            op: ChatOp::Resume {
                cwd: None,
                pane: None,
                session: None,
                search: None,
                all: false,
                closed: false,
            },
            ..
        })
    ));
    let op = ChatOp::Resume {
        cwd: Some("/code/app".into()),
        pane: None,
        session: Some("abc-1".into()),
        search: None,
        all: false,
        closed: false,
    };
    let text = serde_json::to_string(&op).unwrap();
    assert_eq!(
        text,
        r#"{"op":"resume","cwd":"/code/app","session":"abc-1"}"#
    );
    assert_eq!(serde_json::from_str::<ChatOp>(&text).unwrap(), op);
    let search: ChatOp = serde_json::from_str(r#"{"op":"resume","search":"needle"}"#).unwrap();
    assert!(matches!(search, ChatOp::Resume { search: Some(text), .. } if text=="needle"));
    let closed: ChatOp = serde_json::from_str(r#"{"op":"resume","closed":true}"#).unwrap();
    assert!(matches!(closed, ChatOp::Resume { closed: true, .. }));
    let all: ChatOp = serde_json::from_str(r#"{"op":"resume","all":true}"#).unwrap();
    assert!(matches!(all, ChatOp::Resume { all: true, .. }));
}

#[test]
fn resume_replies_round_trip() {
    for reply in [
        Reply::Resumable {
            sessions: vec![ResumableInfo {
                session_id: "abc-1".into(),
                agent: "claude".into(),
                cwd: "/code/app".into(),
                branch: Some("main".into()),
                title: Some("Fix the login page".into()),
                messages: 12,
                updated_ms: Some(1_794_916_800_000),
                closed_ms: Some(1200),
                open_in: Some("w1:p2".into()),
            }],
        },
        Reply::AlreadyOpen {
            agent: "claude".into(),
            pane_id: "w1:p2".into(),
        },
    ] {
        let response = Response::Chat { reply };
        let text = serde_json::to_string(&response).unwrap();
        assert_eq!(serde_json::from_str::<Response>(&text).unwrap(), response);
    }
}

#[test]
fn fork_requires_a_prompt_id_and_preserves_the_target() {
    let text = r#"{"op":"fork","pane":"core:t7","entry":42}"#;
    let op: ChatOp = serde_json::from_str(text).unwrap();
    assert_eq!(
        op,
        ChatOp::Fork {
            pane: Some("core:t7".into()),
            entry: 42
        }
    );
    assert_eq!(serde_json::to_string(&op).unwrap(), text);
    assert!(serde_json::from_str::<ChatOp>(r#"{"op":"fork"}"#).is_err());
}

#[test]
fn parked_fork_detects_a_caller_leaving_during_preparation() {
    const { assert!(crate::protocol::PROTOCOL_VERSION >= 46) };
    let request =
        serde_json::from_str(r#"{"method":"chat","caller":{},"op":{"op":"fork","entry":1}}"#)
            .unwrap();
    let (incoming, answer) = crate::socket::Incoming::relayed(request);
    let live = incoming.liveness();
    assert!(live());
    drop(answer);
    assert!(!live());
}
