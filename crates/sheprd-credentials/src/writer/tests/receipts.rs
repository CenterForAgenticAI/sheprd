//! Telling a receipt for a key apart from other messages.
use super::*;

#[test]
fn receipts_are_recognized_per_key() {
    let workspace = tempfile::tempdir().unwrap();
    let creds = tempfile::tempdir().unwrap();
    let env = workspace.path().join("state/env");
    let roots = roots(workspace.path(), creds.path(), Some(&env));
    // The private file store, which `keychain:` uses here, is Unix only.
    let dests: &[&str] = if cfg!(unix) {
        &["env-file:.env", "file:key", "keychain:svc", "env"]
    } else {
        &["env-file:.env", "file:key", "env"]
    };
    for dest in dests {
        let dest = parse_destination(dest).unwrap();
        let receipt = write(&roots, "API_KEY", &dest, &secret()).unwrap();
        assert!(is_receipt_for(&receipt.summary, "API_KEY"), "{dest}");
        assert!(!is_receipt_for(&receipt.summary, "API"), "{dest}");
        assert!(!is_receipt_for(&receipt.summary, "API_KEY_2"), "{dest}");
        assert!(!receipt.summary.contains(SECRET));
    }
    assert!(!is_receipt_for(
        "Injected API_KEY (many bytes) into .env",
        "API_KEY"
    ));
    assert!(!is_receipt_for("please set API_KEY", "API_KEY"));
    assert!(!is_receipt_for("", "API_KEY"));
}
