#![allow(clippy::unwrap_used)]

use super::*;

fn screen(leases: HumanLeases) -> GuestScreen {
    // Nothing answers there, so no lease is ever confirmed.
    GuestScreen::open("nobody-has-this", leases, "/nonexistent".into(), || {})
}

/// The gate sits between the window and the guest whatever the socket does.
#[test]
fn input_waits_for_the_persons_lease() {
    let looking = screen(HumanLeases::default());
    let key = |down| Input::Key {
        keysym: 0x61,
        xt_scancode: Some(0x1E),
        down,
    };
    looking.press(key(true));
    assert!(lock(&looking.link.gate).close().is_empty());
    assert_eq!(looking.status(), Some("Connecting…"));
    looking.touched();
    assert_eq!(
        looking.status(),
        Some("Take over to use the mouse and keyboard")
    );
}

#[test]
fn a_broker_that_does_not_answer_lets_nothing_through() {
    let leases = HumanLeases::default();
    let lease = LeaseId::new("mine");
    leases.publish(&[("nobody-has-this".to_owned(), lease.clone())].into());
    let driven = screen(leases);
    // Without anyone to ask, the answer is unknown at once.
    lock(&driven.link.asks).take();
    let pointer = |button_mask| Input::Pointer {
        x: 1,
        y: 2,
        button_mask,
    };
    driven.press(pointer(1));
    assert_eq!(
        lock(&driven.link.gate).push(None, pointer(0)),
        Some(pointer(0))
    );

    assert!(driven.driving());
    driven.link.answered(&lease, Answer::Lost);
    assert!(!driven.driving(), "a lost lease is forgotten at once");
}
