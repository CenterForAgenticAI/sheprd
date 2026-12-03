//! `apns/config.json`: one app as before, or a list of apps, each with its
//! own topic and key, or sharing one.

use super::*;
use crate::{
    Error,
    apps::{self, Apps, Error as AppsError, MAX_APPS},
    relay::DualGateway,
    serve::Secrets,
};
use p256::{
    ecdsa::SigningKey,
    pkcs8::{EncodePrivateKey as _, LineEnding},
};
use std::{fs, path::Path};

const TEAM: &str = "ABCDE12345";
const SECOND_TEAM: &str = "FGHIJ67890";

fn write_private(path: &Path, contents: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
    }
}

fn key(scalar: u8) -> SecretKey {
    SecretKey::from_slice(&[scalar; 32]).unwrap()
}

fn write_key(dir: &Path, file: &str, scalar: u8) {
    let pem = key(scalar).to_pkcs8_pem(LineEnding::LF).unwrap();
    write_private(&dir.join("apns").join(file), &pem);
}

fn write_config(dir: &Path, config: &serde_json::Value) {
    write_private(&dir.join("apns/config.json"), &config.to_string());
}

/// The relay's own secrets, beside whatever APNs config a test writes.
fn write_common(dir: &Path) {
    write_private(
        &dir.join("relay-key.pem"),
        &relay_key().to_pkcs8_pem(LineEnding::LF).unwrap(),
    );
    write_private(&dir.join("credential-secret"), &"ab".repeat(32));
}

fn app(team: &str, key_id: &str, topic: &str, key_file: &str) -> serde_json::Value {
    json!({ "team_id": team, "key_id": key_id, "topic": topic, "key_file": key_file })
}

/// Two apps of two teams, each with its own key.
fn two_apps(dir: &Path) {
    write_key(dir, "AuthKey_XYZ9876543.p8", 7);
    write_key(dir, "AuthKey_KLM4567890.p8", 9);
    write_config(
        dir,
        &json!({ "apps": [
            app(TEAM, "XYZ9876543", "so.pen.herdr.remote", "AuthKey_XYZ9876543.p8"),
            app(SECOND_TEAM, "KLM4567890", "com.example.notes", "AuthKey_KLM4567890.p8"),
        ] }),
    );
}

fn load(dir: &Path) -> crate::Result<Apps> {
    Ok(Apps::load(dir)?.unwrap())
}

fn app_error(dir: &Path) -> AppsError {
    match Apps::load(dir) {
        Err(Error::Apps(error)) => error,
        other => panic!("expected an app list error, got {other:?}"),
    }
}

#[test]
fn the_single_app_config_still_loads_as_the_first_app() {
    let dir = tempfile::tempdir().unwrap();
    write_key(dir.path(), "AuthKey.p8", 7);
    write_config(
        dir.path(),
        &json!({ "team_id": TEAM, "key_id": "XYZ9876543", "topic": "so.pen.herdr.remote", "sandbox": true }),
    );
    let apps = load(dir.path()).unwrap();
    assert_eq!(apps.environment(), Host::Sandbox);
    let [only] = apps.configs() else {
        panic!("one app");
    };
    assert_eq!(apps::name(only), APP_ID);
    assert_eq!(
        apps.verifier().apps().collect::<Vec<_>>(),
        [AppId::of(APP_ID)]
    );
}

#[test]
fn no_config_means_no_apps() {
    let dir = tempfile::tempdir().unwrap();
    assert!(Apps::load(dir.path()).unwrap().is_none());
}

#[test]
fn a_list_loads_each_app_with_its_own_key_in_order() {
    let dir = tempfile::tempdir().unwrap();
    two_apps(dir.path());
    let apps = load(dir.path()).unwrap();
    assert_eq!(apps.environment(), Host::Production);
    let names: Vec<_> = apps.configs().iter().map(apps::name).collect();
    assert_eq!(names, [APP_ID, &format!("{SECOND_TEAM}.com.example.notes")]);
    let keys: Vec<_> = apps
        .configs()
        .iter()
        .map(|config| (config.key_id.as_str(), *config.key.verifying_key()))
        .collect();
    assert_eq!(
        keys,
        [
            ("XYZ9876543", *SigningKey::from(key(7)).verifying_key()),
            ("KLM4567890", *SigningKey::from(key(9)).verifying_key()),
        ]
    );
    let ids: Vec<_> = apps.verifier().apps().collect();
    assert_eq!(
        ids,
        [
            AppId::of(APP_ID),
            AppId::of(&format!("{SECOND_TEAM}.com.example.notes"))
        ]
    );
}

#[test]
fn two_apps_may_share_one_key_and_the_default_file() {
    let dir = tempfile::tempdir().unwrap();
    write_key(dir.path(), "AuthKey.p8", 7);
    let shared = |topic: &str| json!({ "team_id": TEAM, "key_id": "XYZ9876543", "topic": topic });
    write_config(
        dir.path(),
        &json!({ "apps": [shared("com.example.notes"), shared("com.example.tasks")] }),
    );
    let apps = load(dir.path()).unwrap();
    let topics: Vec<_> = apps.configs().iter().map(|c| c.topic.as_str()).collect();
    assert_eq!(topics, ["com.example.notes", "com.example.tasks"]);
}

