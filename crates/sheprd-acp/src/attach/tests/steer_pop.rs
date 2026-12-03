use crate::session::SteerLease;

use super::*;

#[test]
fn steer_pop_exchanges_confirmed_reply_without_attaching_client() {
    let fixture = server();
    let address = fixture.address.clone();
    let id_a = CommandId::random();
    let id_b = CommandId::random();

    let handle = thread::spawn(move || crate::steer_hook::pop_from_address(&address, Some("s1")));
    let Input::SteerPop { reply, session_id } = fixture.inputs.recv_timeout(WAIT).unwrap() else {
        panic!("expected steer pop");
    };
    assert_eq!(session_id.as_deref(), Some("s1"));
    reply
        .send(SteerLease {
            epoch: 7,
            ids: vec![id_a, id_b],
            messages: vec!["check edge cases".to_owned(), "keep diff small".to_owned()],
        })
        .unwrap();
    let Input::SteerConfirm {
        delivered,
        epoch,
        ids,
    } = fixture.inputs.recv_timeout(WAIT).unwrap()
    else {
        panic!("expected steer confirm");
    };
    assert!(delivered);
    assert_eq!(epoch, 7);
    assert_eq!(ids, vec![id_a, id_b]);

    let messages = handle.join().unwrap();
    assert_eq!(
        messages,
        vec!["check edge cases".to_owned(), "keep diff small".to_owned()]
    );

    // Normal clients can still attach right after on the same socket.
    let (_reader, mut writer) = connect(&fixture);
    hello(&mut writer, VERSION);
    assert!(matches!(
        fixture.inputs.recv_timeout(WAIT).unwrap(),
        Input::Attach(_)
    ));
}

#[test]
fn steer_pop_disconnecting_before_ack_releases_lease() {
    let fixture = server();
    let (mut reader, mut writer) = connect(&fixture);
    write_frame(
        &mut writer,
        &crate::steer_hook::PopRequest {
            kind: crate::steer_hook::POP_TYPE.to_owned(),
            session_id: Some("s1".to_owned()),
        },
    )
    .unwrap();
    let Input::SteerPop { reply, .. } = fixture.inputs.recv_timeout(WAIT).unwrap() else {
        panic!("expected steer pop");
    };
    let id = CommandId::random();
    reply
        .send(SteerLease {
            epoch: 3,
            ids: vec![id],
            messages: vec!["hold on".to_owned()],
        })
        .unwrap();
    let reply = read_frame::<_, crate::steer_hook::PopReply>(&mut reader)
        .unwrap()
        .unwrap();
    assert_eq!(reply.messages, vec!["hold on".to_owned()]);
    // Drop without sending `steer_ack`: server must report `delivered: false`.
    drop((reader, writer));
    let Input::SteerConfirm {
        delivered,
        epoch,
        ids,
    } = fixture.inputs.recv_timeout(WAIT).unwrap()
    else {
        panic!("expected steer confirm rollback");
    };
    assert!(!delivered);
    assert_eq!(epoch, 3);
    assert_eq!(ids, vec![id]);
}
