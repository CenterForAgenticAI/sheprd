//! The steps both transports share, in one place so QUIC and the WebSocket
//! fallback cannot drift apart: admitting a listener, applying what it
//! says about who may dial, and taking a dial from proof to accepted peer.
//! Each step counts its outcome and answers with a wire [`Status`].

use crate::{
    RouteId,
    bucket::Outcome,
    hub::{Accepted, DialRefusal, Hub, ListenRefusal, Registration, Session, Waiting},
    metrics::{AuthFailure, Dial, Fault, Listen, Offense, RateLimited, Refusal, Stage},
    route::prove,
    wire::{Key, Message, Status},
};
#[cfg(feature = "quic-server")]
use crate::{
    hub::snapshots::{DeleteOutcome, StaticReservation},
    wire::{DeleteToken, InvitationId},
};
use std::{net::IpAddr, sync::Arc, time::Duration};
use tokio::time::{Instant, timeout};

fn warn_proof() {
    static WARN: std::sync::Once = std::sync::Once::new();
    WARN.call_once(|| {
        tracing::warn!("proof refused; check --public-host against the name WebSocket clients sign")
    });
}

/// Checks a listen request: the address's rate, the token, and the proof
/// over `signed`; then registers the listener. `token` is empty when none
/// was given.
pub fn listen(
    hub: &Arc<Hub>,
    address: IpAddr,
    token: &[u8],
    key: &[u8],
    signature: &[u8],
    signed: &[u8],
) -> Result<Registration, Status> {
    // Each refusal counts its outcome and, when the caller was at fault,
    // an offense toward a ban.
    let refuse = |status, outcome, offense: Option<Offense>| {
        hub.metrics.listen(outcome);
        if let Some(offense) = offense {
            hub.offend(address, offense);
        }
        status
    };
    if let Some(offense) = limited(hub.allow_listen(address)) {
        return Err(refuse(Status::Limited, Listen::Limited, offense));
    }
    let Some(admitted) = hub.access.admit((!token.is_empty()).then_some(token)) else {
        hub.metrics.signals.auth_failed(AuthFailure::ListenToken);
        return Err(refuse(Status::Forbidden, Listen::Forbidden, None));
    };
    let Ok(route) = prove(key, signature, signed) else {
        warn_proof();
        hub.metrics.signals.auth_failed(AuthFailure::ListenProof);
        return Err(refuse(Status::Refused, Listen::BadProof, None));
    };
    let registration =
        hub.register_with(route, address, admitted)
            .map_err(|refusal| match refusal {
                ListenRefusal::Banned | ListenRefusal::Full => {
                    hub.metrics.signals.refused(match refusal {
                        ListenRefusal::Banned => Refusal::Banned,
                        _ => Refusal::ListenersTotal,
                    });
                    refuse(Status::Full, Listen::Full, None)
                }
                ListenRefusal::Revoked => {
                    hub.metrics.signals.auth_failed(AuthFailure::ListenToken);
                    refuse(Status::Forbidden, Listen::Forbidden, None)
                }
                ListenRefusal::TooMany => {
                    hub.metrics.signals.refused(Refusal::ListenersPerAddress);
                    refuse(Status::TooMany, Listen::Full, Some(Offense::Limited))
                }
            })?;
    hub.metrics.listen(Listen::Ready);
    Ok(registration)
}

/// What a rate limit's `outcome` costs the caller: nothing when allowed
/// (`None`); otherwise the refusal, with an offense only when the caller
/// went too fast, not when the limiter was full of others.
fn limited(outcome: Outcome) -> Option<Option<Offense>> {
    match outcome {
        Outcome::Allowed => None,
        Outcome::Limited => Some(Some(Offense::Limited)),
        Outcome::Full => Some(None),
    }
}

/// Applies what a listener says about who may dial it, or an invitation it
/// asks the relay to hold, unless it says too much too fast.
pub fn apply(hub: &Arc<Hub>, registration: &Registration, message: Message) -> Status {
    if !registration.allow_message() {
        hub.metrics
            .signals
            .rate_limited(RateLimited::ListenerMessage);
        hub.offend(registration.address, Offense::Limited);
        return Status::Limited;
    }
    match message {
        Message::DialKeys(keys) => {
            registration.set_dial_keys(&keys);
            Status::Ok
        }
        Message::PairingKey { key, seconds } => {
            let lifetime = Duration::from_secs(u64::from(seconds));
            if registration.add_pairing_key(key, lifetime) {
                Status::Ok
            } else {
                Status::TooMany
            }
        }
        Message::Invitation { .. } | Message::Card { .. } if !hub.share_viewer => {
            Status::Unsupported
        }
        Message::Invitation {
            id,
            seconds,
            sealed,
        } => {
            let lifetime = Duration::from_secs(u64::from(seconds));
            if registration.add_invitation(id, sealed, lifetime) {
                Status::Ok
            } else {
                Status::TooMany
            }
        }
        Message::Card { id, seconds, png } => {
            let lifetime = Duration::from_secs(u64::from(seconds));
            if registration.add_card(id, png, lifetime) {
                Status::Ok
            } else {
                Status::TooMany
            }
        }
        Message::Web(on) => registration.set_web(on),
        Message::Refusals(on) => registration.set_refusals(on),
        Message::AcmeTxt(value) => registration.set_acme(value),
    }
}

