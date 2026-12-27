//! The rule that keeps a stolen disk useless: no token, handle, or payload
//! reaches the database or the logs, on any path.
//!
//! This is its own test binary with one test, on purpose. `tracing` caches
//! whether each log line is enabled, so with tests on other threads and a
//! subscriber on this one, a line can be cached as off and a leak go unseen.
//! Only a global subscriber, set before any line runs, sees them all.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use p256::SecretKey;
use serde_json::json;
use sheprd_apns::{DeviceToken, Host, Outcome, Priority, Push, PushType, seal};
use sheprd_push_relay::{
    FcmToken, Platform,
    apps::AppId,
    attest::{AndroidApp, AndroidVerifier, Verifier},
    credential::Issuer,
    handle::{Keyring, key_id},
    limit::Rates,
    relay::{Gateway, PushRequest, Relay, Reply, RevokeRequest},
    store::Sqlite,
};
use std::{
    collections::VecDeque,
    fs, io,
    net::IpAddr,
    sync::{Arc, Mutex},
};
use tracing_subscriber::fmt::MakeWriter;

const NOW_S: u64 = 1_790_000_000;
const FIRST_APP: &str = "ABCDE12345.so.pen.herdr.remote";
/// A second app, whose credentials name it.
const SECOND_APP: &str = "FGHIJ67890.com.example.notes";
const FIRST_ANDROID_APP: &str = "org.sheprd.remote";
const SECOND_ANDROID_APP: &str = "com.example.notes";
const SECRET_TEXT: &str = "the-payload-must-not-be-kept";

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl io::Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for Captured {
    type Writer = Self;

    fn make_writer(&self) -> Self {
        self.clone()
    }
}

/// Answers from a script for both APNs and FCM.
#[derive(Clone, Default)]
struct Apple {
    apns: Arc<Mutex<VecDeque<sheprd_apns::Result<Outcome>>>>,
    fcm: Arc<Mutex<VecDeque<sheprd_push_relay::fcm::Result<Outcome>>>>,
}

impl Gateway for Apple {
    async fn post(
        &self,
        _app: AppId,
        _token: &DeviceToken,
        _push: &Push,
        _now_s: u64,
    ) -> sheprd_apns::Result<Outcome> {
        self.apns.lock().unwrap().pop_front().unwrap()
    }

    async fn post_fcm(
        &self,
        _app: AppId,
        _token: &FcmToken,
        _push: &Push,
        _now_s: u64,
    ) -> sheprd_push_relay::fcm::Result<Outcome> {
        self.fcm.lock().unwrap().pop_front().unwrap()
    }
}

fn contains(haystack: &[u8], needle: &str) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

