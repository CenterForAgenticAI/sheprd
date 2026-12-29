//! The QUIC protocol's binary requests and messages: exact encodings,
//! partial reads, and malformed input.

use super::{public, signing_key};
use crate::{
    RouteId,
    wire::{
        MAX_DIAL_KEYS, MAX_INVITATION, MAX_INVITATION_SECS, MAX_MESSAGE, MAX_PAIRING_SECS,
        MAX_REQUEST, MAX_SMALL_MESSAGE, Malformed, Message, Parse, Request, Status,
    },
};

fn listen(token: &[u8]) -> Request {
    Request::Listen {
        key: [2; 33],
        signature: [7; 64],
        token: token.to_vec(),
    }
}

#[test]
fn a_dial_is_its_kind_route_key_and_signature() {
    let route = RouteId::of(signing_key(1).verifying_key());
    let dial = Request::Dial {
        key: public(&signing_key(2)),
        route,
        signature: [9; 64],
    };
    let bytes = dial.encode().unwrap();
    assert_eq!(bytes.len(), 130);
    assert_eq!(bytes[0], 0x02);
    assert_eq!(&bytes[1..33], route.as_bytes());
    assert_eq!(Request::parse(&bytes), Ok(Parse::Done(dial, 130)));
    assert_eq!(Request::parse(&bytes[..40]), Ok(Parse::Need(130)));
}

#[test]
fn a_listen_round_trips_with_and_without_a_token() {
    for token in [&b""[..], b"secret", &[9; 255]] {
        let request = listen(token);
        let bytes = request.encode().unwrap();
        assert_eq!(bytes.len(), 99 + token.len());
        assert_eq!(
            Request::parse(&bytes),
            Ok(Parse::Done(request, bytes.len()))
        );
    }
    assert_eq!(listen(&[0; 255]).encode().unwrap().len(), MAX_REQUEST);
    assert_eq!(listen(&[0; 256]).encode(), Err(Malformed::Token));
}

#[test]
fn partial_bytes_ask_for_exactly_what_is_missing() {
    let bytes = listen(b"abc").encode().unwrap();
    assert_eq!(Request::parse(&[]), Ok(Parse::Need(1)));
    assert_eq!(Request::parse(&bytes[..1]), Ok(Parse::Need(99)));
    assert_eq!(Request::parse(&bytes[..99]), Ok(Parse::Need(102)));
    assert_eq!(Request::parse(&bytes[..101]), Ok(Parse::Need(102)));
    // Bytes after a request are the session's, never part of it.
    let mut longer = bytes.clone();
    longer.extend_from_slice(b"session bytes");
    assert_eq!(
        Request::parse(&longer),
        Ok(Parse::Done(listen(b"abc"), bytes.len()))
    );
}

#[test]
fn dial_keys_round_trip_up_to_their_limit() {
    for count in [0, 1, MAX_DIAL_KEYS] {
        let keys = (0..count).map(|index| [index as u8; 33]).collect();
        let message = Message::DialKeys(keys);
        let bytes = message.encode().unwrap();
        assert_eq!(bytes.len(), 2 + 33 * count);
        assert_eq!(
            Message::parse(&bytes),
            Ok(Parse::Done(message, bytes.len()))
        );
    }
    assert_eq!(Message::parse(&[0x20, 3, 1, 2]), Ok(Parse::Need(2 + 99)));
    let too_many = Message::DialKeys(vec![[0; 33]; MAX_DIAL_KEYS + 1]);
    assert_eq!(too_many.encode(), Err(Malformed::Keys));
    assert_eq!(Message::parse(&[0x20, 65]), Err(Malformed::Keys));
    assert_eq!(
        Message::DialKeys(vec![[0; 33]; MAX_DIAL_KEYS])
            .encode()
            .unwrap()
            .len(),
        2 + 33 * MAX_DIAL_KEYS
    );
}

#[test]
fn a_pairing_key_carries_its_lifetime() {
    let message = Message::PairingKey {
        key: [4; 33],
        seconds: 120,
    };
    let bytes = message.encode().unwrap();
    assert_eq!(bytes.len(), 36);
    assert_eq!(&bytes[34..], &120u16.to_be_bytes());
    assert_eq!(Message::parse(&bytes), Ok(Parse::Done(message, 36)));
    for seconds in [0, MAX_PAIRING_SECS + 1] {
        let message = Message::PairingKey {
            key: [4; 33],
            seconds,
        };
        assert_eq!(message.encode(), Err(Malformed::Lifetime));
        let mut bytes = vec![0x21];
        bytes.extend_from_slice(&[4; 33]);
        bytes.extend_from_slice(&seconds.to_be_bytes());
        assert_eq!(Message::parse(&bytes), Err(Malformed::Lifetime));
    }
}