/// Takes a dial from its proof to an open session: checks the address's
/// rate and the proof over `signed`, waits for the listener, and opens the
/// session if the key is still allowed. A key the listener does not allow,
/// or revoked while the dial waited, answers `Offline`, exactly as no
/// listener would.
pub async fn dial(
    hub: &Arc<Hub>,
    address: IpAddr,
    route: RouteId,
    key: &Key,
    signature: &[u8],
    signed: &[u8],
) -> Result<(Accepted, Session), Status> {
    let arrived = Instant::now();
    let signals = &hub.metrics.signals;
    let refuse = |status, outcome, offense: Option<Offense>| {
        hub.metrics.dial(outcome);
        if outcome == Dial::Limited {
            signals.rate_limited(RateLimited::Dial);
        }
        if let Some(offense) = offense {
            hub.offend(address, offense);
        }
        status
    };
    // Past the dial rate, a private relay still lets through a dial that
    // proves a key the computer named among its devices: its owners'
    // devices reconnecting together are not a flood, so they are only
    // logged. The key is looked up before its proof is checked, so a
    // stranger past the rate costs no cryptography, and a pairing key, an
    // invitation rather than a device, never gets this room. Any other dial
    // past it answers `Limited`, whatever it would have answered. Only its
    // timing differs: a named key's forged proof is refused one signature
    // check later, which could confirm to a caller who already holds both a
    // route and a device's public key that they belong together. That is
    // the price of sparing the relay that check for every other caller.
    let over = limited(hub.allow_dial(address));
    if let Some(offense) = over
        && !(hub.access.requires_token()
            && hub.names_dial_key(route, key)
            && hub.may_prove_past_rate(address))
    {
        if hub.access.requires_token() && offense.is_some() {
            hub.refused_past_rate(address);
        }
        return Err(refuse(Status::Limited, Dial::Limited, offense));
    }
    // Past the rate, every refusal costs what the rate alone costs: were a
    // named key's forged proof to earn ban points, the ban closing the
    // caller's connection would tell it the key was named.
    let unproven = |status, outcome, offense: Option<Offense>| match over {
        Some(limit) => {
            // Only a caller that went too fast itself spends; one refused
            // because the limiter was full of others did nothing wrong.
            if limit.is_some() {
                hub.refused_past_rate(address);
            }
            refuse(Status::Limited, Dial::Limited, limit)
        }
        None => refuse(status, outcome, offense),
    };
    if prove(key, signature, signed).is_err() {
        warn_proof();
        signals.auth_failed(AuthFailure::DialProof);
        return Err(unproven(Status::Offline, Dial::Unauthorized, None));
    }
    let waiting = match hub.dial(route, *key, address) {
        Ok(Ok(waiting)) => {
            if over.is_some() {
                hub.owner_burst();
            }
            waiting
        }
        // Neither an empty route nor a key the listener did not name costs
        // a point: they must cost the same, as they answer the same, so a
        // caller's ban cannot reveal whether a computer is online; and a
        // phone retrying while its computer is off must not get its
        // household banned. The dial rate limit catches a flood of either.
        Ok(Err(DialRefusal::Offline)) => {
            return Err(unproven(Status::Offline, Dial::Offline, None));
        }
        Ok(Err(DialRefusal::Unauthorized)) => {
            signals.auth_failed(AuthFailure::DialKey);
            return Err(unproven(Status::Offline, Dial::Unauthorized, None));
        }
        Ok(Err(DialRefusal::Busy)) => {
            return Err(unproven(Status::Busy, Dial::Busy, None));
        }
        Err(error) => {
            tracing::error!(error = ?error, "could not allocate a relay session id");
            signals.fault(Fault::Random);
            return Err(unproven(Status::Busy, Dial::Busy, None));
        }
    };
    settle(hub, waiting, arrived).await
}

