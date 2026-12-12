//! The Keychain grants the app keeps across launches.
use super::*;
use crate::usage::access;

#[test]
fn saved_grants_keep_only_known_providers() {
    let granted = access::parse_saved(r#"{"providers":["zed","no-such-provider"]}"#).unwrap();
    assert_eq!(granted.len(), 1);
    assert!(granted.contains(&provider("zed")));
}

#[test]
fn a_revocation_takes_one_grant_out_of_the_saved_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("usage-keychain.json");
    access::revoke_saved(&path, "zed").unwrap();
    assert!(!path.exists(), "nothing saved, nothing to take back");

    std::fs::write(&path, r#"{"providers":["zed","other"]}"#).unwrap();
    access::revoke_saved(&path, "zed").unwrap();
    let saved: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        saved["providers"],
        serde_json::json!(["other"]),
        "the rest stays"
    );
}
