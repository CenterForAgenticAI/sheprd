use super::*;
use crate::control::protocol::chat::NO_ROLE;
use sheprd_chat_protocol::{Cursor, Roles, ServerMessage, Transcript};

fn request(role: Option<&str>) -> Call<ChatOp> {
    call(ChatOp::Role {
        pane: Some("p1".into()),
        role: role.map(str::to_owned),
    })
}

fn attach(
    on: bool,
    roles: Option<Roles>,
    cx: &mut gpui::TestAppContext,
) -> &mut gpui::VisualTestContext {
    let (view, cx) = cx.add_window_view(fixture_window);
    view.update(cx, |view, _| view.config.features.agent_roles = on);
    switch::attach_gemini_pane(&view, cx);
    view.update(cx, |view, _| {
        let mut transcript = Transcript::new("Gemini");
        let builder = sheprd_client::roles::builtins().remove(0).brief.role;
        transcript.roles = roles.map(|mut roles| {
            roles.switch(Some(builder), None);
            roles
        });
        let message = ServerMessage::Snapshot {
            cursor: Cursor::new_epoch(),
            transcript: Box::new(transcript),
        };
        let pane = view.chats.pane_mut("p1").unwrap();
        pane.session.receive(message).unwrap();
    });
    cx
}

#[gpui::test]
fn the_roles_are_listed_with_the_chats_own(cx: &mut gpui::TestAppContext) {
    let cx = attach(true, Some(Roles::default()), cx);
    cx.cx.update(|cx| {
        let Response::Chat {
            reply:
                Reply::Roles {
                    current,
                    changed,
                    roles,
                    ..
                },
        } = serve(request(None), cx)
        else {
            panic!("expected roles")
        };
        assert_eq!(current.as_deref(), Some("builder"));
        assert!(!changed);
        assert!(roles.iter().any(|role| role.id == "security-auditor"));
        // One nobody has is refused, naming those there are.
        let response = serve(request(Some("nobody")), cx);
        assert_eq!(code(&response), Some(ErrorCode::InvalidRequest));
    });
}

#[gpui::test]
fn a_chat_that_takes_no_roles_says_so(cx: &mut gpui::TestAppContext) {
    let cx = attach(true, None, cx);
    cx.cx.update(|cx| {
        for role in ["reviewer", NO_ROLE] {
            let response = serve(request(Some(role)), cx);
            assert_eq!(code(&response), Some(ErrorCode::Unsupported));
        }
    });
}

#[gpui::test]
fn turned_off_a_role_can_be_ended_but_not_picked(cx: &mut gpui::TestAppContext) {
    let cx = attach(false, Some(Roles::default()), cx);
    cx.cx.update(|cx| {
        let response = serve(request(Some("reviewer")), cx);
        assert_eq!(code(&response), Some(ErrorCode::Unsupported));
        let response = serve(request(Some(NO_ROLE)), cx);
        assert_ne!(code(&response), Some(ErrorCode::Unsupported));
        assert!(matches!(
            serve(request(None), cx),
            Response::Chat {
                reply: Reply::Roles { .. }
            }
        ));
    });
}

#[gpui::test]
fn an_explicit_role_id_can_select_an_existing_none_file(cx: &mut gpui::TestAppContext) {
    let cx = attach(true, Some(Roles::default()), cx);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("none.md"),
        "---\nname: None\n---\nReview the docs.",
    )
    .unwrap();
    cx.cx.update(|cx| {
        crate::roles::Store::install_at(dir.path().into(), cx);
        for (wanted, expected) in [("id:none", Some("none")), ("none", None)] {
            let Response::Chat {
                reply: Reply::Roles { current, .. },
            } = serve(request(Some(wanted)), cx)
            else {
                panic!("expected a role response");
            };
            assert_eq!(current.as_deref(), expected);
        }
    });
}
