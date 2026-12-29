use super::*;

fn key(byte: u8) -> Key {
    let mut key = [byte; crate::wire::KEY_LEN];
    key[0] = 2;
    key
}

fn told(refused: &mut mpsc::Receiver<Refused>) -> Vec<(u8, u32)> {
    let mut seen = Vec::new();
    while let Ok(notice) = refused.try_recv() {
        seen.push((notice.key[1], notice.count));
    }
    seen
}

#[test]
fn nothing_is_told_until_the_listener_asks() {
    let (notices, mut refused) = mpsc::channel(NOTICE_QUEUE);
    let mut refusals = Refusals::new(notices);
    refusals.note(key(1), Instant::now());
    assert!(told(&mut refused).is_empty());
}

#[test]
fn a_key_is_told_at_its_first_refusal_and_each_doubling() {
    let (notices, mut refused) = mpsc::channel(NOTICE_QUEUE);
    let mut refusals = Refusals::new(notices);
    refusals.set(true);
    let now = Instant::now();
    for _ in 0..9 {
        refusals.note(key(1), now);
    }
    assert_eq!(told(&mut refused), [(1, 1), (1, 2), (1, 4), (1, 8)]);
}

#[test]
fn keys_past_the_hourly_cap_go_untold_until_the_hour_ends() {
    let (notices, mut refused) = mpsc::channel(MAX_REFUSED_KEYS + 2);
    let mut refusals = Refusals::new(notices);
    refusals.set(true);
    let now = Instant::now();
    let bytes: Vec<u8> = (0..=u8::MAX).take(MAX_REFUSED_KEYS + 1).collect();
    for &byte in &bytes {
        refusals.note(key(byte), now);
    }
    assert_eq!(told(&mut refused).len(), MAX_REFUSED_KEYS);
    // A key counted already is still told at its doublings.
    refusals.note(key(0), now);
    assert_eq!(told(&mut refused), [(0, 2)]);
    // An hour later the counts start over and the new key is told.
    let later = now + WINDOW;
    refusals.note(key(bytes[MAX_REFUSED_KEYS]), later);
    assert_eq!(told(&mut refused).len(), 1);
}

#[test]
fn turning_notices_off_forgets_the_counts() {
    let (notices, mut refused) = mpsc::channel(NOTICE_QUEUE);
    let mut refusals = Refusals::new(notices);
    refusals.set(true);
    let now = Instant::now();
    refusals.note(key(1), now);
    refusals.set(false);
    refusals.note(key(1), now);
    refusals.set(true);
    refusals.note(key(1), now);
    assert_eq!(told(&mut refused), [(1, 1), (1, 1)]);
}

#[test]
fn a_full_queue_drops_notices_without_blocking() {
    let (notices, mut refused) = mpsc::channel(1);
    let mut refusals = Refusals::new(notices);
    refusals.set(true);
    let now = Instant::now();
    refusals.note(key(1), now);
    refusals.note(key(2), now);
    assert_eq!(told(&mut refused), [(1, 1)]);
}
