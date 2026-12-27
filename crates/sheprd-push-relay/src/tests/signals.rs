//! How providers and the store answered, by fixed reasons alone.

use super::*;
use crate::{
    credential::Issuer,
    metrics::{Answer, Exchange, ProviderError},
    relay::{Reply, RevokeRequest},
    store::{Error as StoreError, Result as StoreResult, Revoked, Store},
};

fn value(text: &str, series: &str) -> f64 {
    text.lines()
        .find_map(|line| line.strip_prefix(series)?.strip_prefix(' '))
        .unwrap_or_else(|| panic!("no {series}\n{text}"))
        .parse()
        .unwrap()
}

fn rejected(status: u16, reason: &str) -> Outcome {
    Outcome::Rejected {
        reason: Some(reason.to_owned()),
        status,
    }
}

#[test]
fn a_providers_answer_is_sorted_into_ours() {
    let sorted = |outcome: Outcome| {
        let exchange = Exchange::answered(&outcome);
        (exchange.answer, exchange.error)
    };
    assert_eq!(sorted(Outcome::Delivered), (Answer::Accepted, None));
    assert_eq!(sorted(Outcome::Gone), (Answer::Gone, None));
    for (outcome, error) in [
        (rejected(400, "BadCollapseId"), ProviderError::Request),
        (
            rejected(403, "InvalidProviderToken"),
            ProviderError::Credentials,
        ),
        (rejected(503, "FcmDisabled"), ProviderError::Disabled),
        (rejected(503, "Shutdown"), ProviderError::Server),
        (rejected(302, "x"), ProviderError::Other),
    ] {
        assert_eq!(sorted(outcome), (Answer::Rejected, Some(error)));
    }
    let failed = |error| Exchange::from(&error).error;
    assert_eq!(
        failed(sheprd_apns::Error::Timeout),
        Some(ProviderError::Timeout)
    );
    assert_eq!(
        Exchange::from(&crate::fcm::Error::OAuth { status: 400 }).error,
        Some(ProviderError::Credentials)
    );
}

#[tokio::test]
async fn each_push_is_measured_from_its_arrival_to_its_provider() {
    let fixture = fixture();
    let relay = &fixture.relay;
    let push = |id| {
        let request = request(handle(PHONE, "alert", id), PushType::Alert);
        relay.push(source(), request, NOW_MS)
    };
    fixture.apple.answer(Ok(Outcome::Delivered));
    fixture.apple.answer(Ok(Outcome::Gone));
    fixture
        .apple
        .answer(Ok(rejected(400, "a reason nobody has seen")));
    fixture.apple.answer(Err(sheprd_apns::Error::Timeout));
    for id in 1..=4 {
        push(id).await;
    }
    // Refused before any provider: its handle never opens.
    let junk = request("junk".to_owned(), PushType::Alert);
    assert_eq!(relay.push(source(), junk, NOW_MS).await, Reply::Refused);
    let revoke = RevokeRequest {
        handle: handle(PHONE, "alert", 5).into(),
    };
    assert_eq!(relay.revoke(source(), revoke, NOW_MS).await, Reply::Revoked);

    let text = relay.metrics().render(NOW_S);
    let requests = "sheprd_push_relay_provider_requests_total{provider=\"apns\",outcome=";
    let errors = "sheprd_push_relay_provider_errors_total{provider=\"apns\",reason=";
    let pushes = "sheprd_push_relay_platform_pushes_total{platform=\"apns\",outcome=";
    let gone = "sheprd_push_relay_device_unregistrations_total{reason=";
    let check = "{operation=\"check\"}";
    for (series, expected) in [
        (format!("{requests}\"accepted\"}}"), 1.0),
        (format!("{requests}\"gone\"}}"), 1.0),
        (format!("{requests}\"rejected\"}}"), 1.0),
        (format!("{requests}\"error\"}}"), 1.0),
        (format!("{errors}\"request\"}}"), 1.0),
        (format!("{errors}\"timeout\"}}"), 1.0),
        (format!("{pushes}\"delivered\"}}"), 1.0),
        (format!("{pushes}\"refused\"}}"), 1.0),
        (format!("{gone}\"gone\"}}"), 1.0),
        (format!("{gone}\"revoked\"}}"), 1.0),
        (
            "sheprd_push_relay_provider_duration_seconds_count{provider=\"apns\"}".to_owned(),
            4.0,
        ),
        (
            "sheprd_push_relay_delivery_duration_seconds_count{platform=\"apns\"}".to_owned(),
            4.0,
        ),
        (
            format!("sheprd_push_relay_database_duration_seconds_count{check}"),
            4.0,
        ),
        (
            format!("sheprd_push_relay_database_errors_total{check}"),
            0.0,
        ),
        ("sheprd_push_relay_pushes_in_flight".to_owned(), 0.0),
        (
            "sheprd_push_relay_database_operations_in_flight".to_owned(),
            0.0,
        ),
    ] {
        assert_eq!(value(&text, &series), expected, "{series}");
    }
    assert!(!text.contains("nobody has seen"));
}

/// A store that cannot be reached.
#[derive(Clone)]
struct Broken;

impl Store for Broken {
    async fn revoke(&self, _: &Revoked, _: u64) -> StoreResult<()> {
        Err(StoreError::Full)
    }

    async fn is_revoked(&self, _: DeviceId, _: &str) -> StoreResult<bool> {
        Err(StoreError::Full)
    }

    async fn purge(&self, _: u64) -> StoreResult<usize> {
        Err(StoreError::Full)
    }
}

#[tokio::test]
async fn a_failing_store_is_counted() {
    let relay = Relay::new(
        Apple::default(),
        Host::Production,
        Issuer::new(SECRET).unwrap(),
        Keyring::new(relay_key(), None),
        Broken,
        Rates::default(),
        Verifier::apple(APP_ID),
    );
    let push = request(handle(PHONE, "alert", 1), PushType::Alert);
    assert_eq!(relay.push(source(), push, NOW_MS).await, Reply::Unavailable);
    assert!(relay.store().purge(NOW_S).await.is_err());
    let text = relay.metrics().render(NOW_S);
    for operation in ["check", "purge"] {
        let series =
            format!("sheprd_push_relay_database_errors_total{{operation=\"{operation}\"}}");
        assert_eq!(value(&text, &series), 1.0, "{operation}");
    }
}

/// Each family's name is in the catalog people build dashboards from. A crate
/// taken out of its repository has no catalog to check.
#[test]
fn every_family_is_in_the_catalog() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/metrics.md");
    let Ok(catalog) = std::fs::read_to_string(path) else {
        return;
    };
    let text = crate::metrics::Metrics::default().render(NOW_S);
    for line in text.lines() {
        let Some(name) = line
            .strip_prefix("# TYPE ")
            .and_then(|rest| rest.split(' ').next())
        else {
            continue;
        };
        assert!(
            catalog.contains(&format!("`{name}`")),
            "docs/metrics.md lacks {name}"
        );
    }
}
