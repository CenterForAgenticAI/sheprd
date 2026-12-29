use super::*;
use std::os::unix::fs::PermissionsExt as _;

/// The key store refuses a folder others can read.
#[test]
fn the_ledgers_folder_is_private_even_before_a_key() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("signing").join("app");
    let book = Book::new(folder.join("hosts.json"));
    book.write(1, &Ledger::new()).unwrap();
    assert_eq!(book.read().unwrap(), Ledger::new());
    for folder in [&folder, &root.path().join("signing")] {
        let mode = fs::metadata(folder).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
    }
}
