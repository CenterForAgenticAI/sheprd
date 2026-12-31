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
    assert!(matches!(
        lock(&driven.link.gate).push(None, Event::Input(pointer(0))),
        Some(Event::Input(input)) if input == pointer(0)
    ));

    assert!(driven.driving());
    driven.link.answered(&lease, Answer::Lost);
    assert!(!driven.driving(), "a lost lease is forgotten at once");
}

#[test]
fn a_withheld_shift_is_sent_with_the_next_approved_key() {
    let lease = LeaseId::new("mine");
    let mut gate = Gate::default();
    let shift = [false, true, false, false];
    let key = Input::Key {
        keysym: 0x61,
        xt_scancode: Some(0x1E),
        down: true,
    };
    let mut held = [false; 4];
    let mut sent = Vec::new();
    gate.push(Some(lease.clone()), Event::Keyboard(shift, None));
    assert_eq!(gate.ask(), Some(lease.clone()));
    assert!(gate.answer(&Answer::Unknown).is_empty());

    for _ in 0..2 {
        gate.push(
            Some(lease.clone()),
            Event::Keyboard(shift, Some(key.clone())),
        );
        assert_eq!(gate.ask(), Some(lease.clone()));
        for event in gate.answer(&Answer::Holds { at: Instant::now() }) {
            event.deliver(&mut held, |input| sent.push(input));
        }
    }
    // Shift up always passes, but the new Control down still needs approval.
    gate.push(None, Event::ReleaseModifiers([true, false, false, false]))
        .unwrap()
        .deliver(&mut held, |input| sent.push(input));
    let shift_key = |down| Input::Key {
        keysym: 0xFFE1,
        xt_scancode: Some(0x2A),
        down,
    };
    assert_eq!(sent, [shift_key(true), key.clone(), key, shift_key(false)]);
    assert_eq!(held, [false; 4]);
}
