//! What an operator alerts on: how the push providers and the store
//! answer, and how fast. Each label is one of a fixed set: a provider's own
//! reason is sorted into one of ours, never passed on.

use super::{Attestation, PushPlatform};
use crate::{handle::Platform, relay::Reply};
use sheprd_apns::Outcome;
use sheprd_relay::{
    labels,
    ops::{
        histogram::{Histogram, LATENCY, histograms},
        metrics::{family, series, single},
    },
};
use std::{
    fmt::Write as _,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

labels! {
    /// What a push provider answered. `Accepted` is Apple or Google taking
    /// the push: neither says whether a phone got it.
    Answer {
        Accepted => "accepted",
        Error => "error",
        Gone => "gone",
        RateLimited => "rate_limited",
        Rejected => "rejected",
    }
}

labels! {
    /// Why a provider did not take a push, apart from a token that is gone.
    ProviderError {
        /// It could not be connected to.
        Connect => "connect",
        /// It refused the relay's own key or account, or one could not be
        /// used.
        Credentials => "credentials",
        /// The relay has no sender for the app.
        Disabled => "disabled",
        Other => "other",
        /// The exchange broke, or its answer could not be read.
        Protocol => "protocol",
        RateLimited => "rate_limited",
        /// It refused the push itself.
        Request => "request",
        /// It failed on its side.
        Server => "server",
        Timeout => "timeout",
    }
}

labels! {
    /// Why a device's handle stopped working.
    Unregistration {
        /// The provider said its token is no longer valid.
        Gone => "gone",
        /// Its computer revoked it.
        Revoked => "revoked",
    }
}

labels! {
    /// What the relay asked of its store.
    Operation {
        Check => "check",
        Purge => "purge",
        Revoke => "revoke",
    }
}

/// How a provider took one push, told by its outcome or error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Exchange {
    pub answer: Answer,
    pub error: Option<ProviderError>,
}

impl Exchange {
    /// The provider's answer, sorted by its status alone: its reason only
    /// tells the relay's own "no sender" apart.
    #[must_use]
    pub fn answered(outcome: &Outcome) -> Self {
        let (answer, error) = match outcome {
            Outcome::Delivered => (Answer::Accepted, None),
            Outcome::Gone => (Answer::Gone, None),
            Outcome::RateLimited => (Answer::RateLimited, Some(ProviderError::RateLimited)),
            Outcome::Rejected { reason, status } => {
                let error = match (status, reason.as_deref()) {
                    (_, Some("ApnsDisabled" | "FcmDisabled")) => ProviderError::Disabled,
                    (401 | 403, _) => ProviderError::Credentials,
                    (400..=499, _) => ProviderError::Request,
                    (500..=599, _) => ProviderError::Server,
                    _ => ProviderError::Other,
                };
                (Answer::Rejected, Some(error))
            }
        };
        Self { answer, error }
    }

    const fn failed(error: ProviderError) -> Self {
        Self {
            answer: Answer::Error,
            error: Some(error),
        }
    }
}

impl From<&sheprd_apns::Error> for Exchange {
    fn from(error: &sheprd_apns::Error) -> Self {
        use sheprd_apns::Error;
        Self::failed(match error {
            Error::Body(_) | Error::Http(_) => ProviderError::Protocol,
            Error::Connect(_) => ProviderError::Connect,
            Error::Json(_) => ProviderError::Credentials,
            Error::Timeout => ProviderError::Timeout,
            _ => ProviderError::Other,
        })
    }
}

impl From<&crate::fcm::Error> for Exchange {
    fn from(error: &crate::fcm::Error) -> Self {
        use crate::fcm::Error;
        Self::failed(match error {
            Error::Body(_) | Error::Http(_) => ProviderError::Protocol,
            Error::Connect(_) => ProviderError::Connect,
            Error::OAuth { .. } | Error::PrivateKey => ProviderError::Credentials,
            Error::Timeout => ProviderError::Timeout,
            _ => ProviderError::Other,
        })
    }
}

/// Retries a sender makes inside one push, counted where they happen.
pub type Retries = Arc<AtomicU64>;

