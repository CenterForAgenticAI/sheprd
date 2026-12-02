use super::*;

#[test]
fn steer_pop_exchanges_one_shot_reply_without_attaching_client() {
    let fixture = server();
    let address = fixture.address.clone();

    let handle = thread::spawn(move || crate::steer_hook::pop_from_address(&address));
    let Input::SteerPop { reply } = fixture.inputs.recv_timeout(WAIT).unwrap() else {
        panic!("expected steer pop");
    };
    reply
        .send(vec![
            "check edge cases".to_owned(),
            "keep diff small".to_owned(),
        ])
        .unwrap();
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
