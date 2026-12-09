//! The daemons' sync wire (`exchange`): its frames, and two diverged logs
//! meeting through it.

use super::super::exchange::{MAX_BATCH, Message, batches, digest, hello, rank};
use super::*;

/// Runs one exchange between `dialer` and `listener`, as `fleet::spread`
/// does over the tunnel: whether the listener answered at once.
fn exchange(dialer: &mut Log, listener: &mut Log) -> bool {
    let Message::Hello {
        digest: theirs,
        locators,
        ..
    } = hello(dialer)
    else {
        unreachable!()
    };
    if theirs == digest(listener.heads()) {
        return true;
    }
    let Message::Hello { locators: back, .. } = hello(listener) else {
        unreachable!()
    };
    carry(listener, dialer, &locators);
    carry(dialer, listener, &back);
    false
}

/// What `from` sends `to`, whose locators are `locators`, through frames.
fn carry(from: &Log, to: &mut Log, locators: &[OpId]) {
    for frame in batches(from, locators) {
        let Message::Ops { ops, .. } = Message::decode(&frame.encode().unwrap()).unwrap() else {
            unreachable!()
        };
        let ops = ops.iter().map(|op| Op::decode(op).unwrap()).collect();
        for (id, result) in to.insert_all(ops, NOW) {
            assert!(result.is_ok(), "{id:?}: {result:?}");
        }
    }
}

#[test]
fn messages_read_back_as_written() {
    let hello = Message::Hello {
        digest: [7; 32],
        level: 1,
        locators: vec![OpId([1; 32]), OpId([2; 32])],
    };
    let ops = Message::Ops {
        ops: vec![vec![1, 2, 3], Vec::new()],
        last: true,
    };
    let done = Message::Done { digest: [9; 32] };
    let roster = Message::Roster(vec![(MemberId([3; 32]), 1)]);
    let below = Message::Below(vec![(MemberId([4; 32]), 0)]);
    let members = Message::Members(vec![MemberId([5; 32])]);
    for message in [hello, ops, done, roster, below, members] {
        let frame = message.frame().unwrap();
        assert_eq!(
            u32::from_be_bytes(frame[..4].try_into().unwrap()) as usize,
            frame.len() - 4
        );
        assert_eq!(Message::decode(&frame[4..]).unwrap(), message);
    }
}

#[test]
fn frames_out_of_bounds_are_refused() {
    let many = Message::Hello {
        digest: [0; 32],
        level: 1,
        locators: vec![OpId([0; 32]); sync::MAX_LOCATORS + 1],
    };
    assert_eq!(many.encode(), Err(Error::Bounds));
    let wide = Message::Ops {
        ops: vec![Vec::new(); MAX_BATCH + 1],
        last: false,
    };
    assert_eq!(wide.encode(), Err(Error::Bounds));
    let large = Message::Ops {
        ops: vec![vec![0; MAX_OP + 1]],
        last: false,
    };
    assert_eq!(large.encode(), Err(Error::Bounds));
    let full = Message::Hello {
        digest: [0; 32],
        level: 1,
        locators: vec![OpId([0; 32]); sync::MAX_LOCATORS],
    };
    assert_eq!(full.encode(), Err(Error::Bounds));
    let mut trailing = Message::Ops {
        ops: Vec::new(),
        last: true,
    }
    .encode()
    .unwrap();
    trailing.push(0);
    assert_eq!(Message::decode(&trailing), Err(Error::Encoding));
    let mut unsure = Message::Ops {
        ops: Vec::new(),
        last: true,
    }
    .encode()
    .unwrap();
    unsure[1] = 2;
    assert_eq!(Message::decode(&unsure), Err(Error::Encoding));
    let mut lying = Message::Ops {
        ops: vec![vec![1]],
        last: true,
    }
    .encode()
    .unwrap();
    lying[3..7].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(Message::decode(&lying).is_err());
    assert_eq!(Message::decode(&[]), Err(Error::Encoding));
    assert_eq!(Message::decode(&[9]), Err(Error::Encoding));
}

/// A `Hello` as builds before levels write and read it: its digest, its
/// locator count, its locators.
fn levelless_hello(digest: [u8; 32], locators: &[OpId]) -> Vec<u8> {
    let mut bytes = vec![1];
    bytes.extend_from_slice(&digest);
    bytes.push(u8::try_from(locators.len()).unwrap());
    for locator in locators {
        bytes.extend_from_slice(&locator.0);
    }
    bytes
}