#[test]
fn an_invitation_carries_its_id_lifetime_and_sealed_bytes() {
    let message = Message::Invitation {
        id: [9; 16],
        seconds: 600,
        sealed: vec![7; 300],
    };
    let bytes = message.encode().unwrap();
    assert_eq!(bytes.len(), 21 + 300);
    assert_eq!(&bytes[..17], &[[0x22].as_slice(), &[9; 16]].concat());
    assert_eq!(Message::parse(&bytes[..10]), Ok(Parse::Need(21)));
    assert_eq!(Message::parse(&bytes[..21]), Ok(Parse::Need(321)));
    assert_eq!(Message::parse(&bytes), Ok(Parse::Done(message, 321)));
    let longest = Message::Invitation {
        id: [9; 16],
        seconds: MAX_INVITATION_SECS,
        sealed: vec![7; MAX_INVITATION],
    };
    assert_eq!(longest.encode().unwrap().len(), MAX_SMALL_MESSAGE);
    for (seconds, sealed, error) in [
        (0, 1, Malformed::Lifetime),
        (MAX_INVITATION_SECS + 1, 1, Malformed::Lifetime),
        (60, 0, Malformed::Invitation),
        (60, MAX_INVITATION + 1, Malformed::Invitation),
    ] {
        let message = Message::Invitation {
            id: [9; 16],
            seconds,
            sealed: vec![7; sealed],
        };
        assert_eq!(message.encode(), Err(error));
        let mut bytes = vec![0x22];
        bytes.extend_from_slice(&[9; 16]);
        bytes.extend_from_slice(&seconds.to_be_bytes());
        bytes.extend_from_slice(&u16::try_from(sealed).unwrap().to_be_bytes());
        assert_eq!(Message::parse(&bytes), Err(error));
    }
}

#[test]
fn unknown_kinds_are_refused() {
    for kind in [0x00, 0x05, 0x10, 0xff] {
        assert_eq!(Request::parse(&[kind]), Err(Malformed::Kind(kind)));
    }
    for kind in [0x01, 0x02, 0x27] {
        assert_eq!(Message::parse(&[kind]), Err(Malformed::Kind(kind)));
    }
}

#[test]
fn statuses_round_trip_and_unknown_bytes_are_none() {
    for byte in 0..=10 {
        assert_eq!(
            Status::from_byte(byte).map(|status| status as u8),
            Some(byte)
        );
    }
    assert_eq!(Status::from_byte(11), None);
}

#[test]
fn a_card_carries_its_png_with_a_four_byte_length() {
    use crate::wire::MAX_CARD;
    let message = Message::Card {
        id: [3; 16],
        seconds: 60,
        png: vec![8; 70_000],
    };
    let bytes = message.encode().unwrap();
    assert_eq!(bytes.len(), 23 + 70_000);
    assert_eq!(bytes[0], 0x23);
    assert_eq!(&bytes[19..23], &70_000u32.to_be_bytes());
    assert_eq!(Message::parse(&bytes[..23]), Ok(Parse::Need(70_023)));
    assert_eq!(Message::parse(&bytes), Ok(Parse::Done(message, 70_023)));
    let longest = Message::Card {
        id: [3; 16],
        seconds: 60,
        png: vec![8; MAX_CARD],
    };
    assert_eq!(longest.encode().unwrap().len(), MAX_MESSAGE);
    for (seconds, length, error) in [
        (0, 1, Malformed::Lifetime),
        (60, 0, Malformed::Card),
        (60, MAX_CARD + 1, Malformed::Card),
    ] {
        let mut bytes = vec![0x23];
        bytes.extend_from_slice(&[3; 16]);
        bytes.extend_from_slice(&u16::try_from(seconds).unwrap().to_be_bytes());
        bytes.extend_from_slice(&u32::try_from(length).unwrap().to_be_bytes());
        assert_eq!(Message::parse(&bytes), Err(error));
    }
}

