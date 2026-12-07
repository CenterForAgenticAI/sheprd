//! Multi-app FCM support: loading `fcm/config.json` with an `"apps"` list
//! (shared or separate Firebase service accounts), Android attestation app
//! selection, per-app credentials, legacy credential fallback, and routing.

use super::{
    fcm::{ANDROID_PKG, ANDROID_SIG, AndroidPki, SAMPLE_FCM_TOKEN, TEST_RSA_PKCS8_PEM, fcm_handle},
    *,
};
use crate::{
    Error, Options, Platform,
    apps::{AppId, MAX_APPS},
    attest::{AndroidApp, AndroidVerifier, Error as AttestError, SecurityLevel},
    fcm::{Error as FcmError, FcmConfig},
    relay::{AndroidAttestRequest, Reply},
    serve::{Secrets, serve},
};
use base64::engine::general_purpose::STANDARD;
use p256::{
    SecretKey,
    pkcs8::{EncodePrivateKey as _, LineEnding},
};
use sha2::{Digest as _, Sha256};
use std::{ffi::OsString, fs, path::Path};

const SECOND_ANDROID_PKG: &str = "com.example.notes";
const SECOND_ANDROID_SIG: [u8; 32] = [0x88; 32];

fn write_priv(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
}

fn hex32(bytes: &[u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn service_account_json(project_id: &str) -> String {
    json!({
        "project_id": project_id,
        "client_email": format!("relay@{project_id}.iam.gserviceaccount.com"),
        "private_key": TEST_RSA_PKCS8_PEM,
    })
    .to_string()
}

fn two_android_apps(pki: &AndroidPki) -> Fixture {
    let verifier = AndroidVerifier::with_apps(
        vec![
            AndroidApp {
                allow_software: false,
                package_name: ANDROID_PKG.to_owned(),
                signature_digests: vec![ANDROID_SIG],
            },
            AndroidApp {
                allow_software: true,
                package_name: SECOND_ANDROID_PKG.to_owned(),
                signature_digests: vec![SECOND_ANDROID_SIG],
            },
        ],
        vec![pki.root_der.clone()],
    );
    let mut f = fixture();
    f.relay = f.relay.with_android(verifier);
    f
}

fn attest_android_for(
    fixture: &Fixture,
    pki: &AndroidPki,
    level: u8,
    package_name: &str,
    sig: &[u8],
) -> Result<String, Reply> {
    let challenge = fixture.relay.challenge(source(), NOW_MS).unwrap();
    let (chain, key_id) = pki.attest_chain(level, &challenge, package_name, sig);
    let req = AndroidAttestRequest {
        certificates: chain.iter().map(|c| STANDARD.encode(c)).collect(),
        challenge,
        key_id: STANDARD.encode(key_id),
        package_name: None,
    };
    fixture
        .relay
        .attest_android(source(), &req, NOW_MS)
        .map(|issued| issued.credential)
}

#[tokio::test]
async fn android_attestation_picks_its_app_and_routes_pushes_to_it() {
    let pki = AndroidPki::new();
    let fixture = two_android_apps(&pki);

    let first_cred = attest_android_for(&fixture, &pki, 2, ANDROID_PKG, &ANDROID_SIG).unwrap();
    let second_cred =
        attest_android_for(&fixture, &pki, 1, SECOND_ANDROID_PKG, &SECOND_ANDROID_SIG).unwrap();

    assert_eq!(
        issuer().check(&first_cred).unwrap().app,
        Some(AppId::of(ANDROID_PKG))
    );
    assert_eq!(
        issuer().check(&second_cred).unwrap().app,
        Some(AppId::of(SECOND_ANDROID_PKG))
    );

    let second_handle = fcm_handle(&second_cred, "alert", &"11".repeat(16), SAMPLE_FCM_TOKEN);
    let first_handle = fcm_handle(&first_cred, "alert", &"22".repeat(16), SAMPLE_FCM_TOKEN);

    assert_eq!(
        fixture
            .relay
            .push(source(), request(second_handle, PushType::Alert), NOW_MS)
            .await,
        Reply::Delivered
    );
    assert_eq!(
        fixture
            .relay
            .push(source(), request(first_handle, PushType::Alert), NOW_MS)
            .await,
        Reply::Delivered
    );
    assert_eq!(
        fixture.apple.fcm_apps(),
        [AppId::of(SECOND_ANDROID_PKG), AppId::of(ANDROID_PKG)]
    );
    assert!(fixture.apple.sent().is_empty());
}

#[tokio::test]
async fn legacy_fcm_credential_pushes_to_first_app_and_unknown_app_is_refused() {
    let pki = AndroidPki::new();
    let fixture = two_android_apps(&pki);

    // Credential naming no app routes to the first configured FCM app.
    let legacy = issuer().issue_for(PHONE, Platform::Fcm, Host::Production, NOW_S);
    assert_eq!(issuer().check(&legacy).unwrap().app, None);
    let legacy_handle = fcm_handle(&legacy, "alert", &"33".repeat(16), SAMPLE_FCM_TOKEN);
    assert_eq!(
        fixture
            .relay
            .push(source(), request(legacy_handle, PushType::Alert), NOW_MS)
            .await,
        Reply::Delivered
    );
    assert_eq!(fixture.apple.fcm_apps(), [AppId::of(ANDROID_PKG)]);

    // Unknown FCM app credential is refused.
    let unknown = issuer().issue_for_app(
        PHONE,
        Platform::Fcm,
        AppId::of("com.example.unknown"),
        Host::Production,
        NOW_S,
    );
    let bad_handle = fcm_handle(&unknown, "alert", &"44".repeat(16), SAMPLE_FCM_TOKEN);
    assert_eq!(
        fixture
            .relay
            .push(source(), request(bad_handle, PushType::Alert), NOW_MS)
            .await,
        Reply::Refused
    );

    // FCM credential inside an APNs handle is refused even when both platforms serve apps.
    let fcm_cred = issuer().issue_for_app(
        PHONE,
        Platform::Fcm,
        AppId::of(SECOND_ANDROID_PKG),
        Host::Production,
        NOW_S,
    );
    let stolen = handle_with(&fcm_cred, "alert", &"55".repeat(16), 7);
    assert_eq!(
        fixture
            .relay
            .push(source(), request(stolen, PushType::Alert), NOW_MS)
            .await,
        Reply::Refused
    );
    assert!(fixture.apple.sent().is_empty());
    assert_eq!(fixture.apple.fcm_sent().len(), 1);
}

#[test]
fn android_verifier_enforces_per_app_signers_and_software_policy() {
    let pki = AndroidPki::new();
    let verifier = AndroidVerifier::with_apps(
        vec![
            AndroidApp {
                allow_software: false,
                package_name: ANDROID_PKG.to_owned(),
                signature_digests: vec![ANDROID_SIG],
            },
            AndroidApp {
                allow_software: true,
                package_name: SECOND_ANDROID_PKG.to_owned(),
                signature_digests: vec![SECOND_ANDROID_SIG],
            },
        ],
        vec![pki.root_der.clone()],
    );
    let challenge = issuer().challenge(NOW_S).unwrap();
    let hash: [u8; 32] = Sha256::digest(challenge.as_bytes()).into();

    // App 1's signing cert cannot attest for App 2, and vice versa.
    let (chain, key_id) = pki.attest_chain(1, &challenge, SECOND_ANDROID_PKG, &ANDROID_SIG);
    assert_eq!(
        verifier.verify(&chain, &key_id, &hash, NOW_S),
        Err(AttestError::App)
    );
    let (chain, key_id) = pki.attest_chain(1, &challenge, ANDROID_PKG, &SECOND_ANDROID_SIG);
    assert_eq!(
        verifier.verify(&chain, &key_id, &hash, NOW_S),
        Err(AttestError::App)
    );

    // Unknown package is refused.
    let (chain, key_id) = pki.attest_chain(1, &challenge, "com.example.other", &ANDROID_SIG);
    assert_eq!(
        verifier.verify(&chain, &key_id, &hash, NOW_S),
        Err(AttestError::App)
    );

    // Software attestation is refused for App 1, allowed for App 2.
    let (chain, key_id) = pki.attest_chain(0, &challenge, ANDROID_PKG, &ANDROID_SIG);
    assert_eq!(
        verifier.verify(&chain, &key_id, &hash, NOW_S),
        Err(AttestError::SecurityLevel)
    );
    let (chain, key_id) = pki.attest_chain(0, &challenge, SECOND_ANDROID_PKG, &SECOND_ANDROID_SIG);
    let attested = verifier.verify(&chain, &key_id, &hash, NOW_S).unwrap();
    assert_eq!(attested.app, AppId::of(SECOND_ANDROID_PKG));
    assert_eq!(attested.security_level, SecurityLevel::Software);
}

#[tokio::test]
async fn shared_uid_attestation_requires_package_name_and_honors_selected_policy() {
    let pki = AndroidPki::new();
    let shared_sig = ANDROID_SIG;
    let verifier = AndroidVerifier::with_apps(
        vec![
            AndroidApp {
                allow_software: false,
                package_name: ANDROID_PKG.to_owned(),
                signature_digests: vec![shared_sig],
            },
            AndroidApp {
                allow_software: true,
                package_name: SECOND_ANDROID_PKG.to_owned(),
                signature_digests: vec![shared_sig],
            },
        ],
        vec![pki.root_der.clone()],
    );
    let challenge = issuer().challenge(NOW_S).unwrap();
    let hash: [u8; 32] = Sha256::digest(challenge.as_bytes()).into();

    // Shared-UID attestation listing both configured packages is ambiguous without package_name.
    let (hw_chain, hw_key) = pki.attest_chain_packages(
        1,
        &challenge,
        &[ANDROID_PKG, SECOND_ANDROID_PKG],
        &shared_sig,
    );
    assert_eq!(
        verifier.verify_package(&hw_chain, &hw_key, &hash, NOW_S, None),
        Err(AttestError::App)
    );
    // Requesting the second package explicitly selects it instead of the first.
    let attested = verifier
        .verify_package(&hw_chain, &hw_key, &hash, NOW_S, Some(SECOND_ANDROID_PKG))
        .unwrap();
    assert_eq!(attested.app, AppId::of(SECOND_ANDROID_PKG));

    // Software-level shared-UID attestation honors the selected package's own policy.
    let (sw_chain, sw_key) = pki.attest_chain_packages(
        0,
        &challenge,
        &[ANDROID_PKG, SECOND_ANDROID_PKG],
        &shared_sig,
    );
    assert_eq!(
        verifier.verify_package(&sw_chain, &sw_key, &hash, NOW_S, Some(ANDROID_PKG)),
        Err(AttestError::SecurityLevel)
    );
    let sw_attested = verifier
        .verify_package(&sw_chain, &sw_key, &hash, NOW_S, Some(SECOND_ANDROID_PKG))
        .unwrap();
    assert_eq!(sw_attested.app, AppId::of(SECOND_ANDROID_PKG));
    assert_eq!(sw_attested.security_level, SecurityLevel::Software);

    // Requesting a configured package absent from the attestation is refused.
    let (single_chain, single_key) = pki.attest_chain(1, &challenge, ANDROID_PKG, &shared_sig);
    assert_eq!(
        verifier.verify_package(
            &single_chain,
            &single_key,
            &hash,
            NOW_S,
            Some(SECOND_ANDROID_PKG),
        ),
        Err(AttestError::App)
    );

    // End-to-end through Relay::attest_android with package_name routes to the second app.
    let mut fixture = fixture();
    fixture.relay = fixture.relay.with_android(verifier);
    let c1 = fixture.relay.challenge(source(), NOW_MS).unwrap();
    let (chain1, key1) =
        pki.attest_chain_packages(1, &c1, &[ANDROID_PKG, SECOND_ANDROID_PKG], &shared_sig);
    let ambiguous = AndroidAttestRequest {
        certificates: chain1.iter().map(|c| STANDARD.encode(c)).collect(),
        challenge: c1,
        key_id: STANDARD.encode(key1),
        package_name: None,
    };
    assert_eq!(
        fixture.relay.attest_android(source(), &ambiguous, NOW_MS),
        Err(Reply::Refused)
    );

    let c2 = fixture.relay.challenge(source(), NOW_MS).unwrap();
    let (chain2, key2) =
        pki.attest_chain_packages(0, &c2, &[ANDROID_PKG, SECOND_ANDROID_PKG], &shared_sig);
    let selected = AndroidAttestRequest {
        certificates: chain2.iter().map(|c| STANDARD.encode(c)).collect(),
        challenge: c2,
        key_id: STANDARD.encode(key2),
        package_name: Some(SECOND_ANDROID_PKG.to_owned()),
    };
    let issued = fixture
        .relay
        .attest_android(source(), &selected, NOW_MS)
        .unwrap();
    let handle = fcm_handle(
        &issued.credential,
        "alert",
        &"99".repeat(16),
        SAMPLE_FCM_TOKEN,
    );
    assert_eq!(
        fixture
            .relay
            .push(source(), request(handle, PushType::Alert), NOW_MS)
            .await,
        Reply::Delivered
    );
    assert_eq!(fixture.apple.fcm_apps(), [AppId::of(SECOND_ANDROID_PKG)]);
}

#[test]
fn fcm_config_loads_multi_app_list_with_shared_and_separate_service_accounts() {
    let pki = AndroidPki::new();
    let dir = tempfile::tempdir().unwrap();
    write_priv(
        &dir.path().join("fcm/config.json"),
        &json!({
            "apps": [
                {
                    "package_name": ANDROID_PKG,
                    "signature_digests": [hex32(&ANDROID_SIG)],
                    "sandbox": false
                },
                {
                    "package_name": SECOND_ANDROID_PKG,
                    "signature_digests": [hex32(&SECOND_ANDROID_SIG)],
                    "service_account_file": "notes-sa.json"
                },
                {
                    "package_name": "org.sheprd.companion",
                    "signature_digests": [hex32(&ANDROID_SIG)]
                }
            ]
        })
        .to_string(),
    );
    write_priv(
        &dir.path().join("fcm/service-account.json"),
        &service_account_json("sheprd-prod"),
    );
    write_priv(
        &dir.path().join("fcm/notes-sa.json"),
        &service_account_json("notes-prod"),
    );
    write_priv(&dir.path().join("fcm/attestation-roots.pem"), &pki.root_pem);

    let cfg = FcmConfig::load(dir.path()).unwrap().unwrap();
    assert_eq!(cfg.host, Host::Production);
    assert_eq!(cfg.apps.len(), 3);
    assert_eq!(cfg.apps[0].package_name, ANDROID_PKG);
    assert_eq!(cfg.apps[0].service_account.project_id(), "sheprd-prod");
    assert_eq!(cfg.apps[1].package_name, SECOND_ANDROID_PKG);
    assert_eq!(cfg.apps[1].service_account.project_id(), "notes-prod");
    assert_eq!(cfg.apps[2].package_name, "org.sheprd.companion");
    assert_eq!(cfg.apps[2].service_account.project_id(), "sheprd-prod");

    let senders = cfg.into_senders().unwrap();
    assert_eq!(senders.len(), 3);
    assert_eq!(senders[0].0, AppId::of(ANDROID_PKG));
    assert_eq!(senders[1].0, AppId::of(SECOND_ANDROID_PKG));
    assert_eq!(senders[2].0, AppId::of("org.sheprd.companion"));
}

#[test]
fn fcm_config_refuses_invalid_multi_app_lists() {
    let pki = AndroidPki::new();
    let setup = |config: serde_json::Value| {
        let dir = tempfile::tempdir().unwrap();
        write_priv(&dir.path().join("fcm/config.json"), &config.to_string());
        write_priv(
            &dir.path().join("fcm/service-account.json"),
            &service_account_json("sheprd-prod"),
        );
        write_priv(&dir.path().join("fcm/attestation-roots.pem"), &pki.root_pem);
        dir
    };

    // Empty list
    let dir = setup(json!({ "apps": [] }));
    assert!(matches!(
        FcmConfig::load(dir.path()),
        Err(FcmError::Count { count: 0 })
    ));

    // Too many apps
    let many: Vec<_> = (0..=MAX_APPS)
        .map(|i| {
            json!({
                "package_name": format!("com.example.app{i}"),
                "signature_digests": [hex32(&ANDROID_SIG)],
            })
        })
        .collect();
    let dir = setup(json!({ "apps": many }));
    assert!(matches!(
        FcmConfig::load(dir.path()),
        Err(FcmError::Count { count }) if count == MAX_APPS + 1
    ));

    // Duplicate package_name
    let dir = setup(json!({
        "apps": [
            { "package_name": ANDROID_PKG, "signature_digests": [hex32(&ANDROID_SIG)] },
            { "package_name": ANDROID_PKG, "signature_digests": [hex32(&SECOND_ANDROID_SIG)] }
        ]
    }));
    assert!(matches!(
        FcmConfig::load(dir.path()),
        Err(FcmError::Duplicate { app: 2 })
    ));

    // Mixed environments
    let dir = setup(json!({
        "apps": [
            { "package_name": ANDROID_PKG, "signature_digests": [hex32(&ANDROID_SIG)], "sandbox": false },
            { "package_name": SECOND_ANDROID_PKG, "signature_digests": [hex32(&SECOND_ANDROID_SIG)], "sandbox": true }
        ]
    }));
    assert!(matches!(
        FcmConfig::load(dir.path()),
        Err(FcmError::Environment { app: 2 })
    ));

    // Invalid service_account_file names (path traversal, config.json itself, hidden, non-.json)
    for bad in [
        "config.json",
        ".firebase.json",
        "../other.json",
        "sub/sa.json",
        "sa.pem",
        ".json",
    ] {
        let dir = setup(json!({
            "apps": [{
                "package_name": ANDROID_PKG,
                "signature_digests": [hex32(&ANDROID_SIG)],
                "service_account_file": bad,
            }]
        }));
        assert!(
            matches!(
                FcmConfig::load(dir.path()),
                Err(FcmError::ServiceAccountFile { app: 1 })
            ),
            "expected ServiceAccountFile for {bad}"
        );
    }
}

#[test]
fn check_command_accepts_multi_app_fcm_and_populates_secrets() {
    let pki = AndroidPki::new();
    let dir = tempfile::tempdir().unwrap();
    let p256_pem = SecretKey::from_slice(&[8; 32])
        .unwrap()
        .to_pkcs8_pem(LineEnding::LF)
        .unwrap()
        .to_string();
    write_priv(&dir.path().join("relay-key.pem"), &p256_pem);
    write_priv(&dir.path().join("credential-secret"), &"ab".repeat(32));
    write_priv(
        &dir.path().join("fcm/config.json"),
        &json!({
            "apps": [
                {
                    "package_name": ANDROID_PKG,
                    "signature_digests": [hex32(&ANDROID_SIG)],
                    "sandbox": true
                },
                {
                    "package_name": SECOND_ANDROID_PKG,
                    "signature_digests": [hex32(&SECOND_ANDROID_SIG)],
                    "service_account_file": "notes.json",
                    "sandbox": true
                }
            ]
        })
        .to_string(),
    );
    write_priv(
        &dir.path().join("fcm/service-account.json"),
        &service_account_json("sheprd-sandbox"),
    );
    write_priv(
        &dir.path().join("fcm/notes.json"),
        &service_account_json("notes-sandbox"),
    );
    write_priv(&dir.path().join("fcm/attestation-roots.pem"), &pki.root_pem);

    let loaded = Secrets::load(dir.path()).unwrap();
    assert_eq!(
        loaded.fcm_apps,
        vec![
            (ANDROID_PKG.to_owned(), "sheprd-sandbox".to_owned()),
            (SECOND_ANDROID_PKG.to_owned(), "notes-sandbox".to_owned()),
        ]
    );

    let options =
        Options::parse(["--secrets", dir.path().to_str().unwrap(), "--check"].map(OsString::from))
            .unwrap()
            .unwrap();
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(serve(options))
        .unwrap();

    // Missing referenced service account fails cleanly.
    fs::remove_file(dir.path().join("fcm/notes.json")).unwrap();
    assert!(matches!(
        Secrets::load(dir.path()),
        Err(Error::Fcm(FcmError::Read { .. }))
    ));
}