#[test]
fn builds_before_levels_still_sync() {
    // What an older build sends reads as level 0.
    let locators = vec![OpId([1; 32]), OpId([2; 32])];
    assert_eq!(
        Message::decode(&levelless_hello([7; 32], &locators)).unwrap(),
        Message::Hello {
            digest: [7; 32],
            level: 0,
            locators: locators.clone(),
        }
    );
    // What this build sends is shaped as an older one reads it: the level
    // is one more locator, naming no operation.
    let founder = computer(1);
    let mut log = found(&founder);
    admit(&mut log, &founder, &computer(2));
    let Message::Hello {
        digest: mine,
        locators: real,
        ..
    } = hello(&log)
    else {
        unreachable!()
    };
    let bytes = hello(&log).encode().unwrap();
    assert_eq!(bytes[33], u8::try_from(real.len() + 1).unwrap());
    assert_eq!(bytes.len(), 34 + 32 * (real.len() + 1));
    let mark = OpId(bytes[bytes.len() - 32..].try_into().unwrap());
    assert!(!real.contains(&mark));
    let mut with_mark = real.clone();
    with_mark.push(mark);
    assert_eq!(bytes, levelless_hello(mine, &with_mark));
    assert_eq!(log.missing_for(&[mark]).len(), log.missing_for(&[]).len());
    // `Done` keeps its older shape, and so does the roster an older build
    // sends, read with no levels.
    assert_eq!(
        Message::Done { digest: [9; 32] }.encode().unwrap().len(),
        33
    );
    let mut members = vec![6, 0, 1];
    members.extend_from_slice(&[5; 32]);
    assert_eq!(
        Message::decode(&members).unwrap(),
        Message::Members(vec![MemberId([5; 32])])
    );
}

#[test]
fn the_digest_ignores_order_and_repeats() {
    let (a, b) = (OpId([1; 32]), OpId([2; 32]));
    assert_eq!(digest(&[a, b]), digest(&[b, a, b]));
    assert_ne!(digest(&[a]), digest(&[a, b]));
}

#[test]
fn logs_that_agree_answer_in_one_round_trip() {
    let founder = computer(1);
    let mut log = found(&founder);
    admit(&mut log, &founder, &computer(2));
    let mut other = copy(&log);
    assert!(exchange(&mut log, &mut other));
}

#[test]
fn a_log_behind_catches_up_and_one_ahead_hands_over() {
    let founder = computer(1);
    let mut ahead = found(&founder);
    let mut behind = copy(&ahead);
    admit(&mut ahead, &founder, &computer(2));
    admit(&mut ahead, &founder, &phone(3));
    assert!(!exchange(&mut behind, &mut ahead));
    assert_eq!(digest(behind.heads()), digest(ahead.heads()));
    admit(&mut behind, &founder, &computer(4));
    assert!(!exchange(&mut behind, &mut ahead));
    assert_eq!(behind.heads(), ahead.heads());
}

#[test]
fn diverged_logs_meet_with_what_each_lacks() {
    let (one, two) = (computer(1), computer(2));
    let mut left = found(&one);
    admit(&mut left, &one, &two);
    let mut right = copy(&left);
    admit(&mut left, &one, &computer(3));
    admit(&mut right, &two, &computer(4));
    admit(&mut right, &two, &phone(5));
    // What the right lacks is only the left's admission, not its history.
    let Message::Hello { locators, .. } = hello(&right) else {
        unreachable!()
    };
    assert_eq!(left.missing_for(&locators).len(), 1);
    assert!(!exchange(&mut left, &mut right));
    assert_eq!(left.heads(), right.heads());
    assert!(exchange(&mut right, &mut left));
}

#[test]
fn nothing_to_send_is_one_last_empty_frame() {
    let founder = computer(1);
    let log = found(&founder);
    let Message::Hello { locators, .. } = hello(&log) else {
        unreachable!()
    };
    assert_eq!(
        batches(&log, &locators),
        vec![Message::Ops {
            ops: Vec::new(),
            last: true
        }]
    );
}

#[test]
fn every_member_ranks_the_anchor_alike_and_a_leaver_moves_no_one_ahead() {
    let fleet = FleetId([4; 32]);
    let members: Vec<MemberId> = (1..=20).map(|seed| computer(seed).id()).collect();
    let ranked = rank(fleet, members.clone());
    assert_eq!(ranked.len(), 20);
    assert_eq!(rank(fleet, members.iter().rev().copied()), ranked);
    let gone = ranked[3];
    let after = rank(
        fleet,
        members.iter().copied().filter(|member| *member != gone),
    );
    assert_eq!(after[..3], ranked[..3]);
    assert_eq!(after[3..], ranked[4..]);
    // Another fleet ranks the same computers another way.
    assert_ne!(rank(FleetId([5; 32]), members), ranked);
}

#[test]
fn hello_and_done_read_past_fields_a_later_build_adds() {
    let hello = Message::Hello {
        digest: [7; 32],
        level: 1,
        locators: vec![OpId([1; 32])],
    };
    let done = Message::Done { digest: [9; 32] };
    for message in [hello, done] {
        let mut extended = message.encode().unwrap();
        extended.extend_from_slice(&[1, 2, 3]);
        assert_eq!(Message::decode(&extended).unwrap(), message);
    }
}