/// Dials `route` for a webhook with the key its address stands for
/// ([`crate::hooks`]), which the relay derived itself, so there is no proof
/// to check. The session counts against the computer that asked for the
/// webhook, never against the sender, whose address many computers share.
/// What it carries is no transfer of the computer's: it did not send it.
pub async fn deliver(
    hub: &Arc<Hub>,
    route: RouteId,
    key: &Key,
) -> Result<(Accepted, Session), Status> {
    let arrived = Instant::now();
    let refuse = |status, outcome| {
        hub.metrics.dial(outcome);
        status
    };
    let Some(address) = hub.naming(route, key) else {
        return Err(refuse(Status::Offline, Dial::Offline));
    };
    match hub.dial(route, *key, address) {
        Ok(Ok(mut waiting)) => {
            waiting.slot.hook = true;
            settle(hub, waiting, arrived).await
        }
        Ok(Err(DialRefusal::Busy)) => Err(refuse(Status::Busy, Dial::Busy)),
        Ok(Err(DialRefusal::Offline | DialRefusal::Unauthorized)) => {
            Err(refuse(Status::Offline, Dial::Offline))
        }
        Err(error) => {
            tracing::error!(error = ?error, "could not allocate a relay session id");
            hub.metrics.signals.fault(Fault::Random);
            Err(refuse(Status::Busy, Dial::Busy))
        }
    }
}

/// Waits for the listener to take the dial `waiting`, which came at
/// `arrived`, and opens its session if the key is still allowed.
async fn settle(
    hub: &Arc<Hub>,
    waiting: Waiting,
    arrived: Instant,
) -> Result<(Accepted, Session), Status> {
    let signals = &hub.metrics.signals;
    let refuse = |status, outcome| {
        hub.metrics.dial(outcome);
        status
    };
    let accepted = match timeout(hub.limits.accept_timeout, waiting.accepted).await {
        Ok(Ok(accepted)) => accepted,
        Ok(Err(_)) => return Err(refuse(Status::Busy, Dial::Busy)),
        Err(_) => {
            signals.timed_out(Stage::Accept);
            return Err(refuse(Status::Timeout, Dial::Timeout));
        }
    };
    drop(waiting.pending);
    let Some(session) = hub.open(waiting.slot) else {
        // Revoked while it waited: the device may not know yet.
        signals.auth_failed(AuthFailure::DialKey);
        return Err(refuse(Status::Offline, Dial::Unauthorized));
    };
    hub.metrics.dial(Dial::Spliced);
    signals.session_ready(arrived.elapsed());
    Ok((accepted, session))
}

/// Validates a static snapshot publish header and reserves per-IP, wide-block,
/// and global snapshot quota before reading the payload bytes.
#[cfg(feature = "quic-server")]
#[allow(clippy::too_many_arguments)]
pub fn check_publish_static(
    hub: &Arc<Hub>,
    address: IpAddr,
    token: &[u8],
    id: InvitationId,
    seconds: u32,
    payload_len: usize,
    card_id: Option<InvitationId>,
    card_len: usize,
) -> Result<StaticReservation, Status> {
    if let Some(offense) = limited(hub.allow_static_publish(address)) {
        if let Some(offense) = offense {
            hub.offend(address, offense);
        }
        return Err(Status::Limited);
    }
    if hub
        .access
        .admit((!token.is_empty()).then_some(token))
        .is_none()
    {
        hub.metrics.signals.auth_failed(AuthFailure::ListenToken);
        return Err(Status::Forbidden);
    }
    let max_secs = hub.static_share_max_secs();
    if max_secs == 0 || seconds == 0 || seconds > max_secs {
        return Err(Status::Refused);
    }
    let total = payload_len.saturating_add(card_len);
    hub.reserve_static(address, id, card_id, total)
        .ok_or(Status::TooMany)
}

/// Validates and performs an owner-authenticated early deletion of a static
/// snapshot (and its card).
#[cfg(feature = "quic-server")]
pub fn delete_static(
    hub: &Arc<Hub>,
    address: IpAddr,
    token: &[u8],
    id: &InvitationId,
    delete_token: &DeleteToken,
) -> Status {
    if let Some(offense) = limited(hub.allow_static_publish(address)) {
        if let Some(offense) = offense {
            hub.offend(address, offense);
        }
        return Status::Limited;
    }
    if hub
        .access
        .admit((!token.is_empty()).then_some(token))
        .is_none()
    {
        hub.metrics.signals.auth_failed(AuthFailure::ListenToken);
        return Status::Forbidden;
    }
    match hub.delete_static(id, delete_token) {
        DeleteOutcome::Deleted => Status::Ok,
        DeleteOutcome::NotFound => Status::Offline,
        DeleteOutcome::Denied => {
            hub.metrics.signals.auth_failed(AuthFailure::DeleteToken);
            hub.offend(address, Offense::BadProof);
            Status::Refused
        }
    }
}