#[tokio::test]
async fn nothing_of_a_push_reaches_the_disk_or_the_logs() {
    let logs = Captured::default();
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .with_writer(logs.clone())
        .init();

    let secret = [5; 32];
    let key = SecretKey::from_slice(&[8; 32]).unwrap();
    let token = "01".repeat(32);
    let credential = Issuer::new(&secret)
        .unwrap()
        .issue([1; 16], Host::Production, NOW_S);
    let opened = json!({
        "credential": credential, "id": "a".repeat(32), "kind": "alert", "token": token,
    });
    let sealed = seal::seal(
        &key.public_key(),
        &serde_json::to_vec(&opened).unwrap(),
        seal::HANDLE_INFO,
    )
    .unwrap();
    let sealed = URL_SAFE_NO_PAD.encode(sealed);
    let handle = format!("{}.{sealed}", key_id(&key));

    let second_token = "02".repeat(32);
    let second_credential = Issuer::new(&secret).unwrap().issue_app(
        [3; 16],
        AppId::of(SECOND_APP),
        Host::Production,
        NOW_S,
    );
    let second_opened = json!({
        "credential": second_credential, "id": "c".repeat(32), "kind": "alert",
        "token": second_token,
    });
    let second_sealed = URL_SAFE_NO_PAD.encode(
        seal::seal(
            &key.public_key(),
            &serde_json::to_vec(&second_opened).unwrap(),
            seal::HANDLE_INFO,
        )
        .unwrap(),
    );
    let second_handle = format!("{}.{second_sealed}", key_id(&key));

    let fcm_token = "fcm-registration-token:APA91bHun4MxP5egoKMwt2KZFBaFUH-1RYqx_secret_android";
    let fcm_credential =
        Issuer::new(&secret)
            .unwrap()
            .issue_for([2; 16], Platform::Fcm, Host::Production, NOW_S);
    let fcm_opened = json!({
        "credential": fcm_credential,
        "id": "b".repeat(32),
        "kind": "alert",
        "platform": "fcm",
        "token": fcm_token,
    });
    let fcm_sealed = URL_SAFE_NO_PAD.encode(
        seal::seal(
            &key.public_key(),
            &serde_json::to_vec(&fcm_opened).unwrap(),
            seal::HANDLE_INFO,
        )
        .unwrap(),
    );
    let fcm_handle = format!("{}.{fcm_sealed}", key_id(&key));

    let second_fcm_token = "fcm-second-app-token:APA91bSecondAppTokenSecret_0123456789";
    let second_fcm_credential = Issuer::new(&secret).unwrap().issue_for_app(
        [4; 16],
        Platform::Fcm,
        AppId::of(SECOND_ANDROID_APP),
        Host::Production,
        NOW_S,
    );
    let second_fcm_opened = json!({
        "credential": second_fcm_credential,
        "id": "d".repeat(32),
        "kind": "alert",
        "platform": "fcm",
        "token": second_fcm_token,
    });
    let second_fcm_sealed = URL_SAFE_NO_PAD.encode(
        seal::seal(
            &key.public_key(),
            &serde_json::to_vec(&second_fcm_opened).unwrap(),
            seal::HANDLE_INFO,
        )
        .unwrap(),
    );
    let second_fcm_handle = format!("{}.{second_fcm_sealed}", key_id(&key));

    let dir = tempfile::tempdir().unwrap();
    let apple = Apple::default();
    let answers = || {
        [
            Ok(Outcome::Delivered),
            Ok(Outcome::Gone),
            Ok(Outcome::Rejected {
                reason: Some("BadCollapseId".to_owned()),
                status: 400,
            }),
            Err(sheprd_apns::Error::Timeout),
        ]
    };
    let fcm_answers = || {
        [
            Ok(Outcome::Delivered),
            Ok(Outcome::Gone),
            Ok(Outcome::Rejected {
                reason: Some("INVALID_ARGUMENT".to_owned()),
                status: 400,
            }),
            Err(sheprd_push_relay::fcm::Error::Timeout),
        ]
    };
    let count = answers().len();
    // Each answer twice in a row, so both apps get every one.
    let answers = answers()
        .into_iter()
        .zip(answers())
        .flat_map(|(first, second)| [first, second]);
    let fcm_count = fcm_answers().len();
    let fcm_answers = fcm_answers()
        .into_iter()
        .zip(fcm_answers())
        .flat_map(|(first, second)| [first, second]);
    apple.apns.lock().unwrap().extend(answers);
    apple.fcm.lock().unwrap().extend(fcm_answers);
    let android_verifier = AndroidVerifier::with_apps(
        vec![
            AndroidApp {
                allow_software: false,
                package_name: FIRST_ANDROID_APP.to_owned(),
                signature_digests: vec![[0x11; 32]],
            },
            AndroidApp {
                allow_software: false,
                package_name: SECOND_ANDROID_APP.to_owned(),
                signature_digests: vec![[0x22; 32]],
            },
        ],
        Vec::new(),
    );
    let relay = Relay::new(
        apple.clone(),
        Host::Production,
        Issuer::new(&secret).unwrap(),
        Keyring::new(key, None),
        Sqlite::open(dir.path().join("relay.sqlite")).unwrap(),
        Rates::default(),
        Verifier::apple_apps([FIRST_APP, SECOND_APP]),
    )
    .with_android(android_verifier);

    let source: IpAddr = "203.0.113.9".parse().unwrap();
    // Each answer twice: once for each app.
    for index in 0..count * 2 {
        let handle = if index % 2 == 0 {
            &handle
        } else {
            &second_handle
        };
        let push = PushRequest {
            collapse_id: None,
            handle: handle.clone().into(),
            payload: format!(r#"{{"sealed":"{SECRET_TEXT}"}}"#),
            priority: Priority::High,
            push_type: PushType::Alert,
        };
        relay.push(source, push, NOW_S * 1000).await;
    }
    for index in 0..fcm_count * 2 {
        let handle = if index % 2 == 0 {
            &fcm_handle
        } else {
            &second_fcm_handle
        };
        let push = PushRequest {
            collapse_id: None,
            handle: handle.clone().into(),
            payload: format!(r#"{{"sealed":"{SECRET_TEXT}"}}"#),
            priority: Priority::High,
            push_type: PushType::Alert,
        };
        relay.push(source, push, NOW_S * 1000).await;
    }
    for h in [&handle, &second_handle, &fcm_handle, &second_fcm_handle] {
        let revoke = RevokeRequest {
            handle: h.clone().into(),
        };
        assert_eq!(
            relay.revoke(source, revoke, NOW_S * 1000).await,
            Reply::Revoked
        );
    }

    assert!(
        apple.apns.lock().unwrap().is_empty() && apple.fcm.lock().unwrap().is_empty(),
        "every APNs and FCM push went through"
    );
    let logged = logs.0.lock().unwrap().clone();
    assert!(contains(&logged, "BadCollapseId"), "the capture works");
    assert!(
        contains(&logged, "INVALID_ARGUMENT"),
        "the FCM capture works"
    );
    let metrics = relay.metrics().render(NOW_S);
    // Nor does a caller, an app, or a provider's own words reach the metrics.
    for needle in [
        "203.0.113.9",
        "BadCollapseId",
        "INVALID_ARGUMENT",
        FIRST_APP,
        SECOND_APP,
        FIRST_ANDROID_APP,
        SECOND_ANDROID_APP,
    ] {
        assert!(!metrics.contains(needle), "the metrics hold {needle}");
    }
    for needle in [
        token.as_str(),
        second_token.as_str(),
        fcm_token,
        second_fcm_token,
        SECRET_TEXT,
        sealed.as_str(),
        second_sealed.as_str(),
        fcm_sealed.as_str(),
        second_fcm_sealed.as_str(),
    ] {
        assert!(!contains(&logged, needle), "the logs hold {needle}");
        assert!(!metrics.contains(needle), "the metrics hold {needle}");
        for file in fs::read_dir(dir.path()).unwrap() {
            let file = file.unwrap();
            let bytes = fs::read(file.path()).unwrap();
            assert!(
                !contains(&bytes, needle),
                "{:?} holds {needle}",
                file.path()
            );
        }
    }
}
