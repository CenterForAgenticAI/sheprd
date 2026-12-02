use super::*;
use std::os::unix::fs::PermissionsExt;

fn local_shell(home: &Path, script: &str) -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.env("HOME", home).args(["-c", script]);
    cmd
}

#[test]
fn split_keep_both_handles_extensions_dotfiles_and_dirs() {
    assert_eq!(split_keep_both("config.toml", false), ("config", ".toml"));
    assert_eq!(split_keep_both(".env.local", false), (".env", ".local"));
    assert_eq!(split_keep_both(".env", false), (".env", ""));
    assert_eq!(split_keep_both("Makefile", false), ("Makefile", ""));
    assert_eq!(split_keep_both("dump.tar.zst", false), ("dump", ".tar.zst"));
    assert_eq!(split_keep_both("v1.0", true), ("v1.0", ""));
}

#[test]
fn delivers_file_to_inbox_and_keeps_both_on_collision() {
    let src = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let file = src.path().join("config.toml");
    fs::write(&file, b"version = 1\n").unwrap();

    let cancelled = AtomicBool::new(false);
    let mut progress = Vec::new();
    let first = deliver_to_host_with(
        std::slice::from_ref(&file),
        &DeliveryDestination::Inbox,
        &cancelled,
        |sent, total| progress.push((sent, total)),
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();
    assert_eq!(first.len(), 1);
    assert!(first[0].ends_with("/sheprd-inbox/config.toml"), "{first:?}");
    assert_eq!(fs::read(&first[0]).unwrap(), b"version = 1\n");
    assert_eq!(progress.last(), Some(&(12, 12)));

    // Second drop of the same filename must auto-rename without clobbering.
    fs::write(&file, b"version = 2\n").unwrap();
    let second = deliver_to_host_with(
        std::slice::from_ref(&file),
        &DeliveryDestination::Inbox,
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();
    assert_eq!(second.len(), 1);
    assert!(
        second[0].ends_with("/sheprd-inbox/config (2).toml"),
        "{second:?}"
    );
    assert_eq!(fs::read(&first[0]).unwrap(), b"version = 1\n");
    assert_eq!(fs::read(&second[0]).unwrap(), b"version = 2\n");

    // No .sheprd-part temp files left behind.
    let inbox = home.path().join("sheprd-inbox");
    for entry in fs::read_dir(&inbox).unwrap() {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(!name.starts_with(".sheprd-part"), "leftover {name}");
    }
}

#[test]
fn dotfile_uses_private_permissions_and_explicit_directory() {
    let src = tempfile::tempdir().unwrap();
    let worktree = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let env_file = src.path().join(".env.local");
    fs::write(&env_file, b"SECRET=1\n").unwrap();

    let cancelled = AtomicBool::new(false);
    let delivered = deliver_to_host_with(
        std::slice::from_ref(&env_file),
        &DeliveryDestination::Directory(worktree.path().to_string_lossy().into_owned()),
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();
    assert_eq!(delivered.len(), 1);
    assert!(delivered[0].ends_with("/.env.local"), "{delivered:?}");
    let mode = fs::metadata(&delivered[0]).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn delivers_directory_recursively_and_auto_renames_duplicate() {
    let src = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let folder = src.path().join("dataset");
    fs::create_dir_all(folder.join("sub")).unwrap();
    fs::write(folder.join("a.txt"), b"alpha").unwrap();
    fs::write(folder.join("sub/b.bin"), b"beta1234").unwrap();

    let cancelled = AtomicBool::new(false);
    let first = deliver_to_host_with(
        std::slice::from_ref(&folder),
        &DeliveryDestination::Inbox,
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();
    assert_eq!(first.len(), 1);
    assert!(first[0].ends_with("/sheprd-inbox/dataset"), "{first:?}");
    assert_eq!(
        fs::read(Path::new(&first[0]).join("a.txt")).unwrap(),
        b"alpha"
    );
    assert_eq!(
        fs::read(Path::new(&first[0]).join("sub/b.bin")).unwrap(),
        b"beta1234"
    );

    let second = deliver_to_host_with(
        std::slice::from_ref(&folder),
        &DeliveryDestination::Inbox,
        &cancelled,
        |_, _| {},
        |script| Ok(local_shell(home.path(), script)),
    )
    .unwrap();
    assert!(
        second[0].ends_with("/sheprd-inbox/dataset (2)"),
        "{second:?}"
    );
    assert_eq!(
        fs::read(Path::new(&second[0]).join("sub/b.bin")).unwrap(),
        b"beta1234"
    );
}

#[test]
fn rejects_invalid_destination_and_cancelled_delivery() {
    let src = tempfile::tempdir().unwrap();
    let file = src.path().join("note.txt");
    fs::write(&file, b"hello").unwrap();

    let cancelled = AtomicBool::new(false);
    let bad_dir = deliver_to_host_with(
        std::slice::from_ref(&file),
        &DeliveryDestination::Directory("bad\npath".into()),
        &cancelled,
        |_, _| {},
        |_| unreachable!("must fail before spawning"),
    );
    assert!(matches!(bad_dir, Err(Error::UploadName)));

    cancelled.store(true, std::sync::atomic::Ordering::Release);
    let stopped = deliver_to_host_with(
        std::slice::from_ref(&file),
        &DeliveryDestination::Inbox,
        &cancelled,
        |_, _| {},
        |_| unreachable!("must fail before spawning"),
    );
    assert!(matches!(stopped, Err(Error::UploadCancelled)));
}
