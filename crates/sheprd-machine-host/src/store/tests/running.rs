//! A machine that another process runs keeps its files.

use super::*;
use crate::{backend::kvm::process::display_socket, image};
use std::os::unix::net::UnixListener;

/// The folder of a running machine's sockets, which may be outside the
/// test's own folder, in the person's runtime folder.
struct Sockets(PathBuf);

impl Drop for Sockets {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_machine_another_process_runs_is_not_deleted_renamed_or_saved() {
    let root = tempfile::tempdir().unwrap();
    // No machine of the person's has this name.
    let text = format!("sheprd-test-running-{}", std::process::id());
    let name = Name::try_from(text.clone()).unwrap();
    let folder = installed(root.path(), &text);
    metadata::write_in(
        &folder,
        &GuestMetadata::linux_sandbox(
            metadata::GuestArch::host(),
            metadata::ImageIdentity {
                id: "sandbox".into(),
                version: None,
                sha256: None,
            },
        ),
    )
    .unwrap();
    let socket = display_socket(&name, &folder);
    let sockets = Sockets(socket.parent().unwrap().to_owned());
    fs::create_dir_all(&sockets.0).unwrap();
    let booted = boot_settings(&folder, false).unwrap();
    let running = UnixListener::bind(&socket).unwrap();

    let images = root.path().join("images");
    let base = Name::try_from("base".to_owned()).unwrap();
    let save = || image::save_in(&folder, &name, &images, &base);
    let busy = |result: Result<()>| matches!(result, Err(Error::Busy(held)) if held == name);
    assert!(busy(delete_in(root.path(), &name)));
    assert!(busy(rename_in(root.path(), &name, &base)));
    assert!(busy(save()));
    assert!(folder.join(DISK).is_file() && !images.join("base").exists());

    // Another broker may configure the next boot, but trying to start it
    // must not change the allocation charged to the running machine.
    let next = Settings {
        memory_gib: 2,
        ..booted
    };
    write_settings(&folder, &next).unwrap();
    assert!(busy(boot_settings(&folder, false).map(|_| ())));
    assert_eq!(booted_settings(&folder), booted);

    // Its sockets left behind do not keep it.
    drop(running);
    assert_eq!(boot_settings(&folder, false).unwrap(), next);
    save().unwrap();
    delete_in(root.path(), &name).unwrap();
    assert!(!folder.exists());
}
