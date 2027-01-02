//! What an operator alerts on, beside the totals in [`super::Metrics`]: how
//! long handshakes and setups take, why callers were turned away, what
//! timed out or failed, and how sessions used the relay's bandwidth. Each
//! label is one of a fixed set, so nothing about a caller can reach a
//! series.

use super::{Direction, Kind};
use crate::{
    labels,
    ops::{
        histogram::{Histogram, LATENCY, histograms},
        metrics::{family, series, single},
    },
};
use std::{
    fmt::Write as _,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::Duration,
};

labels! {
    /// What became of a socket that reached the relay.
    Arrival {
        Accepted => "accepted",
        Banned => "banned",
        PerAddress => "per_address",
        RateLimited => "rate_limited",
        Total => "total",
    }
}

labels! {
    /// How a handshake with a peer ended.
    Handshake {
        Completed => "completed",
        Failed => "failed",
    }
}

labels! {
    /// Why a handshake failed: the peer left, sent something that is not a
    /// handshake, did not finish in time, or QUIC or TLS refused it.
    HandshakeFailure {
        Closed => "closed",
        Malformed => "malformed",
        Timeout => "timeout",
        Transport => "transport",
    }
}

labels! {
    /// Why the relay turned work away though the caller did nothing wrong
    /// with its credentials.
    Refusal {
        Banned => "banned",
        BufferFull => "buffer_full",
        ConnectionsPerAddress => "connections_per_address",
        ConnectionsTotal => "connections_total",
        ListenerQueueFull => "listener_queue_full",
        ListenerUnavailable => "listener_unavailable",
        ListenersPerAddress => "listeners_per_address",
        ListenersTotal => "listeners_total",
        RateLimited => "rate_limited",
        SessionsPerAddress => "sessions_per_address",
        SessionsPerKey => "sessions_per_key",
        SessionsPerRoute => "sessions_per_route",
        SessionsTotal => "sessions_total",
    }
}

labels! {
    /// The first QUIC buffer budget that prevented admission.
    BufferLimit {
        Address => "address",
        Block => "block",
        Total => "total",
    }
}

labels! {
    /// Which rate limit refused a caller.
    RateLimited {
        Connect => "connect",
        Dial => "dial",
        DnsLookup => "dns_lookup",
        Listen => "listen",
        ListenerMessage => "listener_message",
        MetricsAuth => "metrics_auth",
        StaticShare => "static_share",
        WebVisit => "web_visit",
        Webhook => "webhook",
    }
}

labels! {
    /// Which credential was missing or wrong.
    AuthFailure {
        DashboardToken => "dashboard_token",
        DeleteToken => "delete_token",
        DialKey => "dial_key",
        DialProof => "dial_proof",
        ListenProof => "listen_proof",
        ListenToken => "listen_token",
        MetricsToken => "metrics_token",
    }
}

labels! {
    /// What a peer or the relay did not do in time.
    Stage {
        Accept => "accept",
        Handshake => "handshake",
        ListenerSilence => "listener_silence",
        Request => "request",
        SessionIdle => "session_idle",
        StaticUpload => "static_upload",
        WebFallback => "web_fallback",
        WebHello => "web_hello",
    }
}

labels! {
    /// What went wrong in the relay itself, rather than with a peer.
    Fault {
        Accept => "accept",
        ConfigReload => "config_reload",
        Random => "random",
        WebFallback => "web_fallback",
    }
}

labels! {
    /// Why a frame read from one peer never reached the other.
    Dropped {
        PeerGone => "peer_gone",
        Protocol => "protocol",
    }
}

/// Upper bounds of a session's bytes one way.
const SESSION_BYTES: &[f64] = &[
    1_024.0,
    16_384.0,
    65_536.0,
    262_144.0,
    1_048_576.0,
    4_194_304.0,
    16_777_216.0,
    67_108_864.0,
    268_435_456.0,
    1_073_741_824.0,
    4_294_967_296.0,
    17_179_869_184.0,
];

