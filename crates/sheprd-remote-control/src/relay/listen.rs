//! One relay: connect over QUIC, listen on this computer's route, name the
//! paired devices' dial keys, and hand each dial to [`super::serve`];
//! reconnect with backoff when anything breaks.

use super::{Error, Relays, Result, Served, Status, serve};
use crate::web::Shared;
use sheprd_relay::{
    Endpoint,
    client::{self, Listener},
    wire::{Key, MAX_DIAL_KEYS},
};
use std::{sync::Arc, time::Duration};
use tokio::sync::watch;

/// Reconnects wait this long at first, doubling to [`LONGEST`].
const FIRST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(60);
/// Longest wait honored from a relay's ban duration.
const MAX_BAN_WAIT: Duration = Duration::from_secs(24 * 60 * 60);
/// How often a listening relay's round trip is read again.
const RTT_EVERY: Duration = Duration::from_secs(30);

/// What the retry loop does after `session` returns an error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum NextAttempt {
    /// Wait this long before trying again.
    Wait(Duration),
    /// Stop retrying until this listener is replaced (for example, when its
    /// listen token is updated or the daemon restarts).
    Stop,
}

/// Decides when (or whether) to retry after a failed listen attempt.
///
/// An authenticated `Status::Forbidden` from the pinned QUIC server stops
/// retrying: the relay counts each refused listen token as a `BadProof` strike,
/// so periodic retries would escalate to a 24-hour IP ban for every host on
/// the same NAT. Updating the token replaces this listener and tries again.
///
/// [`client::Error::ListenTokenRequired`] comes from the unpinned HTTPS
/// `/v1/info` pre-check before dialing QUIC; it stays retryable at [`LONGEST`]
/// so a forged or transient `/v1/info` response cannot permanently stop a
/// listener, while an honest private relay receives zero QUIC dials or strikes.
pub(super) fn next_attempt(error: &Error, wait: Duration) -> NextAttempt {
    match error {
        Error::Client(client::Error::Refused(sheprd_relay::wire::Status::Forbidden)) => {
            NextAttempt::Stop
        }
        Error::Client(client::Error::ListenTokenRequired | client::Error::Replaced) => {
            NextAttempt::Wait(LONGEST)
        }
        Error::Client(client::Error::Banned(ban)) => {
            let delay = ban.remaining.unwrap_or(LONGEST).clamp(FIRST, MAX_BAN_WAIT);
            NextAttempt::Wait(delay)
        }
        _ => NextAttempt::Wait(wait),
    }
}

/// Keeps listening on `endpoint` until `stopped`.
pub(super) async fn run(
    relays: Arc<Relays>,
    endpoint: Endpoint,
    served: Served,
    mut stopped: watch::Receiver<bool>,
) {
    let mut wait = FIRST;
    loop {
        let result = tokio::select! {
            result = session(&relays, &endpoint, &served, &mut wait) => result,
            _ = stopped.wait_for(|stop| *stop) => {
                relays.set_rtt(&endpoint, None);
                relays.set_install_links(&endpoint, None);
                return;
            }
        };
        relays.set_rtt(&endpoint, None);
        relays.set_install_links(&endpoint, None);
        let delay = match result {
            Ok(()) => wait,
            Err(error) => {
                tracing::warn!(relay = %endpoint, error = %error, "relay listening failed");
                relays.set_status(
                    &endpoint,
                    Status::Failed {
                        error: error.to_string(),
                    },
                );
                match next_attempt(&error, wait) {
                    NextAttempt::Stop => {
                        let _ = stopped.wait_for(|stop| *stop).await;
                        return;
                    }
                    NextAttempt::Wait(delay) => delay,
                }
            }
        };
        // Jitter, so a relay restarting does not see every computer at once.
        let jitter = Duration::from_millis(u64::from(rand_byte()) * 4);
        tokio::select! {
            () = tokio::time::sleep(delay + jitter) => {}
            _ = stopped.wait_for(|stop| *stop) => return,
        }
        wait = (wait * 2).min(LONGEST);
    }
}

fn rand_byte() -> u8 {
    let mut byte = [0];
    let _ = getrandom::fill(&mut byte);
    byte[0]
}

