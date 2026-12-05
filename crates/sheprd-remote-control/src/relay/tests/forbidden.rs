//! A missing or rejected listen token stops retrying instead of earning an
//! automatic IP ban on a private relay, and a ban's remaining duration is
//! honored before retrying.

use super::super::listen::{NextAttempt, next_attempt};
use super::*;
use sheprd_relay::ban::{Ban, BanReason};
use sheprd_relay::wire::Status as WireStatus;

#[test]
fn forbidden_stops_retrying_and_ban_honors_remaining_time() {
    let base = Duration::from_secs(2);
    assert_eq!(
        next_attempt(
            &Error::Client(client::Error::Refused(WireStatus::Forbidden)),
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
