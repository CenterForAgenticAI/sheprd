//! One relay: connect over QUIC, listen on the agent's route, name the
//! dial keys of the desktops and members admitted, and hand each dial to
//! [`crate::serve`]; reconnect with backoff when anything breaks.

use crate::{Error, Result, agent::Agent, agent::Relay, serve, status::RelayState};
use sheprd_relay::client::{self, Listener};
use std::{sync::Arc, time::Duration};
use tokio::sync::watch;

/// Reconnects wait this long at first, doubling to [`LONGEST`].
const FIRST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(60);
/// Longest wait honored from a relay's ban duration.
const MAX_BAN_WAIT: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NextAttempt {
    Wait(Duration),
    Stop,
}

/// Decides when (or whether) to retry after a failed listen attempt.
/// An authenticated `Status::Forbidden` from the QUIC server stops retrying so
/// a rejected listen token cannot earn automatic IP bans on a private relay.
/// `ListenTokenRequired` from `/v1/info` stays retryable at [`LONGEST`] without
/// dialing QUIC, so a transient or forged `/v1/info` cannot permanently silence
/// the agent.
pub(crate) fn next_attempt(error: &Error, wait: Duration) -> NextAttempt {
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

/// Keeps listening on `relay` until `stopped`.
pub(crate) async fn run(agent: Arc<Agent>, relay: Relay, mut stopped: watch::Receiver<bool>) {
    let mut wait = FIRST;
    loop {
        agent.set_state(&relay.endpoint, RelayState::Connecting);
        let result = tokio::select! {
            result = session(&agent, &relay, &mut wait) => result,
            _ = stopped.wait_for(|stop| *stop) => return,
        };
        let delay = match result {
            Ok(()) => wait,
            Err(error) => {
                tracing::warn!(relay = %relay.endpoint, error = %error, "relay listening failed");
                agent.set_state(
                    &relay.endpoint,
                    RelayState::Failed {
                        error: crate::error::chain(&error),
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
        // Jitter, so a relay restarting does not see every agent at once.
        let jitter = Duration::from_millis(u64::from(random_byte()) * 4);
        tokio::select! {
            () = tokio::time::sleep(delay + jitter) => {}
            _ = stopped.wait_for(|stop| *stop) => return,
        }
        wait = (wait * 2).min(LONGEST);
    }
}

fn random_byte() -> u8 {
    let mut byte = [0];
    let _ = getrandom::fill(&mut byte);
    byte[0]
}

/// One connection's life: listen, name keys, serve dials, until it ends.
async fn session(agent: &Arc<Agent>, relay: &Relay, wait: &mut Duration) -> Result<()> {
    let connection = client::reach_listen(&relay.endpoint, None, !relay.token.is_empty()).await?;
    let mut listener = Listener::listen(connection, &agent.keys.route, &relay.token).await?;
    let mut admitted = agent.admitted();
    let keys = admitted.borrow_and_update().dial_keys();
    listener.set_dial_keys(keys).await?;
    agent.set_state(&relay.endpoint, RelayState::Listening);
    tracing::info!(relay = %relay.endpoint, "listening on a relay");
    // Listening worked: the next failure starts the backoff over.
    *wait = FIRST;
    loop {
        tokio::select! {
            // Only taking the stream waits here, which is cancel-safe: its
            // header is read in the session's own task, so a change to who
            // is admitted never drops a dial half read.
            pending = listener.next_stream() => {
                tokio::spawn(serve::session(Arc::clone(agent), pending?, listener.route()));
            }
            changed = admitted.changed() => {
                if changed.is_err() {
                    return Ok(());
                }
                let keys = admitted.borrow_and_update().dial_keys();
                listener.set_dial_keys(keys).await?;
            }
            error = listener.closed() => return Err(error.into()),
        }
    }
}
