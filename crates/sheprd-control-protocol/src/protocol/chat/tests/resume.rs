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
