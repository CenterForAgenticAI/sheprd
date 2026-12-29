use super::{
    Error,
    linux::{mark, maybe_in_keyring, sealed},
};

/// Removal must look in the keyring after a save cut short before its record
/// was written. The keyring itself is the developer's own, so not used here.
#[test]
fn a_keyring_save_cut_short_is_still_known() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!maybe_in_keyring(dir.path()));
    mark(dir.path()).unwrap();
    assert!(maybe_in_keyring(dir.path()));
}

/// One larger than a pipe would leave the commit waiting on its own input.
#[test]
fn a_sealed_file_of_the_wrong_size_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    assert!(sealed(dir.path()).unwrap().is_none());
    let file = dir.path().join("agent-key.sealed");
    std::fs::write(&file, "sealed").unwrap();
    assert_eq!(sealed(dir.path()).unwrap().unwrap(), b"sealed");
    std::fs::write(&file, vec![b'a'; 100 * 1024]).unwrap();
    assert!(matches!(sealed(dir.path()), Err(Error::Sealing)));
}
