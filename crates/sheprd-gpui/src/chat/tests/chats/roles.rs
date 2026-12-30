use super::*;

#[test]
fn a_resting_role_stays_on_its_host_and_gets_edits_on_reconnect() {
    let mut h = Harness::new();
    let mut stream = h.attach(cursor(1, 0), Vec::new());
    let mut brief = sheprd_client::roles::builtins().remove(0).brief;
    let mut roles = sheprd_chat_protocol::Roles::default();
    roles.switch(Some(brief.role.clone()), None);
    send(
        &mut stream,
        &ServerMessage::Change {
            cursor: cursor(1, 1),
            change: Change::Roles { roles },
        },
    );
    h.poll_until(|chats| chats.role("p1").is_some());
    let one = target("p1", A);
    let path = h.program.path.clone();
    h.chats.reconcile_within(
        vec![],
        std::slice::from_ref(&one),
        h.now,
        &mut |_, since, resend| Link::start(path.clone(), since, resend),
    );
    assert!(h.chats.resting("p1"));
    assert_eq!(h.chats.role("p1"), Some(&brief.role));
    h.chats.set_selected_route(None);
    assert_eq!(h.chats.role("p1"), None);
    assert_eq!(h.chats.roles().count(), 0);
    brief.instructions = "An edit while away".into();
    h.chats.role_edited(&brief);
    h.chats.set_selected_route(Some(Route::Local));
    h.reconcile(vec![one]);
    let (mut again, _) = h.program.accept();
    let Some(ClientMessage::Command { command, .. }) = read(&mut again) else {
        panic!("expected an edit");
    };
    assert_eq!(
        command,
        Command::UpdateRole {
            role: Box::new(brief)
        }
    );
}
