use super::linux::{mark, maybe_in_keyring};

/// Removal must look in the keyring after a save cut short before its record
/// was written. The keyring itself is the developer's own, so not used here.
#[test]
fn a_keyring_save_cut_short_is_still_known() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!maybe_in_keyring(dir.path()));
    mark(dir.path()).unwrap();
    assert!(maybe_in_keyring(dir.path()));
}
