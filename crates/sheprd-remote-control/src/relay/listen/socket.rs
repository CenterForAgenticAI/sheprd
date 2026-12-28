//! Listening over a relay's WebSocket API, on TCP 443, where QUIC does not
//! get through because the network blocks UDP. Paired devices and fleet
//! computers dial in as over QUIC, and webhooks a relay takes at its own name
//! come too. Web shares and install links stay on QUIC, so this tries it
//! again every [`QUIC_RETRY`] and gives way to it.

use super::{RelayHooks, WebFailure, dial_keys, reach};
use crate::control::WebShareState;
use crate::relay::{Error, Relays, Result, Served, Status, serve};
use sheprd_relay::{
    Endpoint,
    client::{self, Reached},
    client_ws::{Applied, Listener, ListenerConfig, ListenerStatus, Unreachable},
    endpoint::Info,
    socket::code,
    wire,
};
use std::{sync::Arc, time::Duration};

/// How often QUIC is tried again while listening over a WebSocket.
const QUIC_RETRY: Duration = if cfg!(test) {
    Duration::from_secs(1)
} else {
    Duration::from_secs(5 * 60)
};

/// Has `sheprd remote status` say a relay is listened on over a WebSocket,
/// until dropped.
pub(super) struct Shown<'a> {
    endpoint: &'a Endpoint,
    relays: &'a Relays,
}

impl<'a> Shown<'a> {
    pub(super) fn new(relays: &'a Relays, endpoint: &'a Endpoint) -> Self {
        relays.set_socket(endpoint, true);
        Self { endpoint, relays }
    }
}

impl Drop for Shown<'_> {
    fn drop(&mut self) {
        self.relays.set_socket(self.endpoint, false);
    }
}

/// Listens until QUIC gets through, and returns its connection, or until
/// the relay refuses this computer. Once it listened, a lost socket is
/// opened again by the listener itself, without waiting on QUIC first.
pub(super) async fn session(
    relays: &Arc<Relays>,
    endpoint: &Endpoint,
    served: &Served,
    wait: &mut Duration,
    info: &Info,
) -> Result<(quinn::Connection, Info)> {
    let state = &served.state;
    let mut config = ListenerConfig::new(endpoint.clone(), relays.keys.route.clone());
    config.token = relays
        .token(endpoint)
        .map(|token| token.expose().to_owned());
    let mut listener = Listener::spawn(config);
    let mut status = listener.status();
    let mut changed = relays.changed.subscribe();
    let mut pairing = relays.pairing_changed.subscribe();
    let mut revoked = state.auth().watch_revocations();
    loop {
        match standing(&status.borrow_and_update())? {
            Standing::Listening => break,
            Standing::Lost(reason) => return Err(Error::Socket(reason)),
            Standing::Connecting => {}
        }
        if status.changed().await.is_err() {
            return Err(client::Error::ListenEnded.into());
        }
    }
    let hooks = RelayHooks::start(relays, endpoint, info, share_off());
    let hooks_key = hooks.as_ref().map(|hooks| hooks.key);
    name_keys(relays, served, &listener, hooks_key).await?;
    add_pairing(relays, &listener).await;
    relays.set_install_links(endpoint, Some(false));
    relays.set_static_max(endpoint, None);
    relays.set_status(endpoint, Status::Listening { rtt_ms: None });
    tracing::info!(relay = %endpoint, "listening on a relay over a WebSocket: QUIC did not get through");
    *wait = super::FIRST;
    let _web = hooks
        .is_none()
        .then(|| web_share_off(relays, endpoint))
        .flatten();
    // Trying QUIC takes seconds where it is blocked: it runs beside the
    // listener, which keeps serving dials.
    let mut quic = std::pin::pin!(quic_again(relays, endpoint));
    loop {
        tokio::select! {
            incoming = listener.accept() => match incoming {
                Some(Ok(incoming)) => {
                    tokio::spawn(serve::session(
                        Arc::clone(relays),
                        endpoint.to_string(),
                        incoming.key,
                        incoming.session,
                        listener.route(),
                        served.clone(),
                    ));
                }
                Some(Err(error)) => tracing::debug!(error = %error, "could not accept a relay dial"),
                None => return Err(client::Error::ListenEnded.into()),
            },
            Ok(()) = status.changed() => {
                let now = standing(&status.borrow_and_update())?;
                match now {
                    Standing::Listening => {
                        relays.set_status(endpoint, Status::Listening { rtt_ms: None });
                    }
                    Standing::Connecting => {}
                    Standing::Lost(reason) => {
                        tracing::info!(relay = %endpoint, error = %reason, "lost a relay's WebSocket; opening it again");
                        relays.set_status(endpoint, Status::Failed {
                            error: Error::Socket(reason).to_string(),
                        });
                    }
                }
            }
            _ = changed.changed() => name_keys(relays, served, &listener, hooks_key).await?,
            _ = revoked.changed() => name_keys(relays, served, &listener, hooks_key).await?,
            _ = pairing.changed() => add_pairing(relays, &listener).await,
            reached = &mut quic => {
                tracing::info!(relay = %endpoint, "QUIC gets through to a relay again; leaving its WebSocket");
                return Ok(reached);
            }
        }
    }
}