/// The counters and histograms of this module.
#[derive(Debug)]
pub struct Signals {
    answers: [[AtomicU64; Answer::ALL.len()]; PushPlatform::ALL.len()],
    deliveries: [Histogram; PushPlatform::ALL.len()],
    exchanges: [Histogram; PushPlatform::ALL.len()],
    in_flight: AtomicU64,
    provider_errors: [[AtomicU64; ProviderError::ALL.len()]; PushPlatform::ALL.len()],
    pushes: [[AtomicU64; Reply::ALL.len()]; PushPlatform::ALL.len()],
    registrations: [[AtomicU64; Attestation::ALL.len()]; PushPlatform::ALL.len()],
    /// Each sender's own counter, with the platform it sends to: as many as
    /// the relay has apps, fixed when it starts.
    retries: Vec<(PushPlatform, Retries)>,
    scrapes_refused: AtomicU64,
    store: [Histogram; Operation::ALL.len()],
    store_errors: [AtomicU64; Operation::ALL.len()],
    store_in_flight: AtomicU64,
    unregistrations: [AtomicU64; Unregistration::ALL.len()],
}

impl Default for Signals {
    fn default() -> Self {
        Self {
            answers: Default::default(),
            deliveries: std::array::from_fn(|_| Histogram::seconds(LATENCY)),
            exchanges: std::array::from_fn(|_| Histogram::seconds(LATENCY)),
            in_flight: AtomicU64::default(),
            provider_errors: Default::default(),
            pushes: Default::default(),
            registrations: Default::default(),
            retries: Vec::new(),
            scrapes_refused: AtomicU64::default(),
            store: std::array::from_fn(|_| Histogram::seconds(LATENCY)),
            store_errors: Default::default(),
            store_in_flight: AtomicU64::default(),
            unregistrations: Default::default(),
        }
    }
}

fn bump(counter: &AtomicU64) {
    counter.fetch_add(1, Relaxed);
}

/// One more in a gauge until dropped, however its task ends.
#[derive(Debug)]
struct InFlight<'a>(&'a AtomicU64);

impl<'a> InFlight<'a> {
    fn enter(gauge: &'a AtomicU64) -> Self {
        bump(gauge);
        Self(gauge)
    }
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

impl Signals {
    pub(crate) fn with_retries(retries: Vec<(PushPlatform, Retries)>) -> Self {
        Self {
            retries,
            ..Self::default()
        }
    }

    /// A push whose handle opened, so its platform is known, was answered
    /// `reply`.
    pub fn push(&self, platform: Platform, reply: Reply) {
        bump(&self.pushes[PushPlatform::from(platform).index()][reply.index()]);
    }

    /// Runs one push's exchange with its provider, timing it and counting
    /// how it went.
    pub(crate) async fn exchange<E>(
        &self,
        platform: Platform,
        exchange: impl Future<Output = Result<Outcome, E>>,
    ) -> Result<Outcome, E>
    where
        for<'a> Exchange: From<&'a E>,
    {
        let index = PushPlatform::from(platform).index();
        let _in_flight = InFlight::enter(&self.in_flight);
        let started = std::time::Instant::now();
        let result = exchange.await;
        self.exchanges[index].observe(started.elapsed());
        let went = match &result {
            Ok(outcome) => Exchange::answered(outcome),
            Err(error) => Exchange::from(error),
        };
        bump(&self.answers[index][went.answer.index()]);
        if let Some(error) = went.error {
            bump(&self.provider_errors[index][error.index()]);
        }
        if went.answer == Answer::Gone {
            self.unregistered(Unregistration::Gone);
        }
        result
    }

    /// A push went to its provider and was answered `length` after it
    /// reached the relay.
    pub fn delivery(&self, platform: Platform, length: Duration) {
        self.deliveries[PushPlatform::from(platform).index()].observe(length);
    }

    /// A device on `platform` attested, which is how it registers.
    pub fn registration(&self, platform: Platform, outcome: Attestation) {
        bump(&self.registrations[PushPlatform::from(platform).index()][outcome.index()]);
    }

    pub fn unregistered(&self, reason: Unregistration) {
        bump(&self.unregistrations[reason.index()]);
    }

    pub fn scrape_refused(&self) {
        bump(&self.scrapes_refused);
    }

    /// Runs one store operation, timing it and counting it if it fails.
    pub(crate) async fn stored<T, E>(
        &self,
        operation: Operation,
        work: impl Future<Output = Result<T, E>>,
    ) -> Result<T, E> {
        let _in_flight = InFlight::enter(&self.store_in_flight);
        let started = std::time::Instant::now();
        let result = work.await;
        self.store[operation.index()].observe(started.elapsed());
        if result.is_err() {
            bump(&self.store_errors[operation.index()]);
        }
        result
    }

