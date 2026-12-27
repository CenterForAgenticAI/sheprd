//! `/metrics`: on its own port, for a collector on the same machine or
//! network, and, once the operator sets a token, beside the relay's own
//! routes, so one elsewhere can come over the relay's HTTPS name.

use super::{BAN_FILE_EVERY, strong};
use crate::{
    Options, Result,
    hub::Hub,
    metrics::{AuthFailure, Fault, RateLimited},
    ops::{
        Scrapes,
        scrape::{Refusal, exposition},
        secret::Secret,
    },
    web::Shared,
};
use axum::{
    Router,
    extract::{ConnectInfo, Request, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::get,
};
use secrecy::ExposeSecret as _;
use std::{
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
};

/// The operator's metrics token, if one is set.
pub(super) fn token(options: &Options) -> Result<Option<Secret>> {
    options
        .metrics_token
        .as_ref()
        .map(|token| secret(token.expose_secret()))
        .transpose()
}

fn secret(token: &str) -> Result<Secret> {
    strong(token, "the metrics token")?;
    Ok(Secret::new(token.as_bytes())?)
}

/// Who may scrape `address` when no token is set: anyone on loopback, and
/// elsewhere only when the operator said so.
pub(crate) fn without_token(options: &Options, address: SocketAddr) -> Scrapes {
    if address.ip().to_canonical().is_loopback() {
        return Scrapes::open();
    }
    if options.metrics_unauthenticated {
        tracing::warn!(
            %address,
            "/metrics answers anyone who reaches it: keep that port to your collector"
        );
        return Scrapes::open();
    }
    tracing::error!(
        %address,
        "/metrics refuses every scrape: it is not on loopback and has no token. Set \
         RELAY_METRICS_TOKEN_FILE, or RELAY_METRICS_UNAUTHENTICATED=1 if only your collector \
         reaches that port"
    );
    Scrapes::closed()
}

#[derive(Clone, Debug)]
struct Port {
    hub: Arc<Hub>,
    scrapes: Arc<Scrapes>,
}

/// The metrics port's routes.
pub(crate) fn port(hub: Arc<Hub>, scrapes: Arc<Scrapes>) -> Router {
    Router::new()
        .route("/metrics", get(on_port))
        .with_state(Port { hub, scrapes })
}

async fn on_port(State(Port { hub, scrapes }): State<Port>, request: Request) -> Response {
    let peer = peer(&request).map_or(IpAddr::from([0, 0, 0, 0]), |peer| peer.ip());
    answer(&hub, &scrapes, peer, request.headers())
}

/// `/metrics` beside the relay's routes, which only a token opens.
pub(super) fn public(shared: Shared, scrapes: Arc<Scrapes>) -> Router {
    Router::new()
        .route("/metrics", get(on_public))
        .with_state((shared, scrapes))
}

async fn on_public(
    State((shared, scrapes)): State<(Shared, Arc<Scrapes>)>,
    request: Request,
) -> Response {
    let headers = request.headers();
    let caller = peer(&request).map_or(IpAddr::from([0, 0, 0, 0]), |peer| {
        shared.address(peer, headers)
    });
    answer(&shared.hub, &scrapes, caller, headers)
}

/// The connection's peer; a router used without one counts every caller
/// as one.
fn peer(request: &Request) -> Option<SocketAddr> {
    let info = request.extensions().get::<ConnectInfo<SocketAddr>>();
    info.map(|info| info.0)
}

fn answer(hub: &Hub, scrapes: &Scrapes, caller: IpAddr, headers: &HeaderMap) -> Response {
    if let Err(refusal) = scrapes.check(caller, headers) {
        let signals = &hub.metrics.signals;
        signals.auth_failed(AuthFailure::MetricsToken);
        if refusal == Refusal::Limited {
            signals.rate_limited(RateLimited::MetricsAuth);
        }
        return refusal.into_response();
    }
    exposition(hub.exposition())
}

/// Re-reads the metrics token's file every [`BAN_FILE_EVERY`], so the
/// token can be changed without a restart.
pub(super) async fn watch_token(hub: Arc<Hub>, scrapes: Arc<Scrapes>, file: PathBuf) {
    let mut ticks = tokio::time::interval(BAN_FILE_EVERY);
    let mut last = None;
    loop {
        ticks.tick().await;
        let (hub, scrapes, file) = (Arc::clone(&hub), Arc::clone(&scrapes), file.clone());
        let reloaded = tokio::task::spawn_blocking(move || {
            reload_token(&hub, &scrapes, &file, &mut last);
            last
        })
        .await;
        let Ok(reloaded) = reloaded else {
            return;
        };
        last = reloaded;
    }
}

/// One look at the metrics token's file: a changed token replaces the old
/// one. A file that is missing, empty, or too short keeps the last token,
/// so a bad write never opens or closes `/metrics`.
pub(crate) fn reload_token(hub: &Hub, scrapes: &Scrapes, file: &Path, last: &mut Option<String>) {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) => {
            hub.metrics.signals.fault(Fault::ConfigReload);
            tracing::warn!(%error, "could not read the metrics token file; keeping its last token");
            return;
        }
    };
    if last.as_ref() == Some(&text) {
        return;
    }
    match secret(text.trim()) {
        Ok(token) => {
            scrapes.replace(token);
            if last.is_some() {
                tracing::info!("loaded the metrics token file");
            }
        }
        Err(error) => {
            hub.metrics.signals.fault(Fault::ConfigReload);
            tracing::warn!(%error, "the metrics token file is not usable; keeping its last token");
        }
    }
    *last = Some(text);
}