/// One connection's life: listen, name keys, serve dials, until it ends.
async fn session(
    relays: &Arc<Relays>,
    endpoint: &Endpoint,
    served: &Served,
    wait: &mut Duration,
) -> Result<()> {
    let state = &served.state;
    let token = relays.token(endpoint);
    let token = token
        .as_ref()
        .map_or(&[][..], |token| token.expose().as_bytes());
    let (connection, info) =
        client::reach_listen_info(endpoint, relays.pin(endpoint), !token.is_empty()).await?;
    let mut listener = Listener::listen(connection, &relays.keys.route, token).await?;
    let mut changed = relays.changed.subscribe();
    let mut pairing = relays.pairing_changed.subscribe();
    let mut revoked = state.auth().watch_revocations();
    let keys = dial_keys(relays, state);
    listener.set_dial_keys(keys.clone()).await?;
    add_pairing(relays, &mut listener).await;
    if info.install_links {
        relays.set_install_keys(endpoint, keys);
    } else {
        relays.set_install_links(endpoint, Some(false));
    }
    let static_max = info
        .static_share_max_secs
        .filter(|&secs| secs > 0 && info.share_viewer && info.websocket && info.quic.is_some());
    relays.set_static_max(endpoint, static_max);
    // The round trip first, so whoever sees `Listening` sees it too.
    relays.set_rtt(endpoint, Some(listener.rtt()));
    relays.set_status(endpoint, Status::Listening { rtt_ms: None });
    tracing::info!(relay = %endpoint, rtt = ?listener.rtt(), "listening on a relay");
    // Listening worked: the next failure starts the backoff over.
    *wait = FIRST;
    let mut measure = tokio::time::interval(RTT_EVERY);
    loop {
        tokio::select! {
            // Only taking the stream waits here, which is cancel-safe: its
            // header is read in its own task, so another event (the round
            // trip timer, new keys) never drops a dial half read.
            pending = listener.next_stream() => {
                let pending = pending?;
                let relays = Arc::clone(relays);
                let route = listener.route();
                let served = served.clone();
                tokio::spawn(async move {
                    match pending.incoming().await {
                        Ok(incoming) => serve::session(relays, incoming, route, served).await,
                        Err(error) => tracing::debug!(error = %error, "a relay dial ended before its header"),
                    }
                });
            }
            _ = changed.changed() => {
                let keys = dial_keys(relays, state);
                listener.set_dial_keys(keys.clone()).await?;
                if info.install_links {
                    relays.set_install_keys(endpoint, keys);
                }
            }
            _ = pairing.changed() => add_pairing(relays, &mut listener).await,
            _ = revoked.changed() => {
                let keys = dial_keys(relays, state);
                listener.set_dial_keys(keys.clone()).await?;
                if info.install_links {
                    relays.set_install_keys(endpoint, keys);
                }
            }
            _ = measure.tick() => relays.set_rtt(endpoint, Some(listener.rtt())),
            error = listener.closed() => return Err(Error::Client(error)),
        }
    }
}

/// Lets the open pairing dial through, if any. A relay refusing it (too
/// many at once) leaves listening as it was.
async fn add_pairing(relays: &Relays, listener: &mut Listener) {
    if let Some((key, seconds)) = relays.pairing_key()
        && let Err(error) = listener.add_pairing_key(key, seconds).await
    {
        tracing::warn!(error = %error, "a relay did not take the pairing key");
    }
}

/// Whether any paired device or fleet computer gave a dial key: only then
/// can anyone dial in, so only then is a relay worth listening on.
pub(super) fn any_dial_key(state: &Shared) -> bool {
    let paired = state.auth().devices().records().iter().any(|record| {
        record
            .relay
            .as_ref()
            .and_then(|keys| keys.dial_key())
            .is_some()
    });
    paired
        || state
            .fleet
            .as_ref()
            .is_some_and(|fleet| !crate::fleet::grants::dial_keys(fleet).is_empty())
}

/// The dial keys of every paired device that gave one, of the fleet's
/// other computers, and of the install links open now, within what a relay
/// takes.
fn dial_keys(relays: &Relays, state: &Shared) -> Vec<Key> {
    let (mut keys, left_out) = device_keys(state);
    // Links last only an hour and are few; they take what room is left.
    for key in relays.install_keys() {
        if keys.len() < MAX_DIAL_KEYS && !keys.contains(&key) {
            keys.push(key);
        }
    }
    if left_out > 0 {
        tracing::warn!(
            left_out,
            "more paired devices than a relay takes beside the fleet; some cannot dial in"
        );
    }
    keys
}

/// The dial keys of paired devices and the fleet's other computers, within
/// [`MAX_DIAL_KEYS`], and how many paired keys did not fit.
fn device_keys(state: &crate::web::State) -> (Vec<Key>, usize) {
    let paired: Vec<Key> = state
        .auth()
        .devices()
        .records()
        .iter()
        .filter_map(|record| record.relay.as_ref()?.dial_key())
        .collect();
    // The fleet's other computers, which reach SSH here or pass removals
    // (`crate::fleet`).
    let fleet = state
        .fleet
        .as_ref()
        .map(|fleet| crate::fleet::grants::dial_keys(fleet))
        .unwrap_or_default();
    combined(paired, fleet)
}

/// How many install links fit beside the devices' and fleet's dial keys.
pub(super) fn install_room(state: &crate::web::State) -> usize {
    MAX_DIAL_KEYS.saturating_sub(device_keys(state).0.len())
}

/// `paired` and `fleet` within [`MAX_DIAL_KEYS`], and how many paired
/// keys did not fit. The fleet's are kept first: there are at most
/// `MAX_COMPUTERS` of them, which every grant the fleet gives relies on,
/// and they never take the whole list, so paired devices keep the rest
/// in their order.
pub(super) fn combined(paired: Vec<Key>, fleet: Vec<Key>) -> (Vec<Key>, usize) {
    let mut keys: Vec<Key> = Vec::with_capacity(MAX_DIAL_KEYS);
    for key in fleet.into_iter().take(MAX_DIAL_KEYS) {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let mut left_out = 0;
    for key in paired {
        if keys.contains(&key) {
            continue;
        }
        if keys.len() < MAX_DIAL_KEYS {
            keys.push(key);
        } else {
            left_out += 1;
        }
    }
    (keys, left_out)
}
