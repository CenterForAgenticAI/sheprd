//! What the operator sees: the read-only dashboard, served only when the
//! secrets hold a `dashboard-token`, and `GET /metrics`, only when they hold
//! a `metrics-token`. The dashboard's routes, login, and lockout are
//! `sheprd_relay::ops`'s, shared with the relay; this is the push relay's
//! page and the numbers it draws, which are counts alone ([`crate::metrics`]).
//!
//! `/metrics` takes its token as `Authorization: Bearer TOKEN`
//! ([`sheprd_relay::ops::scrape`]). A relay with a `dashboard-token` alone
//! takes that one for both, as every relay did before `metrics-token`.

use crate::{
    metrics::{Login, Metrics, Totals},
    web::{self, Source},
};
use axum::{
    Router,
    extract::{ConnectInfo, State},
    http::HeaderMap,
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Serialize;
use sheprd_apns::Host;
use sheprd_relay::ops::{Page, Scrapes, Site, auth::Account, scrape::exposition};
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};

const PAGE: Page = Page {
    index: include_str!("dashboard/index.html"),
    name: "Sheprd push relay",
    script: include_str!("dashboard/app.js"),
};

/// The push relay as its dashboard and scrapes read it.
#[derive(Clone, Debug)]
struct Board {
    environment: Host,
    metrics: Arc<Metrics>,
    platforms: &'static str,
    source: Source,
}

/// The numbers the page draws.
#[derive(Debug, Serialize)]
pub struct Stats {
    /// The push environment this relay serves: `production` or `sandbox`.
    pub environment: &'static str,
    /// Which upstream push platforms this relay serves: `apns`, `fcm`, or `apns+fcm`.
    pub platforms: &'static str,
    pub totals: Totals,
    pub version: &'static str,
}

impl Site for Board {
    type Stats = Stats;

    fn address(&self, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
        web::source(self.source, peer, headers)
    }

    fn login(&self, outcome: Login) {
        self.metrics.login(outcome);
    }

    fn stats(&self) -> Stats {
        Stats {
            environment: match self.environment {
                Host::Production => "production",
                Host::Sandbox => "sandbox",
            },
            platforms: self.platforms,
            totals: self.metrics.totals(web::now_ms() / 1000),
            version: env!("CARGO_PKG_VERSION"),
        }
    }
}

/// What the operator turned on, each by its own secret.
#[derive(Debug, Default)]
pub struct Operator {
    /// Who may sign in to the dashboard.
    pub dashboard: Option<Account>,
    /// Who may read `/metrics`.
    pub scrapes: Option<Arc<Scrapes>>,
}

/// The dashboard's routes and `/metrics`, for what `operator` turned on.
pub fn router(
    metrics: Arc<Metrics>,
    environment: Host,
    platforms: &'static str,
    source: Source,
    operator: Operator,
) -> Router {
    let mut router = Router::new();
    if let Some(scrapes) = operator.scrapes {
        router = router.merge(self::metrics(Arc::clone(&metrics), scrapes, source));
    }
    if let Some(account) = operator.dashboard {
        let board = Board {
            environment,
            metrics,
            platforms,
            source,
        };
        router = router.merge(sheprd_relay::ops::router(board, Arc::new(account), PAGE));
    }
    router
}

/// What a scrape needs.
#[derive(Clone, Debug)]
struct Scrape {
    metrics: Arc<Metrics>,
    scrapes: Arc<Scrapes>,
    source: Source,
}

/// `/metrics` alone, for whoever `scrapes` lets in.
pub fn metrics(metrics: Arc<Metrics>, scrapes: Arc<Scrapes>, source: Source) -> Router {
    Router::new()
        .route("/metrics", get(scrape))
        .with_state(Scrape {
            metrics,
            scrapes,
            source,
        })
}

async fn scrape(
    State(scrape): State<Scrape>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
) -> Response {
    let caller = web::source(scrape.source, peer, &headers);
    if let Err(refusal) = scrape.scrapes.check(caller, &headers) {
        scrape.metrics.signals.scrape_refused();
        return refusal.into_response();
    }
    exposition(scrape.metrics.render(web::now_ms() / 1000))
}