#[test]
fn each_app_gets_a_sender_with_its_own_topic_and_key() {
    let dir = tempfile::tempdir().unwrap();
    two_apps(dir.path());
    let gateway = DualGateway::new(load(dir.path()).unwrap().into_senders().unwrap(), None);
    let second = format!("{SECOND_TEAM}.com.example.notes");
    for (app, team, topic, key_id, scalar) in [
        (APP_ID, TEAM, "so.pen.herdr.remote", "XYZ9876543", 7),
        (&second, SECOND_TEAM, "com.example.notes", "KLM4567890", 9),
    ] {
        let config = gateway.apns_sender(AppId::of(app)).unwrap().config();
        assert_eq!(config.team_id, team);
        assert_eq!(config.topic, topic);
        assert_eq!(config.key_id, key_id);
        assert_eq!(
            config.key.verifying_key(),
            SigningKey::from(key(scalar)).verifying_key()
        );
    }
    assert!(
        gateway
            .apns_sender(AppId::of("ABCDE12345.com.example.unknown"))
            .is_none()
    );
}

/// Whether an error is the one a case expects.
type Expected = fn(&AppsError) -> bool;

#[test]
fn a_bad_list_is_refused_for_its_own_reason() {
    let good = || app(TEAM, "XYZ9876543", "com.example.notes", "AuthKey.p8");
    let other_key_id = app(TEAM, "KLM4567890", "com.example.tasks", "AuthKey.p8");
    let mut sandbox = app(TEAM, "XYZ9876543", "com.example.tasks", "AuthKey.p8");
    sandbox["sandbox"] = json!(true);
    let cases: Vec<(serde_json::Value, Expected)> = vec![
        (json!({ "apps": [] }), |e| {
            matches!(e, AppsError::Count { count: 0 })
        }),
        (json!({ "apps": vec![good(); MAX_APPS + 1] }), |e| {
            matches!(e, AppsError::Count { .. })
        }),
        (json!({ "apps": [good(), good()] }), |e| {
            matches!(e, AppsError::Duplicate { app: 2 })
        }),
        (json!({ "apps": [good(), sandbox] }), |e| {
            matches!(e, AppsError::Environment { app: 2 })
        }),
        (json!({ "apps": [good(), other_key_id] }), |e| {
            matches!(e, AppsError::SharedKey { app: 2 })
        }),
        (
            json!({ "apps": [app(TEAM, "XYZ9876543", "com.example.notes", "../AuthKey.p8")] }),
            |e| matches!(e, AppsError::KeyFile { app: 1 }),
        ),
        (
            json!({ "apps": [app(TEAM, "XYZ9876543", "com.example.notes", "keys/AuthKey.p8")] }),
            |e| matches!(e, AppsError::KeyFile { app: 1 }),
        ),
        (
            json!({ "apps": [app(TEAM, "XYZ9876543", "com.example.notes", "AuthKey.pem")] }),
            |e| matches!(e, AppsError::KeyFile { app: 1 }),
        ),
        (
            json!({ "apps": [app(TEAM, "XYZ9876543", "com.example.notes", ".p8")] }),
            |e| matches!(e, AppsError::KeyFile { app: 1 }),
        ),
        (
            json!({ "apps": [good(), app(TEAM, "XYZ9876543", "com.example.tasks", "AuthKey_missing.p8")] }),
            |e| {
                matches!(
                    e,
                    AppsError::App {
                        app: 2,
                        source: sheprd_apns::Error::KeyRead { .. }
                    }
                )
            },
        ),
        (
            json!({ "apps": [app("lowercase1", "XYZ9876543", "com.example.tasks", "AuthKey.p8")] }),
            |e| {
                matches!(
                    e,
                    AppsError::App {
                        app: 1,
                        source: sheprd_apns::Error::ConfigField { field: "team_id" }
                    }
                )
            },
        ),
        (json!({ "apps": [good()], "extra": true }), |e| {
            matches!(e, AppsError::Format { .. })
        }),
        (
            json!({ "apps": [{ "team_id": TEAM, "key_id": "XYZ9876543", "topic": "com.example.notes", "bundle": "x" }] }),
            |e| matches!(e, AppsError::Format { .. }),
        ),
    ];
    for (config, expected) in cases {
        let dir = tempfile::tempdir().unwrap();
        write_key(dir.path(), "AuthKey.p8", 7);
        write_config(dir.path(), &config);
        let error = app_error(dir.path());
        assert!(expected(&error), "{config}: {error:?}");
    }
}

#[test]
fn a_malformed_single_app_config_is_refused_as_before() {
    let dir = tempfile::tempdir().unwrap();
    write_key(dir.path(), "AuthKey.p8", 7);
    write_private(&dir.path().join("apns/config.json"), "not json");
    assert!(matches!(
        Apps::load(dir.path()),
        Err(Error::Apns(sheprd_apns::Error::ConfigFormat { .. }))
    ));
}

#[test]
fn the_secrets_name_every_app_in_order() {
    let dir = tempfile::tempdir().unwrap();
    write_common(dir.path());
    two_apps(dir.path());
    let secrets = Secrets::load(dir.path()).unwrap();
    assert_eq!(
        secrets.apps,
        [APP_ID, &format!("{SECOND_TEAM}.com.example.notes")]
    );
}
