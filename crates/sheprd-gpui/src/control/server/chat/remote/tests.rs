use super::*;

fn new(pane: Option<&str>) -> ChatOp {
    ChatOp::New {
        agent: None,
        model: Some("sonnet".into()),
        pane: pane.map(str::to_owned),
        prompt: None,
        no_push: false,
    }
}

#[test]
fn a_pane_is_always_one_on_the_askers_host() {
    let scope = Scope::endpoint("ssh:work");
    for named in ["t7", "core:t7", "core@8:ssh:work:t7"] {
        assert_eq!(
            allowed(&scope, new(Some(named))).unwrap(),
            new(Some("core@8:ssh:work:t7")),
            "{named}"
        );
    }
    assert!(matches!(
        allowed(&scope, new(Some("core@9:ssh:other:t7"))),
        Err(Response::Error {
            code: ErrorCode::NotFound,
            ..
        })
    ));
    assert_eq!(allowed(&scope, new(None)).unwrap(), new(None));
}

#[test]
fn a_host_asks_only_for_chats_of_its_own() {
    let scope = Scope::endpoint("ssh:work");
    let space = |host: Option<&str>| ChatOp::NewSpace {
        label: "review".into(),
        agent: None,
        model: None,
        prompt: None,
        no_push: false,
        host: host.map(str::to_owned),
    };
    assert!(allowed(&scope, space(None)).is_ok());
    for refused in [space(Some("Local")), ChatOp::Status, ChatOp::Shortcuts] {
        assert!(
            matches!(
                allowed(&scope, refused.clone()),
                Err(Response::Error {
                    code: ErrorCode::Unsupported,
                    ..
                })
            ),
            "{refused:?}"
        );
    }
}