/// Tries QUIC every [`QUIC_RETRY`] until it gets through.
async fn quic_again(relays: &Relays, endpoint: &Endpoint) -> (quinn::Connection, Info) {
    loop {
        tokio::time::sleep(QUIC_RETRY).await;
        if let Ok(Reached::Quic(connection, info)) = reach(relays, endpoint).await {
            return (connection, info);
        }
    }
}

/// What a listener's status means here.
#[derive(Debug)]
enum Standing {
    Connecting,
    Listening,
    /// Lost for now: the listener tries again by itself.
    Lost(Unreachable),
}

/// Fails when trying again soon would not help, or would earn a ban.
fn standing(status: &ListenerStatus) -> Result<Standing> {
    match status {
        ListenerStatus::Connecting => Ok(Standing::Connecting),
        ListenerStatus::Listening => Ok(Standing::Listening),
        ListenerStatus::Replaced => Err(client::Error::Replaced.into()),
        ListenerStatus::Stopped => Err(client::Error::ListenEnded.into()),
        ListenerStatus::Unreachable(
            reason @ (Unreachable::Banned
            | Unreachable::Protocol
            | Unreachable::Closed(Some(code::REFUSED))),
        ) => Err(Error::Socket(*reason)),
        ListenerStatus::Unreachable(reason) => Ok(Standing::Lost(*reason)),
    }
}

/// Names who may dial in. While the socket is lost, the listener keeps the
/// keys and names them once it is back. Install links stay on QUIC, so
/// their keys are left out.
async fn name_keys(
    relays: &Relays,
    served: &Served,
    listener: &Listener,
    hooks: Option<wire::Key>,
) -> Result<()> {
    let install = relays.install_keys();
    let mut keys = dial_keys(relays, &served.state, hooks);
    keys.retain(|key| !install.contains(key));
    match listener.set_dial_keys(keys).await {
        Ok(Applied::Queued | Applied::Answered(wire::Status::Ok)) => Ok(()),
        Ok(Applied::Answered(refused)) => Err(client::Error::Refused(refused).into()),
        Err(_) => Err(client::Error::ListenEnded.into()),
    }
}

/// Lets the open pairing dial through, if any. A relay refusing it leaves
/// listening as it was.
async fn add_pairing(relays: &Relays, listener: &Listener) {
    let Some((key, seconds)) = relays.pairing_key() else {
        return;
    };
    match listener.add_pairing_key(key, seconds).await {
        Ok(Applied::Queued | Applied::Answered(wire::Status::Ok)) => {}
        Ok(Applied::Answered(refused)) => {
            tracing::warn!(?refused, "a relay did not take the pairing key");
        }
        Err(error) => tracing::warn!(error = %error, "a relay did not take the pairing key"),
    }
}

/// Why the web share is off over a WebSocket.
fn share_off() -> WebShareState {
    WebShareState::Failed {
        url: None,
        error: "web shares need QUIC (UDP), which does not get through to the relay from here"
            .into(),
    }
}

/// Says why the web share is off while its relay is listened on this way.
fn web_share_off(relays: &Relays, endpoint: &Endpoint) -> Option<WebFailure> {
    let web = relays
        .web_share()
        .filter(|_| relays.serves_web_share(endpoint))?;
    let generation = web.begin(share_off());
    Some(WebFailure {
        web: Arc::clone(web),
        generation,
    })
}
