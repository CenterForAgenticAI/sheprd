use super::*;

/// Every change redraws the window, and probes of unchanged checkouts finish
/// several times a second: only an answer that differs is a change.
#[test]
fn answers_repeating_what_is_shown_are_not_changes() {
    let mut peer = Peer::new();
    let now = Instant::now();
    let answer = |peer: &mut Peer, input: Input, completion: Completion| {
        peer.outgoing.send((input, completion)).unwrap();
        peer.git.poll(now)
    };
    peer.git.track(Some(input("feature")), true, now);
    peer.git.track_listed([input("other")], true, now);
    peer.git.poll(now);
    let (focused_input, _) = peer.request();
    let lines = status(5, 1, 0);
    assert!(answer(
        &mut peer,
        focused_input.clone(),
        Completion::Status(Ok(focused(lines)))
    ));
    assert!(!answer(
        &mut peer,
        focused_input.clone(),
        Completion::Status(Ok(focused(lines)))
    ));
    assert!(answer(
        &mut peer,
        focused_input,
        Completion::Status(Ok(focused(status(6, 1, 0))))
    ));

    assert!(answer(
        &mut peer,
        input("other"),
        Completion::Dirty(Ok(true))
    ));
    assert!(!answer(
        &mut peer,
        input("other"),
        Completion::Dirty(Ok(true))
    ));
    assert!(answer(
        &mut peer,
        input("other"),
        Completion::Dirty(Ok(false))
    ));
}