#[test]
fn static_publish_and_delete_requests_round_trip_and_enforce_bounds() {
    use crate::wire::{MAX_CARD, MAX_STATIC_SHARE, MAX_STATIC_SHARE_SECS};

    let publish = Request::PublishStatic {
        id: [1; 16],
        seconds: 86_400,
        delete_hash: [2; 32],
        payload_len: 12_345,
        card_id: [3; 16],
        card_len: 4_096,
        token: b"secret-token".to_vec(),
    };
    let bytes = publish.encode().unwrap();
    assert_eq!(bytes[0], 0x03);
    assert!(bytes.len() <= MAX_REQUEST);
    assert_eq!(Request::parse(&bytes[..10]), Ok(Parse::Need(78)));
    assert_eq!(Request::parse(&bytes[..78]), Ok(Parse::Need(bytes.len())));
    assert_eq!(
        Request::parse(&bytes),
        Ok(Parse::Done(publish, bytes.len()))
    );

    let bad_lifetime = Request::PublishStatic {
        id: [1; 16],
        seconds: MAX_STATIC_SHARE_SECS + 1,
        delete_hash: [2; 32],
        payload_len: 10,
        card_id: [0; 16],
        card_len: 0,
        token: Vec::new(),
    };
    assert_eq!(bad_lifetime.encode(), Err(Malformed::Lifetime));

    let bad_payload = Request::PublishStatic {
        id: [1; 16],
        seconds: 60,
        delete_hash: [2; 32],
        payload_len: (MAX_STATIC_SHARE as u32) + 1,
        card_id: [0; 16],
        card_len: 0,
        token: Vec::new(),
    };
    assert_eq!(bad_payload.encode(), Err(Malformed::StaticShare));

    let bad_card = Request::PublishStatic {
        id: [1; 16],
        seconds: 60,
        delete_hash: [2; 32],
        payload_len: 10,
        card_id: [1; 16],
        card_len: 0,
        token: Vec::new(),
    };
    assert_eq!(bad_card.encode(), Err(Malformed::Card));

    let oversized_card = Request::PublishStatic {
        id: [1; 16],
        seconds: 60,
        delete_hash: [2; 32],
        payload_len: 10,
        card_id: [1; 16],
        card_len: (MAX_CARD as u32) + 1,
        token: Vec::new(),
    };
    assert_eq!(oversized_card.encode(), Err(Malformed::Card));

    let delete = Request::DeleteStatic {
        id: [4; 16],
        delete_token: [5; 32],
        token: b"secret-token".to_vec(),
    };
    let bytes = delete.encode().unwrap();
    assert_eq!(bytes[0], 0x04);
    assert!(bytes.len() <= MAX_REQUEST);
    assert_eq!(Request::parse(&bytes[..10]), Ok(Parse::Need(50)));
    assert_eq!(Request::parse(&bytes), Ok(Parse::Done(delete, bytes.len())));
}

#[test]
fn refusal_notices_round_trip_and_reject_other_flags() {
    for on in [false, true] {
        let bytes = Message::Refusals(on).encode().unwrap();
        assert_eq!(bytes, [0x26, u8::from(on)]);
        assert_eq!(
            Message::parse(&bytes).unwrap(),
            Parse::Done(Message::Refusals(on), 2)
        );
    }
    assert_eq!(Message::parse(&[0x26]).unwrap(), Parse::Need(2));
    assert_eq!(Message::parse(&[0x26, 2]), Err(Malformed::Web));
}

#[test]
fn a_refused_notice_is_its_kind_key_and_count() {
    let refused = crate::wire::Refused {
        key: public(&signing_key(9)),
        count: 0x0102_0304,
    };
    let bytes = refused.encode();
    assert_eq!(bytes[0], crate::wire::REFUSED);
    assert_eq!(&bytes[bytes.len() - 4..], [1, 2, 3, 4]);
    let rest: [u8; crate::wire::REFUSED_LEN] = bytes[1..].try_into().unwrap();
    assert_eq!(crate::wire::Refused::decode(&rest), refused);
}

#[test]
fn a_key_fingerprint_is_eight_stable_characters() {
    let key = public(&signing_key(9));
    let fingerprint = crate::wire::key_fingerprint(&key);
    assert_eq!(fingerprint.len(), 8);
    assert_eq!(fingerprint, crate::wire::key_fingerprint(&key));
    assert_ne!(
        fingerprint,
        crate::wire::key_fingerprint(&public(&signing_key(10)))
    );
}