/// The counters and histograms of this module.
#[derive(Debug)]
pub struct Signals {
    arrivals: [[AtomicU64; Arrival::ALL.len()]; Kind::ALL.len()],
    auth_failures: [AtomicU64; AuthFailure::ALL.len()],
    backpressure: [AtomicU64; Direction::ALL.len()],
    buffer_refusals: [AtomicU64; BufferLimit::ALL.len()],
    dropped: [AtomicU64; Dropped::ALL.len()],
    faults: [AtomicU64; Fault::ALL.len()],
    handshake_failures: [AtomicU64; HandshakeFailure::ALL.len()],
    handshakes: [Histogram; Handshake::ALL.len()],
    rate_limited: [AtomicU64; RateLimited::ALL.len()],
    refusals: [AtomicU64; Refusal::ALL.len()],
    session_bytes: [Histogram; Direction::ALL.len()],
    setup: Histogram,
    started: AtomicU64,
    timeouts: [AtomicU64; Stage::ALL.len()],
    web_bytes: [AtomicU64; Direction::ALL.len()],
    web_sessions: AtomicU64,
}

impl Default for Signals {
    fn default() -> Self {
        Self {
            arrivals: Default::default(),
            auth_failures: Default::default(),
            backpressure: Default::default(),
            buffer_refusals: Default::default(),
            dropped: Default::default(),
            faults: Default::default(),
            handshake_failures: Default::default(),
            handshakes: std::array::from_fn(|_| Histogram::seconds(LATENCY)),
            rate_limited: Default::default(),
            refusals: Default::default(),
            session_bytes: std::array::from_fn(|_| Histogram::amounts(SESSION_BYTES)),
            setup: Histogram::seconds(LATENCY),
            started: AtomicU64::default(),
            timeouts: Default::default(),
            web_bytes: Default::default(),
            web_sessions: AtomicU64::default(),
        }
    }
}

fn bump(counter: &AtomicU64) {
    counter.fetch_add(1, Relaxed);
}

impl Signals {
    /// A socket for `kind` arrived and was let in or refused.
    pub fn arrived(&self, kind: Kind, outcome: Arrival) {
        bump(&self.arrivals[kind.index()][outcome.index()]);
    }

    pub fn auth_failed(&self, failure: AuthFailure) {
        bump(&self.auth_failures[failure.index()]);
    }

    /// Writing a frame had to wait for the receiving peer.
    pub fn backpressure(&self, direction: Direction) {
        bump(&self.backpressure[direction.index()]);
    }

    pub fn dropped(&self, reason: Dropped) {
        bump(&self.dropped[reason.index()]);
    }

    pub fn fault(&self, kind: Fault) {
        bump(&self.faults[kind.index()]);
    }

    /// A handshake that took `length`, and why it failed if it did.
    pub fn handshake(&self, length: Duration, failure: Option<HandshakeFailure>) {
        let outcome = match failure {
            None => Handshake::Completed,
            Some(failure) => {
                bump(&self.handshake_failures[failure.index()]);
                if failure == HandshakeFailure::Timeout {
                    self.timed_out(Stage::Handshake);
                }
                Handshake::Failed
            }
        };
        self.handshakes[outcome.index()].observe(length);
    }

    /// A rate limit turned a caller away. A DNS question past its rate is
    /// only sent to ask again over TCP, and a wrong metrics token is no
    /// peer's, so neither is among the refusals.
    pub fn rate_limited(&self, limit: RateLimited) {
        bump(&self.rate_limited[limit.index()]);
        if !matches!(limit, RateLimited::DnsLookup | RateLimited::MetricsAuth) {
            self.refused(Refusal::RateLimited);
        }
    }

    pub fn refused(&self, reason: Refusal) {
        bump(&self.refusals[reason.index()]);
    }

    pub(crate) fn buffer_refused(&self, limit: BufferLimit) {
        self.refused(Refusal::BufferFull);
        bump(&self.buffer_refusals[limit.index()]);
    }

    pub fn timed_out(&self, stage: Stage) {
        bump(&self.timeouts[stage.index()]);
    }

    /// A session began.
    pub fn session_started(&self, web: bool) {
        bump(&self.started);
        if web {
            bump(&self.web_sessions);
        }
    }

    /// The guard of a session went.
    pub fn session_closed(&self, web: bool) {
        if web {
            let _ = self
                .web_sessions
                .try_update(Relaxed, Relaxed, |open| Some(open.saturating_sub(1)));
        }
    }

    /// How long a dial or visit took from arriving to being spliced.
    pub fn session_ready(&self, length: Duration) {
        self.setup.observe(length);
    }

    /// What a session that ended carried each way.
    pub fn session_carried(&self, from_dialer: u64, from_listener: u64) {
        self.session_bytes[Direction::FromDialer.index()].add(from_dialer);
        self.session_bytes[Direction::FromListener.index()].add(from_listener);
    }

    /// Bytes of a browser's session, counted in the totals too.
    pub fn web_carried(&self, direction: Direction, bytes: usize) {
        self.web_bytes[direction.index()].fetch_add(bytes as u64, Relaxed);
    }

