//! Saved credentials in the private file store, and token renewal racing a
//! sign-out or another sign-in.

use super::spawn_mock_server;
use crate::{
    Error, SavedCredential, Source,
    store::{read_saved, resolve_fresh_with_env, resolve_with_env, save, validate_token},
};
use chrono::Utc;
use secrecy::SecretString;
use serde_json::json;
use sheprd_credentials::Store;

#[test]
fn credential_store_roundtrip_and_env_precedence() {
    let dir = tempfile::tempdir().unwrap();
    let cred = SavedCredential::ApiKey {
        token: SecretString::from("grp_live_secret_token_12345".to_owned()),
        organization: Some("acme".into()),
        label: Some("Acme Org".into()),
    };
    let debug = format!("{cred:?}");
    assert!(!debug.contains("grp_live_secret_token_12345"));
    assert!(debug.contains("[redacted]"));

    save(Store::File, dir.path(), Some(&cred)).unwrap();
    let loaded = read_saved(Store::File, dir.path()).unwrap().unwrap();
    assert_eq!(loaded.source(), Source::ApiKey);
    assert_eq!(loaded.display_identity(), Some("Acme Org"));

    // Environment variable overrides saved credentials.
    let from_env = resolve_with_env(Store::File, dir.path(), Some("grp_env_key"))
        .unwrap()
        .unwrap();
    assert_eq!(from_env.source, Source::Environment);

    // Clearing removes the saved entry.
    save(Store::File, dir.path(), None).unwrap();
    assert!(read_saved(Store::File, dir.path()).unwrap().is_none());

    // Control characters and empty tokens are rejected.
    assert!(matches!(validate_token(""), Err(Error::InvalidCredential)));
    assert!(matches!(
        validate_token("bad\ntoken"),
        Err(Error::InvalidCredential)
    ));
}

fn expiring_oauth(token_endpoint: String) -> SavedCredential {
    SavedCredential::OAuth {
        access_token: SecretString::from("old_access_token".to_owned()),
        refresh_token: Some(SecretString::from("refresh_me".to_owned())),
        expires_at: Some(Utc::now() - chrono::Duration::minutes(5)),
        client_id: Some("sheprd".into()),
        token_endpoint: Some(token_endpoint),
        tenant: None,
        email: None,
    }
}

#[test]
fn token_renewal_saves_only_while_the_renewed_credential_is_still_saved() {
    use secrecy::ExposeSecret;
    let token_reply =
        || json!({ "access_token": "new_access_token", "expires_in": 3600 }).to_string();

    // A plain renewal replaces the saved token.
    let dir = tempfile::tempdir().unwrap();
    let base = spawn_mock_server(move |_, _, _| (200, "application/json", token_reply()));
    save(
        Store::File,
        dir.path(),
        Some(&expiring_oauth(format!("{base}/token"))),
    )
    .unwrap();
    let fresh = resolve_fresh_with_env(Store::File, dir.path(), true, None)
        .unwrap()
        .unwrap();
    assert_eq!(
        fresh.credential.bearer().expose_secret(),
        "new_access_token"
    );
    let saved = read_saved(Store::File, dir.path()).unwrap().unwrap();
    assert_eq!(saved.bearer().expose_secret(), "new_access_token");

    // Signing out while the renewal is in flight stays signed out.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_owned();
    let base = spawn_mock_server(move |_, _, _| {
        save(Store::File, &path, None).unwrap();
        (200, "application/json", token_reply())
    });
    save(
        Store::File,
        dir.path(),
        Some(&expiring_oauth(format!("{base}/token"))),
    )
    .unwrap();
    assert!(
        resolve_fresh_with_env(Store::File, dir.path(), true, None)
            .unwrap()
            .is_none()
    );
    assert!(read_saved(Store::File, dir.path()).unwrap().is_none());

    // Another sign-in meanwhile stops the request rather than handing the
    // new account's token to settings made for the old one.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_owned();
    let base = spawn_mock_server(move |_, _, _| {
        let other = SavedCredential::ApiKey {
            token: SecretString::from("other_account_key".to_owned()),
            organization: None,
            label: None,
        };
        save(Store::File, &path, Some(&other)).unwrap();
        (200, "application/json", token_reply())
    });
    save(
        Store::File,
        dir.path(),
        Some(&expiring_oauth(format!("{base}/token"))),
    )
    .unwrap();
    assert!(matches!(
        resolve_fresh_with_env(Store::File, dir.path(), true, None),
        Err(Error::CredentialChanged)
    ));
    let saved = read_saved(Store::File, dir.path()).unwrap().unwrap();
    assert_eq!(saved.bearer().expose_secret(), "other_account_key");
}
