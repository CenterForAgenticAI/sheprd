//! Retry policy for `sheprd-relay-agent` relay listeners: a rejected listen
//! token must stop retrying rather than escalating to a relay IP ban.

use crate::{
    Error,
    listen::{NextAttempt, next_attempt},
};
use sheprd_relay::{
    ban::{Ban, BanReason},
    client,
    wire::Status,
};
use std::time::Duration;

#[test]
fn forbidden_stops_retrying_and_ban_honors_remaining_time() {
    let base = Duration::from_secs(2);
    assert_eq!(
        next_attempt(
            &Error::Client(client::Error::Refused(Status::Forbidden)),
            base
        ),
        NextAttempt::Stop
    );
    assert_eq!(
        next_attempt(&Error::Client(client::Error::ListenTokenRequired), base),
        NextAttempt::Wait(Duration::from_secs(60))
    );
    assert_eq!(
        next_attempt(&Error::Client(client::Error::Replaced), base),
        NextAttempt::Wait(Duration::from_secs(60))
    );
    assert_eq!(
        next_attempt(
            &Error::Client(client::Error::Banned(Ban {
                reason: Some(BanReason::BadProof),
                remaining: Some(Duration::from_secs(600)),
            })),
            base
        ),
        NextAttempt::Wait(Duration::from_secs(600))
    );
    assert_eq!(
        next_attempt(&Error::Client(client::Error::NoQuic), base),
        NextAttempt::Wait(base)
    );
}