    /// This module's families.
    pub(super) fn render(&self, out: &mut String) {
        let load = |value: &AtomicU64| value.load(Relaxed);
        let name = "sheprd_relay_connections_total";
        family(
            out,
            name,
            "counter",
            "Sockets that reached the relay, by what they are for and whether a limit or ban refused them.",
        );
        for kind in Kind::ALL {
            for outcome in Arrival::ALL {
                let _ = writeln!(
                    out,
                    "{name}{{kind=\"{}\",outcome=\"{}\"}} {}",
                    kind.label(),
                    outcome.label(),
                    load(&self.arrivals[kind.index()][outcome.index()])
                );
            }
        }
        single(
            out,
            "sheprd_relay_sessions_started_total",
            "counter",
            "Sessions spliced.",
            load(&self.started),
        );
        self.setup.render(
            out,
            "sheprd_relay_session_setup_duration_seconds",
            "From a dial or a browser's visit arriving to its session starting, the listener's accept included.",
        );
        histograms(
            out,
            "sheprd_relay_handshake_duration_seconds",
            "How long QUIC handshakes and WebSocket challenges took.",
            "outcome",
            Handshake::ALL,
            Handshake::label,
            &self.handshakes,
        );
        histograms(
            out,
            "sheprd_relay_session_bytes",
            "Bytes each ended session carried, by direction.",
            "direction",
            Direction::ALL,
            Direction::label,
            &self.session_bytes,
        );
        series(
            out,
            "sheprd_relay_handshake_failures_total",
            "counter",
            "QUIC handshakes and WebSocket challenges that failed, by reason.",
            "reason",
            HandshakeFailure::ALL,
            HandshakeFailure::label,
            |reason| load(&self.handshake_failures[reason.index()]),
        );
        series(
            out,
            "sheprd_relay_backpressure_events_total",
            "counter",
            "Frames whose write waited for the receiving peer to read.",
            "direction",
            Direction::ALL,
            Direction::label,
            |direction| load(&self.backpressure[direction.index()]),
        );
        series(
            out,
            "sheprd_relay_dropped_frames_total",
            "counter",
            "Frames read from one peer and not delivered to the other, by reason.",
            "reason",
            Dropped::ALL,
            Dropped::label,
            |reason| load(&self.dropped[reason.index()]),
        );
        series(
            out,
            "sheprd_relay_refusals_total",
            "counter",
            "Connections, listeners, dials and visits refused by a limit or a ban, by reason.",
            "reason",
            Refusal::ALL,
            Refusal::label,
            |reason| load(&self.refusals[reason.index()]),
        );
        series(
            out,
            "sheprd_relay_buffer_refusals_total",
            "counter",
            "QUIC connections and streams refused by the first exhausted buffer budget.",
            "scope",
            BufferLimit::ALL,
            BufferLimit::label,
            |limit| load(&self.buffer_refusals[limit.index()]),
        );
        series(
            out,
            "sheprd_relay_rate_limited_total",
            "counter",
            "Requests refused by a rate limit, by which.",
            "reason",
            RateLimited::ALL,
            RateLimited::label,
            |limit| load(&self.rate_limited[limit.index()]),
        );
        series(
            out,
            "sheprd_relay_auth_failures_total",
            "counter",
            "Missing or wrong credentials, by which.",
            "reason",
            AuthFailure::ALL,
            AuthFailure::label,
            |failure| load(&self.auth_failures[failure.index()]),
        );
        series(
            out,
            "sheprd_relay_timeouts_total",
            "counter",
            "Waits that ran out, by what was waited for.",
            "stage",
            Stage::ALL,
            Stage::label,
            |stage| load(&self.timeouts[stage.index()]),
        );
        series(
            out,
            "sheprd_relay_errors_total",
            "counter",
            "Failures of the relay itself, by kind.",
            "kind",
            Fault::ALL,
            Fault::label,
            |kind| load(&self.faults[kind.index()]),
        );
        series(
            out,
            "sheprd_relay_web_bytes_total",
            "counter",
            "Bytes of web shares, by direction: from_dialer is from the browser. Also in sheprd_relay_bytes_total.",
            "direction",
            Direction::ALL,
            Direction::label,
            |direction| load(&self.web_bytes[direction.index()]),
        );
        single(
            out,
            "sheprd_relay_web_sessions",
            "gauge",
            "Browsers' connections to web shares open now, also in sheprd_relay_sessions.",
            load(&self.web_sessions),
        );
    }
}