    /// This module's families.
    pub(super) fn render(&self, out: &mut String) {
        let load = |value: &AtomicU64| value.load(Relaxed);
        by_platform(
            out,
            "sheprd_push_relay_platform_pushes_total",
            "Pushes whose handle opened, by platform and the reply the caller got.",
            ["platform", "outcome"],
            Reply::ALL,
            Reply::label,
            |platform, reply| load(&self.pushes[platform.index()][reply.index()]),
        );
        by_platform(
            out,
            "sheprd_push_relay_provider_requests_total",
            "Pushes handed to a provider, by its answer; accepted is not proof a phone got one.",
            ["provider", "outcome"],
            Answer::ALL,
            Answer::label,
            |platform, answer| load(&self.answers[platform.index()][answer.index()]),
        );
        by_platform(
            out,
            "sheprd_push_relay_provider_errors_total",
            "Pushes a provider did not take, by reason; a token that is gone is not one.",
            ["provider", "reason"],
            ProviderError::ALL,
            ProviderError::label,
            |platform, error| load(&self.provider_errors[platform.index()][error.index()]),
        );
        by_platform(
            out,
            "sheprd_push_relay_device_registrations_total",
            "Devices asking to register by attesting, by platform and outcome.",
            ["platform", "outcome"],
            Attestation::ALL,
            Attestation::label,
            |platform, outcome| load(&self.registrations[platform.index()][outcome.index()]),
        );
        series(
            out,
            "sheprd_push_relay_device_unregistrations_total",
            "counter",
            "Handles that stopped working: revoked by their computer, or on each push whose token the provider says is gone.",
            "reason",
            Unregistration::ALL,
            Unregistration::label,
            |reason| load(&self.unregistrations[reason.index()]),
        );
        series(
            out,
            "sheprd_push_relay_retries_total",
            "counter",
            "Requests to a provider sent again within one push, on a new connection or with a new access token.",
            "provider",
            PushPlatform::ALL,
            PushPlatform::label,
            |platform| {
                self.retries
                    .iter()
                    .filter(|(of, _)| *of == platform)
                    .map(|(_, count)| load(count))
                    .sum::<u64>()
            },
        );
        histograms(
            out,
            "sheprd_push_relay_provider_duration_seconds",
            "How long a provider took to answer a push, retries included.",
            "provider",
            PushPlatform::ALL,
            PushPlatform::label,
            &self.exchanges,
        );
        histograms(
            out,
            "sheprd_push_relay_delivery_duration_seconds",
            "From a push reaching the relay to its provider's answer, for pushes that got that far.",
            "platform",
            PushPlatform::ALL,
            PushPlatform::label,
            &self.deliveries,
        );
        histograms(
            out,
            "sheprd_push_relay_database_duration_seconds",
            "How long the store of revocations took, waiting for it included.",
            "operation",
            Operation::ALL,
            Operation::label,
            &self.store,
        );
        series(
            out,
            "sheprd_push_relay_database_errors_total",
            "counter",
            "Operations the store of revocations failed.",
            "operation",
            Operation::ALL,
            Operation::label,
            |operation| load(&self.store_errors[operation.index()]),
        );
        for (name, help, value) in [
            (
                "sheprd_push_relay_database_operations_in_flight",
                "Operations waiting for the store of revocations now.",
                &self.store_in_flight,
            ),
            (
                "sheprd_push_relay_pushes_in_flight",
                "Pushes waiting for a provider's answer now.",
                &self.in_flight,
            ),
        ] {
            single(out, name, "gauge", help, load(value));
        }
        single(
            out,
            "sheprd_push_relay_scrapes_refused_total",
            "counter",
            "Scrapes of /metrics refused for a missing or wrong token.",
            load(&self.scrapes_refused),
        );
    }
}

/// A counter with a series for each platform and each of `all`, labelled
/// with the two `keys`.
fn by_platform<L: Copy>(
    out: &mut String,
    name: &str,
    help: &str,
    keys: [&str; 2],
    all: &[L],
    label: fn(L) -> &'static str,
    value: impl Fn(PushPlatform, L) -> u64,
) {
    family(out, name, "counter", help);
    let [first, second] = keys;
    for platform in PushPlatform::ALL {
        for item in all {
            let _ = writeln!(
                out,
                "{name}{{{first}=\"{}\",{second}=\"{}\"}} {}",
                platform.label(),
                label(*item),
                value(*platform, *item)
            );
        }
    }
}
